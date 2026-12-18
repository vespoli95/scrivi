package com.scrivi.app

import android.content.Intent
import android.os.Bundle
import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Button
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.LifecycleEventObserver
import androidx.lifecycle.lifecycleScope
import com.journeyapps.barcodescanner.ScanContract
import com.journeyapps.barcodescanner.ScanOptions
import com.scrivi.app.data.Category
import com.scrivi.app.data.ScriviDb
import com.scrivi.app.data.SyncCompletedItem
import com.scrivi.app.data.Todo
import com.scrivi.app.sync.SecureCredentials
import com.scrivi.app.sync.SyncManager
import com.scrivi.app.ui.MainScreen
import com.scrivi.app.ui.ScriviTheme
import com.scrivi.app.ui.SettingsDialog
import com.scrivi.app.ui.scriviPalette
import com.scrivi.app.updates.AndroidUpdateInfo
import com.scrivi.app.updates.ApkUpdater
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext

class MainActivity : ComponentActivity() {
    private data class UiSnapshot(
        val loaded: Boolean = false,
        val themeName: String = "Pastel",
        val categories: List<Category> = emptyList(),
        val todos: List<Todo> = emptyList(),
        val completedItems: List<SyncCompletedItem> = emptyList(),
    )

    private lateinit var db: ScriviDb
    private lateinit var credentials: SecureCredentials
    private lateinit var syncManager: SyncManager
    private val apkUpdater = ApkUpdater()

    @OptIn(ExperimentalCoroutinesApi::class)
    private val dbDispatcher = Dispatchers.IO.limitedParallelism(1)

    private val uiState = mutableStateOf(UiSnapshot())
    private val errorMessage = mutableStateOf<String?>(null)
    private val availableUpdate = mutableStateOf<AndroidUpdateInfo?>(null)
    private val checkingUpdate = mutableStateOf(false)
    private val downloadingUpdate = mutableStateOf(false)
    private var declinedVersion: String? = null

    private val qrLauncher = registerForActivityResult(ScanContract()) { result ->
        val contents = result.contents ?: return@registerForActivityResult
        syncManager.pairWithUri(contents) { err -> errorMessage.value = err }
    }

    private val cameraPermissionLauncher =
        registerForActivityResult(ActivityResultContracts.RequestPermission()) { granted ->
            if (granted) {
                launchQrScanner()
            } else {
                errorMessage.value = "Camera permission is required to scan the QR code"
            }
        }

