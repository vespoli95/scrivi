package com.scrivi.app.sync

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
    private val _state = MutableStateFlow(initialState())
    val state: StateFlow<SyncState> = _state.asStateFlow()

    private var debounceJob: Job? = null
    private var pollJob: Job? = null

    private fun initialState(): SyncState =
        if (credentials.load() != null) SyncState.Idle(null) else SyncState.Disabled

    fun currentCredentials(): SyncCredentials? = credentials.load()

    fun startForegroundPolling() {
        if (pollJob?.isActive == true) return
        pollJob = scope.launch {
            while (isActive) {
                delay(30_000L)
                if (credentials.load() != null) {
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
        if (credentials.load() == null) return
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
                    val (resolvedGistId, merged, etag) = withContext(Dispatchers.IO) {
                        val local = db.exportSyncSnapshot()
                        if (cleanGist != null) {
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
                    }
                    credentials.save(SyncCredentials(cleanToken, resolvedGistId), etag)
                    val changed = withContext(Dispatchers.IO) { db.applySyncSnapshot(merged) }
                    _state.value = SyncState.Idle(System.currentTimeMillis())
                    if (changed) onDataChanged()
                } catch (e: Exception) {
                    val msg = e.message ?: "Failed to configure sync"
                    _state.value = if (credentials.load() != null) {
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
        val creds = credentials.load() ?: run {
            _state.value = SyncState.Disabled
            return
        }
        scope.launch {
            syncMutex.withLock {
                _state.value = SyncState.Syncing
                try {
                    val (changed, newEtag) = withContext(Dispatchers.IO) {
                        val local = db.exportSyncSnapshot()
                        val etag = credentials.etag()
                        when (val fetched = client.fetchSyncGist(creds.token, creds.gistId, etag)) {
                            FetchGistResult.NotModified -> {
                                if (forcePush) {
                                    val patchEtag = client.updateSyncGist(creds.token, creds.gistId, local)
                                    false to (patchEtag ?: etag)
                                } else {
                                    false to etag
                                }
                            }
                            is FetchGistResult.Updated -> {
                                val merged = mergeSnapshots(local, fetched.snapshot)
                                val finalEtag = if (merged != fetched.snapshot) {
                                    client.updateSyncGist(creds.token, creds.gistId, merged) ?: fetched.etag
                                } else {
                                    fetched.etag
                                }
                                val applied = db.applySyncSnapshot(merged)
                                applied to finalEtag
                            }
                        }
                    }
                    if (newEtag != credentials.etag()) {
                        credentials.setEtag(newEtag)
                    }
                    _state.value = SyncState.Idle(System.currentTimeMillis())
                    if (changed) onDataChanged()
                } catch (e: Exception) {
                    _state.value = SyncState.Error(e.message ?: "Sync failed")
                }
            }
        }
    }

    fun disconnect() {
        debounceJob?.cancel()
        credentials.clear()
        _state.value = SyncState.Disabled
    }
}
