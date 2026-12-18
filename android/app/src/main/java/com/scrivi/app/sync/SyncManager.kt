package com.scrivi.app.sync

import androidx.compose.runtime.Immutable
import com.scrivi.app.data.ScriviDb
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.isActive
import kotlinx.coroutines.launch
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock
import kotlinx.coroutines.withContext

@Immutable
sealed class SyncState {
    data object Disabled : SyncState()
    data class Idle(val lastSyncedMs: Long?) : SyncState()
    data object Syncing : SyncState()
    data class Error(val message: String) : SyncState()
}

class SyncManager(
    private val db: ScriviDb,
    private val credentials: SecureCredentials,
    private val scope: CoroutineScope,
    private val client: GistSyncClient = GistSyncClient(),
    private val onDataChanged: () -> Unit,
) {
    private val syncMutex = Mutex()
    private val _state = MutableStateFlow<SyncState>(SyncState.Disabled)
    val state: StateFlow<SyncState> = _state.asStateFlow()

    private val _credentialsState = MutableStateFlow<SyncCredentials?>(null)
    val credentialsState: StateFlow<SyncCredentials?> = _credentialsState.asStateFlow()

    private var debounceJob: Job? = null
    private var pollJob: Job? = null

    suspend fun initialize() {
        val loaded = withContext(Dispatchers.IO) {
            credentials.warmUp()
            credentials.load()
        }
        _credentialsState.value = loaded
        if (loaded != null && _state.value == SyncState.Disabled) {
            _state.value = SyncState.Idle(null)
        }
    }

    fun currentCredentials(): SyncCredentials? = _credentialsState.value

    fun startForegroundPolling() {
        if (pollJob?.isActive == true) return
        pollJob = scope.launch {
            while (isActive) {
                delay(30_000L)
                if (_credentialsState.value != null) {
                    syncNow(forcePush = false)
                }
            }
        }
    }

    fun stopForegroundPolling() {
        pollJob?.cancel()
        pollJob = null
    }

    fun schedulePushAfterEdit() {
        if (_credentialsState.value == null) return
        debounceJob?.cancel()
        debounceJob = scope.launch {
            delay(2_000L)
            syncNow(forcePush = true)
        }
    }

    fun pairWithUri(rawUri: String, onError: (String) -> Unit) {
        val parsed = parsePairingUri(rawUri)
        parsed.onSuccess { (token, gistId) ->
            configure(token, gistId, onError)
        }.onFailure { err ->
            onError(err.message ?: "Invalid pairing code")
        }
    }

    fun configure(token: String, gistId: String?, onError: (String) -> Unit) {
        val cleanToken = token.trim()
        val cleanGist = gistId?.trim()?.takeIf { it.isNotEmpty() }
        if (cleanToken.isEmpty()) {
            onError("Enter a GitHub token with gist scope")
            return
        }
        scope.launch {
            syncMutex.withLock {
                _state.value = SyncState.Syncing
                try {
                    val (resolvedCreds, changed, needsPush) = withContext(Dispatchers.IO) {
                        val local = db.exportSyncSnapshot()
                        val (resolvedGistId, merged, etag) = if (cleanGist != null) {
                            when (val fetched = client.fetchSyncGist(cleanToken, cleanGist, null)) {
                                is FetchGistResult.Updated -> {
                                    val m = mergeSnapshots(local, fetched.snapshot)
                                    val newEtag = if (m != fetched.snapshot) {
                                        client.updateSyncGist(cleanToken, cleanGist, m) ?: fetched.etag
                                    } else {
                                        fetched.etag
                                    }
                                    Triple(cleanGist, m, newEtag)
                                }
                                FetchGistResult.NotModified -> Triple(cleanGist, local, null)
                            }
                        } else {
                            val (newId, createdEtag) = client.createSyncGist(cleanToken, local)
                            Triple(newId, local, createdEtag)
                        }
                        val savedCreds = SyncCredentials(cleanToken, resolvedGistId)
                        credentials.save(savedCreds, etag)
                        val (applied, needsPush) = db.reconcileSyncSnapshot(merged)
                        Triple(savedCreds, applied, needsPush)
                    }
                    _credentialsState.value = resolvedCreds
                    _state.value = SyncState.Idle(System.currentTimeMillis())
                    if (changed) onDataChanged()
                    if (needsPush) schedulePushAfterEdit()
                } catch (e: Exception) {
                    val existing = withContext(Dispatchers.IO) { credentials.load() }
                    _credentialsState.value = existing
                    val msg = e.message ?: "Failed to configure sync"
                    _state.value = if (existing != null) {
                        SyncState.Error(msg)
                    } else {
                        SyncState.Disabled
                    }
                    onError(msg)
                }
            }
        }
    }

    fun syncNow(forcePush: Boolean = false) {
        scope.launch {
            syncMutex.withLock {
                val creds = withContext(Dispatchers.IO) { credentials.load() }
                _credentialsState.value = creds
                if (creds == null) {
                    _state.value = SyncState.Disabled
                    return@withLock
                }
                _state.value = SyncState.Syncing
                try {
                    val (changed, needsPush) = withContext(Dispatchers.IO) {
                        val local = db.exportSyncSnapshot()
                        val etag = credentials.etag()
                        val (applied, needsPush, newEtag) = when (
                            val fetched = client.fetchSyncGist(creds.token, creds.gistId, etag)
                        ) {
                            FetchGistResult.NotModified -> {
                                if (forcePush) {
                                    val patchEtag = client.updateSyncGist(creds.token, creds.gistId, local)
                                    Triple(false, db.exportSyncSnapshot() != local, patchEtag ?: etag)
                                } else {
                                    Triple(false, false, etag)
                                }
                            }
                            is FetchGistResult.Updated -> {
                                val merged = mergeSnapshots(local, fetched.snapshot)
                                val finalEtag = if (merged != fetched.snapshot) {
                                    client.updateSyncGist(creds.token, creds.gistId, merged) ?: fetched.etag
                                } else {
                                    fetched.etag
                                }
                                val (applied, needsPush) = db.reconcileSyncSnapshot(merged)
                                Triple(applied, needsPush, finalEtag)
                            }
                        }
                        if (newEtag != etag) {
                            credentials.setEtag(newEtag)
                        }
                        applied to needsPush
                    }
                    _state.value = SyncState.Idle(System.currentTimeMillis())
                    if (changed) onDataChanged()
                    if (needsPush) schedulePushAfterEdit()
                } catch (e: Exception) {
                    _state.value = SyncState.Error(e.message ?: "Sync failed")
                }
            }
        }
    }

    fun disconnect() {
        debounceJob?.cancel()
        _credentialsState.value = null
        _state.value = SyncState.Disabled
        scope.launch {
            syncMutex.withLock {
                withContext(Dispatchers.IO) { credentials.clear() }
                _credentialsState.value = null
                _state.value = SyncState.Disabled
            }
        }
    }
}