    override fun onCreate(savedInstanceState: Bundle?) {
        enableEdgeToEdge()
        super.onCreate(savedInstanceState)
        db = ScriviDb(applicationContext)
        credentials = SecureCredentials(applicationContext)
        syncManager = SyncManager(
            db = db,
            credentials = credentials,
            scope = lifecycleScope,
            onDataChanged = { reloadFromDb() },
        )

        handlePairingIntent(intent)

        lifecycleScope.launch {
            val snap = withContext(dbDispatcher) { db.loadUiSnapshot() }
            uiState.value = UiSnapshot(
                loaded = true,
                themeName = snap.themeName,
                categories = snap.categories,
                todos = snap.todos,
                completedItems = snap.completedItems,
            )
            syncManager.initialize()
            if (syncManager.currentCredentials() != null) {
                syncManager.syncNow(forcePush = false)
            }
        }

        lifecycle.addObserver(LifecycleEventObserver { _, event ->
            when (event) {
                Lifecycle.Event.ON_RESUME -> {
                    syncManager.syncNow(forcePush = false)
                    syncManager.startForegroundPolling()
                }
                Lifecycle.Event.ON_PAUSE -> {
                    syncManager.stopForegroundPolling()
                }
                else -> {}
            }
        })

        checkForUpdatesSilently()

        setContent {
            val state = uiState.value
            val palette = scriviPalette(state.themeName)

            ScriviTheme(state.themeName) {
                if (!state.loaded) {
                    Box(
                        modifier = Modifier
                            .fillMaxSize()
                            .background(palette.background)
                    )
                    return@ScriviTheme
                }

                val syncState by syncManager.state.collectAsState()
                val syncCredentials by syncManager.credentialsState.collectAsState()
                var showSettings by remember { mutableStateOf(false) }

                val onRefreshSync = remember { { syncManager.syncNow(forcePush = false) } }
                val onOpenSettings = remember { { showSettings = true } }
                val onAddCategory = remember {
                    { name: String, icon: String ->
                        runDbAction { db.addCategory(name, icon) }
                    }
                }
                val onSetCategoryIcon = remember {
                    { id: Long, icon: String ->
                        runDbAction { db.setCategoryIcon(id, icon) }
                    }
                }
                val onSetCategoryColor = remember {
                    { id: Long, color: String ->
                        runDbAction { db.setCategoryColor(id, color) }
                    }
                }
                val onMoveCategory = remember {
                    { id: Long, idx: Int ->
                        runDbAction { db.moveCategory(id, idx) }
                    }
                }
                val onDeleteCategory = remember {
                    { id: Long ->
                        runDbAction { db.deleteCategory(id) }
                    }
                }
                val onAddTodo = remember {
                    { catId: Long, title: String ->
                        runDbAction { db.addTodo(title, catId) }
                    }
                }
                val onToggleTodoDone = remember {
                    { id: Long, done: Boolean ->
                        runDbAction(optimistic = { cur -> optimisticToggleDone(cur, id, done) }) {
                            db.setDone(id, done)
                        }
                    }
                }
                val onToggleTodoPriority = remember {
                    { id: Long, high: Boolean ->
                        runDbAction(optimistic = { cur -> optimisticTogglePriority(cur, id, high) }) {
                            db.setHighPriority(id, high)
                        }
                    }
                }
                val onEditTodo = remember {
                    { id: Long, title: String ->
                        runDbAction { db.setTitle(id, title) }
                    }
                }
                val onMoveTodo = remember {
                    { id: Long, catId: Long, parentId: Long?, index: Int ->
                        runDbAction { db.moveTodoTo(id, catId, parentId, index) }
                    }
                }
                val onDeleteTodo = remember {
                    { id: Long ->
                        runDbAction { db.deleteTodo(id) }
                    }
                }

                val onDeleteCompleted = remember { { runDbAction { db.deleteCompleted() } } }
                val onDeleteArchivedItem = remember {
                    { syncId: String -> runDbAction { db.deleteArchivedItem(syncId) } }
                }

                MainScreen(
                    themeName = state.themeName,
                    categories = state.categories,
                    todos = state.todos,
                    syncState = syncState,
                    onRefreshSync = onRefreshSync,
                    onOpenSettings = onOpenSettings,
                    onAddCategory = onAddCategory,
                    onSetCategoryIcon = onSetCategoryIcon,
                    onSetCategoryColor = onSetCategoryColor,
                    onMoveCategory = onMoveCategory,
                    onDeleteCategory = onDeleteCategory,
                    onAddTodo = onAddTodo,
                    onToggleTodoDone = onToggleTodoDone,
                    onToggleTodoPriority = onToggleTodoPriority,
                    onEditTodo = onEditTodo,
                    onMoveTodo = onMoveTodo,
                    onDeleteTodo = onDeleteTodo,
                    completedItems = state.completedItems,
                    onDeleteCompleted = onDeleteCompleted,
                    onDeleteArchivedItem = onDeleteArchivedItem,
                )

                if (showSettings) {
                    SettingsDialog(
                        themeName = state.themeName,
                        credentials = syncCredentials,
                        syncState = syncState,
                        checkingUpdate = checkingUpdate.value,
                        onSelectTheme = { theme ->
                            runDbAction(optimistic = { cur -> cur.copy(themeName = theme) }) {
                                db.setAppTheme(theme)
                            }
                        },
                        onScanQr = {
                            cameraPermissionLauncher.launch(android.Manifest.permission.CAMERA)
                        },
                        onPairCode = { code ->
                            syncManager.pairWithUri(code) { err -> errorMessage.value = err }
                        },
                        onConfigureManual = { token, gist ->
                            syncManager.configure(token, gist) { err -> errorMessage.value = err }
                        },
                        onSyncNow = { syncManager.syncNow(forcePush = false) },
                        onDisconnect = { syncManager.disconnect() },
                        onCheckForUpdates = { checkForUpdatesManually() },
                        onDismiss = { showSettings = false },
                    )
                }

                errorMessage.value?.let { msg ->
                    AlertDialog(
                        onDismissRequest = { errorMessage.value = null },
                        containerColor = palette.overlay,
                        titleContentColor = palette.foreground,
                        textContentColor = palette.foreground,
                        title = { Text("Error") },
                        text = { Text(msg) },
                        confirmButton = {
                            TextButton(onClick = { errorMessage.value = null }) {
                                Text("OK", color = palette.primary)
                            }
                        },
                    )
                }

                availableUpdate.value?.let { info ->
                    AlertDialog(
                        onDismissRequest = {
                            if (!downloadingUpdate.value) {
                                declinedVersion = info.version
                                availableUpdate.value = null
                            }
                        },
                        containerColor = palette.overlay,
                        titleContentColor = palette.foreground,
                        textContentColor = palette.foreground,
                        title = { Text("Update available") },
                        text = {
                            Text(
                                if (downloadingUpdate.value) {
                                    "Downloading and verifying scrivi ${info.version}..."
                                } else {
                                    "scrivi ${info.version} is available (installed: ${BuildConfig.APP_VERSION}).\nDownload and install now? Your todos will be kept."
                                }
                            )
                        },
                        confirmButton = {
                            Button(
                                enabled = !downloadingUpdate.value,
                                onClick = {
                                    downloadingUpdate.value = true
                                    lifecycleScope.launch {
                                        try {
                                            val apk = apkUpdater.downloadAndVerifyApk(
                                                applicationContext,
                                                info.downloadUrl
                                            )
                                            downloadingUpdate.value = false
                                            availableUpdate.value = null
                                            startActivity(
                                                apkUpdater.createInstallIntent(applicationContext, apk)
                                            )
                                        } catch (e: Exception) {
                                            downloadingUpdate.value = false
                                            availableUpdate.value = null
                                            errorMessage.value = e.message ?: "Failed to install update"
                                        }
                                    }
                                },
                                colors = ButtonDefaults.buttonColors(
                                    containerColor = palette.primary,
                                    contentColor = palette.onPrimary,
                                ),
                            ) {
                                Text(if (downloadingUpdate.value) "Downloading..." else "Install")
                            }
                        },
                        dismissButton = {
                            if (!downloadingUpdate.value) {
                                TextButton(onClick = {
                                    declinedVersion = info.version
                                    availableUpdate.value = null
                                }) {
                                    Text("Later", color = palette.muted)
                                }
                            }
                        },
                    )
                }
            }
        }
    }

