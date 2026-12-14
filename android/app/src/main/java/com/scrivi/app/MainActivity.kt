package com.scrivi.app

import android.content.Intent
import android.os.Bundle
import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Button
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.LifecycleEventObserver
import androidx.lifecycle.lifecycleScope
import com.journeyapps.barcodescanner.ScanContract
import com.journeyapps.barcodescanner.ScanOptions
import com.scrivi.app.data.ScriviDb
import com.scrivi.app.sync.SecureCredentials
import com.scrivi.app.sync.SyncManager
import com.scrivi.app.ui.MainScreen
import com.scrivi.app.ui.SettingsDialog
import com.scrivi.app.ui.scriviPalette
import com.scrivi.app.updates.AndroidUpdateInfo
import com.scrivi.app.updates.ApkUpdater
import kotlinx.coroutines.launch

class MainActivity : ComponentActivity() {
    private lateinit var db: ScriviDb
    private lateinit var credentials: SecureCredentials
    private lateinit var syncManager: SyncManager
    private val apkUpdater = ApkUpdater()

    private val refreshTick = mutableIntStateOf(0)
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
            onDataChanged = { refreshTick.intValue++ },
        )

        handlePairingIntent(intent)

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
            val tick = refreshTick.intValue
            val themeName = remember(tick) { db.appTheme() }
            val categories = remember(tick) { db.listCategories() }
            val todos = remember(tick) { db.listTodos() }
            val syncState by syncManager.state.collectAsState()
            var showSettings by remember { mutableStateOf(false) }

            MainScreen(
                themeName = themeName,
                categories = categories,
                todos = todos,
                syncState = syncState,
                onRefreshSync = { syncManager.syncNow(forcePush = false) },
                onOpenSettings = { showSettings = true },
                onAddCategory = { name, icon ->
                    runDbAction {
                        db.addCategory(name, icon)
                        syncManager.schedulePushAfterEdit()
                    }
                },
                onSetCategoryIcon = { id, icon ->
                    runDbAction {
                        db.setCategoryIcon(id, icon)
                        syncManager.schedulePushAfterEdit()
                    }
                },
                onSetCategoryColor = { id, color ->
                    runDbAction {
                        db.setCategoryColor(id, color)
                        syncManager.schedulePushAfterEdit()
                    }
                },
                onMoveCategory = { id, idx ->
                    runDbAction {
                        db.moveCategory(id, idx)
                        syncManager.schedulePushAfterEdit()
                    }
                },
                onDeleteCategory = { id ->
                    runDbAction {
                        db.deleteCategory(id)
                        syncManager.schedulePushAfterEdit()
                    }
                },
                onAddTodo = { catId, title ->
                    runDbAction {
                        db.addTodo(title, catId)
                        syncManager.schedulePushAfterEdit()
                    }
                },
                onToggleTodoDone = { id, done ->
                    runDbAction {
                        db.setDone(id, done)
                        syncManager.schedulePushAfterEdit()
                    }
                },
                onToggleTodoPriority = { id, high ->
                    runDbAction {
                        db.setHighPriority(id, high)
                        syncManager.schedulePushAfterEdit()
                    }
                },
                onEditTodo = { id, title ->
                    runDbAction {
                        db.setTitle(id, title)
                        syncManager.schedulePushAfterEdit()
                    }
                },
                onMoveTodo = { id, catId, parentId, index ->
                    runDbAction {
                        db.moveTodoTo(id, catId, parentId, index)
                        syncManager.schedulePushAfterEdit()
                    }
                },
                onDeleteTodo = { id ->
                    runDbAction {
                        db.deleteTodo(id)
                        syncManager.schedulePushAfterEdit()
                    }
                },
            )

            if (showSettings) {
                SettingsDialog(
                    themeName = themeName,
                    credentials = syncManager.currentCredentials(),
                    syncState = syncState,
                    checkingUpdate = checkingUpdate.value,
                    onSelectTheme = { theme ->
                        runDbAction {
                            db.setAppTheme(theme)
                            syncManager.schedulePushAfterEdit()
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

            val palette = scriviPalette(themeName)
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

    private fun runDbAction(block: () -> Unit) {
        try {
            block()
            refreshTick.intValue++
        } catch (e: Exception) {
            errorMessage.value = e.message ?: "Operation failed"
        }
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
