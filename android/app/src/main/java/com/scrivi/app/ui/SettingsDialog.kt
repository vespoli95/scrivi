package com.scrivi.app.ui

import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.QrCodeScanner
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Button
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalClipboardManager
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.KeyboardCapitalization
import androidx.compose.ui.text.input.PasswordVisualTransformation
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import com.scrivi.app.BuildConfig
import com.scrivi.app.data.APP_THEMES
import com.scrivi.app.sync.SyncCredentials
import com.scrivi.app.sync.SyncState

@Composable
fun SettingsDialog(
    themeName: String,
    credentials: SyncCredentials?,
    syncState: SyncState,
    checkingUpdate: Boolean,
    onSelectTheme: (String) -> Unit,
    onScanQr: () -> Unit,
    onPairCode: (String) -> Unit,
    onConfigureManual: (String, String) -> Unit,
    onSyncNow: () -> Unit,
    onDisconnect: () -> Unit,
    onCheckForUpdates: () -> Unit,
    onDismiss: () -> Unit,
) {
    val palette = scriviPalette(themeName)
    val clipboard = LocalClipboardManager.current
    var showManual by remember { mutableStateOf(false) }
    var showPasteCode by remember { mutableStateOf(false) }
    var pairingCodeDraft by remember { mutableStateOf("") }
    var tokenDraft by remember { mutableStateOf("") }
    var gistDraft by remember { mutableStateOf("") }
    var confirmDisconnect by remember { mutableStateOf(false) }

    ScriviTheme(themeName) {
        AlertDialog(
        onDismissRequest = onDismiss,
        containerColor = palette.overlay,
        titleContentColor = palette.foreground,
        textContentColor = palette.foreground,
        title = { Text("Settings", fontWeight = FontWeight.Bold) },
        text = {
            Column(
                modifier = Modifier
                    .fillMaxWidth()
                    .heightIn(max = 460.dp)
                    .verticalScroll(rememberScrollState()),
                verticalArrangement = Arrangement.spacedBy(10.dp),
            ) {
                Text("App theme", fontWeight = FontWeight.SemiBold, fontSize = 14.sp)
                Row(
                    modifier = Modifier.fillMaxWidth(),
                    horizontalArrangement = Arrangement.spacedBy(6.dp),
                ) {
                    for (opt in APP_THEMES.take(3)) {
                        ThemeOptionChip(
                            label = opt,
                            selected = opt == themeName,
                            palette = palette,
                            onClick = { onSelectTheme(opt) },
                            modifier = Modifier.weight(1f),
                        )
                    }
                }
                Row(
                    modifier = Modifier.fillMaxWidth(),
                    horizontalArrangement = Arrangement.spacedBy(6.dp),
                ) {
                    for (opt in APP_THEMES.drop(3)) {
                        ThemeOptionChip(
                            label = opt,
                            selected = opt == themeName,
                            palette = palette,
                            onClick = { onSelectTheme(opt) },
                            modifier = Modifier.weight(1f),
                        )
                    }
                }

                HorizontalDivider(color = palette.border)

                Text("Cloud Sync (GitHub Gist)", fontWeight = FontWeight.SemiBold, fontSize = 14.sp)

                if (credentials != null) {
                    val statusText = when (syncState) {
                        SyncState.Disabled -> "Disabled"
                        is SyncState.Idle -> if (syncState.lastSyncedMs != null) "Synced" else "Connected"
                        SyncState.Syncing -> "Syncing..."
                        is SyncState.Error -> "Error: ${syncState.message}"
                    }
                    val statusColor = if (syncState is SyncState.Error) {
                        Color(225, 85, 95)
                    } else {
                        palette.muted
                    }
                    Text(
                        text = "Status: $statusText\nGist: ${credentials.gistId}",
                        color = statusColor,
                        fontSize = 13.sp,
                    )
                    Row(
                        modifier = Modifier.fillMaxWidth(),
                        horizontalArrangement = Arrangement.spacedBy(8.dp),
                    ) {
                        Button(
                            onClick = onSyncNow,
                            colors = ButtonDefaults.buttonColors(
                                containerColor = palette.primary,
                                contentColor = palette.onPrimary,
                            ),
                            modifier = Modifier.weight(1f),
                        ) {
                            Text("Sync now")
                        }
                        OutlinedButton(
                            onClick = { confirmDisconnect = true },
                            modifier = Modifier.weight(1f),
                        ) {
                            Text("Disconnect", color = palette.foreground)
                        }
                    }
                } else {
                    Text(
                        text = "Pair with Desktop Scrivi by scanning the QR code in Desktop Settings.",
                        color = palette.muted,
                        fontSize = 13.sp,
                    )
                    Button(
                        onClick = onScanQr,
                        colors = ButtonDefaults.buttonColors(
                            containerColor = palette.primary,
                            contentColor = palette.onPrimary,
                        ),
                        modifier = Modifier.fillMaxWidth(),
                    ) {
                        Icon(Icons.Default.QrCodeScanner, contentDescription = null)
                        Spacer(modifier = Modifier.padding(horizontal = 4.dp))
                        Text("Scan QR Code")
                    }
                    Row(
                        modifier = Modifier.fillMaxWidth(),
                        horizontalArrangement = Arrangement.spacedBy(8.dp),
                    ) {
                        OutlinedButton(
                            onClick = {
                                val clip = clipboard.getText()?.text.orEmpty()
                                if (clip.startsWith("scrivi://pair?")) {
                                    onPairCode(clip)
                                } else {
                                    showPasteCode = !showPasteCode
                                    showManual = false
                                }
                            },
                            modifier = Modifier.weight(1f),
                        ) {
                            Text("Paste code", color = palette.foreground, fontSize = 12.sp)
                        }
                        OutlinedButton(
                            onClick = {
                                showManual = !showManual
                                showPasteCode = false
                            },
                            modifier = Modifier.weight(1f),
                        ) {
                            Text("Manual token", color = palette.foreground, fontSize = 12.sp)
                        }
                    }

                    if (showPasteCode) {
                        OutlinedTextField(
                            value = pairingCodeDraft,
                            onValueChange = { pairingCodeDraft = it },
                            label = { Text("scrivi://pair?...") },
                            textStyle = TextStyle(color = palette.foreground, fontSize = 15.sp),
                            colors = scriviOutlinedTextFieldColors(palette),
                            keyboardOptions = KeyboardOptions(
                                capitalization = KeyboardCapitalization.None,
                                autoCorrectEnabled = false,
                            ),
                            singleLine = true,
                            modifier = Modifier.fillMaxWidth(),
                        )
                        Button(
                            onClick = { onPairCode(pairingCodeDraft) },
                            colors = ButtonDefaults.buttonColors(
                                containerColor = palette.primary,
                                contentColor = palette.onPrimary,
                            ),
                            modifier = Modifier.fillMaxWidth(),
                        ) {
                            Text("Connect")
                        }
                    }

                    if (showManual) {
                        OutlinedTextField(
                            value = tokenDraft,
                            onValueChange = { tokenDraft = it },
                            label = { Text("GitHub token (gist scope)") },
                            textStyle = TextStyle(color = palette.foreground, fontSize = 15.sp),
                            colors = scriviOutlinedTextFieldColors(palette),
                            keyboardOptions = KeyboardOptions(
                                capitalization = KeyboardCapitalization.None,
                                autoCorrectEnabled = false,
                            ),
                            visualTransformation = PasswordVisualTransformation(),
                            singleLine = true,
                            modifier = Modifier.fillMaxWidth(),
                        )
                        OutlinedTextField(
                            value = gistDraft,
                            onValueChange = { gistDraft = it },
                            label = { Text("Existing Gist ID (optional)") },
                            textStyle = TextStyle(color = palette.foreground, fontSize = 15.sp),
                            colors = scriviOutlinedTextFieldColors(palette),
                            keyboardOptions = KeyboardOptions(
                                capitalization = KeyboardCapitalization.None,
                                autoCorrectEnabled = false,
                            ),
                            singleLine = true,
                            modifier = Modifier.fillMaxWidth(),
                        )
                        Button(
                            onClick = { onConfigureManual(tokenDraft, gistDraft) },
                            colors = ButtonDefaults.buttonColors(
                                containerColor = palette.primary,
                                contentColor = palette.onPrimary,
                            ),
                            modifier = Modifier.fillMaxWidth(),
                        ) {
                            Text("Enable Sync")
                        }
                    }
                }

                HorizontalDivider(color = palette.border)

                Text("Updates (${BuildConfig.APP_VERSION})", fontWeight = FontWeight.SemiBold, fontSize = 14.sp)
                OutlinedButton(
                    onClick = onCheckForUpdates,
                    enabled = !checkingUpdate,
                    modifier = Modifier.fillMaxWidth(),
                ) {
                    Text(
                        text = if (checkingUpdate) "Checking..." else "Check for updates",
                        color = palette.foreground,
                    )
                }
            }
        },
        confirmButton = {
            TextButton(onClick = onDismiss) {
                Text("Close", color = palette.primary)
            }
        },
    )

    if (confirmDisconnect) {
        AlertDialog(
            onDismissRequest = { confirmDisconnect = false },
            containerColor = palette.overlay,
            titleContentColor = palette.foreground,
            textContentColor = palette.foreground,
            title = { Text("Disconnect sync?") },
            text = { Text("Stop syncing with GitHub Gist? Your local todos will be kept.") },
            confirmButton = {
                Button(
                    onClick = {
                        confirmDisconnect = false
                        onDisconnect()
                    },
                    colors = ButtonDefaults.buttonColors(
                        containerColor = palette.primary,
                        contentColor = palette.onPrimary,
                    ),
                ) {
                    Text("Yes")
                }
            },
            dismissButton = {
                TextButton(onClick = { confirmDisconnect = false }) {
                    Text("No", color = palette.muted)
                }
            },
        )
    }
    }
}

@Composable
private fun ThemeOptionChip(
    label: String,
    selected: Boolean,
    palette: ScriviPalette,
    onClick: () -> Unit,
    modifier: Modifier = Modifier,
) {
    Surface(
        onClick = onClick,
        shape = RoundedCornerShape(6.dp),
        color = if (selected) palette.primary else palette.button,
        border = BorderStroke(1.dp, palette.border),
        modifier = modifier.height(34.dp),
    ) {
        Row(
            modifier = Modifier.padding(horizontal = 8.dp),
            horizontalArrangement = Arrangement.Center,
            verticalAlignment = androidx.compose.ui.Alignment.CenterVertically,
        ) {
            Text(
                text = label,
                color = if (selected) palette.onPrimary else palette.foreground,
                fontSize = 13.sp,
                fontWeight = if (selected) FontWeight.SemiBold else FontWeight.Normal,
                maxLines = 1,
            )
        }
    }
}