    override fun onNewIntent(intent: Intent) {
        super.onNewIntent(intent)
        handlePairingIntent(intent)
    }

    private fun handlePairingIntent(intent: Intent?) {
        val data = intent?.data ?: return
        if (data.scheme == "scrivi" && data.host == "pair") {
            syncManager.pairWithUri(data.toString()) { err -> errorMessage.value = err }
        }
    }

    private fun launchQrScanner() {
        val options = ScanOptions().apply {
            setDesiredBarcodeFormats(ScanOptions.QR_CODE)
            setPrompt("Scan Scrivi pairing QR code")
            setBeepEnabled(false)
            setOrientationLocked(false)
        }
        qrLauncher.launch(options)
    }

    private fun reloadFromDb() {
        lifecycleScope.launch {
            val snap = withContext(dbDispatcher) { db.loadUiSnapshot() }
            uiState.value = UiSnapshot(
                loaded = true,
                themeName = snap.themeName,
                categories = snap.categories,
                todos = snap.todos,
                completedItems = snap.completedItems,
            )
        }
    }

    private fun runDbAction(
        optimistic: ((UiSnapshot) -> UiSnapshot)? = null,
        block: () -> Unit,
    ) {
        if (optimistic != null) {
            uiState.value = optimistic(uiState.value)
        }
        lifecycleScope.launch {
            try {
                val snap = withContext(dbDispatcher) {
                    block()
                    db.loadUiSnapshot()
                }
                uiState.value = UiSnapshot(
                    loaded = true,
                    themeName = snap.themeName,
                    categories = snap.categories,
                    todos = snap.todos,
                    completedItems = snap.completedItems,
                )
                syncManager.schedulePushAfterEdit()
            } catch (e: Exception) {
                val snap = withContext(dbDispatcher) { db.loadUiSnapshot() }
                uiState.value = UiSnapshot(
                    loaded = true,
                    themeName = snap.themeName,
                    categories = snap.categories,
                    todos = snap.todos,
                    completedItems = snap.completedItems,
                )
                errorMessage.value = e.message ?: "Operation failed"
            }
        }
    }

    private fun optimisticTogglePriority(
        snapshot: UiSnapshot,
        todoId: Long,
        highPriority: Boolean,
    ): UiSnapshot = snapshot.copy(
        todos = snapshot.todos.map { t ->
            if (t.id == todoId) t.copy(highPriority = highPriority) else t
        }
    )

    private fun optimisticToggleDone(
        snapshot: UiSnapshot,
        todoId: Long,
        done: Boolean,
    ): UiSnapshot {
        val all = snapshot.todos
        val item = all.firstOrNull { it.id == todoId } ?: return snapshot
        val updates = hashMapOf(todoId to done)
        val children = all.filter { it.parentId == todoId }
        if (children.isNotEmpty()) {
            children.forEach { updates[it.id] = done }
        } else if (item.parentId != null) {
            val siblings = all.filter { it.parentId == item.parentId }
            val allDone = siblings.all { if (it.id == todoId) done else it.done }
            val parent = all.firstOrNull { it.id == item.parentId }
            if (parent != null && parent.done != allDone) {
                updates[parent.id] = allDone
            }
        }
        val now = System.currentTimeMillis()
        return snapshot.copy(
            todos = all.map { t ->
                val target = updates[t.id]
                if (target == null) t else t.copy(
                    done = target,
                    completedAt = if (target) t.completedAt ?: now else null,
                )
            }
        )
    }

    private fun checkForUpdatesSilently() {
        lifecycleScope.launch {
            try {
                val info = apkUpdater.checkForUpdate()
                if (info != null && info.version != declinedVersion) {
                    availableUpdate.value = info
                }
            } catch (_: Exception) {
                // Silent background check
            }
        }
    }

    private fun checkForUpdatesManually() {
        if (checkingUpdate.value) return
        checkingUpdate.value = true
        lifecycleScope.launch {
            try {
                val info = apkUpdater.checkForUpdate()
                if (info != null) {
                    availableUpdate.value = info
                } else {
                    errorMessage.value = if (BuildConfig.APP_VERSION == "dev") {
                        "Development builds skip automatic update checks."
                    } else {
                        "You are on the latest version (${BuildConfig.APP_VERSION})."
                    }
                }
            } catch (e: Exception) {
                errorMessage.value = e.message ?: "Update check failed"
            } finally {
                checkingUpdate.value = false
            }
        }
    }
}
