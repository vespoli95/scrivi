package com.scrivi.app.updates

import android.content.Context
import android.content.Intent
import androidx.core.content.FileProvider
import com.scrivi.app.BuildConfig
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import kotlinx.serialization.SerialName
import kotlinx.serialization.Serializable
import kotlinx.serialization.json.Json
import okhttp3.OkHttpClient
import okhttp3.Request
import java.io.File
import java.io.IOException
import java.security.MessageDigest
import java.util.concurrent.TimeUnit

data class AndroidUpdateInfo(
    val version: String,
    val downloadUrl: String,
)

@Serializable
private data class ReleaseAsset(val name: String)

@Serializable
private data class ReleaseMetadata(
    @SerialName("tag_name") val tagName: String,
    val draft: Boolean = false,
    val prerelease: Boolean = false,
    val assets: List<ReleaseAsset> = emptyList(),
)

fun parseVersion(value: String): Triple<Int, Int, Int>? {
    val match = Regex("""^v(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)$""")
        .matchEntire(value.trim()) ?: return null
    val major = match.groupValues[1].toIntOrNull() ?: return null
    val minor = match.groupValues[2].toIntOrNull() ?: return null
    val patch = match.groupValues[3].toIntOrNull() ?: return null
    if (major > 65535 || minor > 65535 || patch > 65535) return null
    return Triple(major, minor, patch)
}

fun isNewerVersion(current: String, latest: String): Boolean {
    val latestParsed = parseVersion(latest) ?: return false
    val currentParsed = parseVersion(current) ?: return false
    if (latestParsed.first != currentParsed.first) return latestParsed.first > currentParsed.first
    if (latestParsed.second != currentParsed.second) return latestParsed.second > currentParsed.second
    return latestParsed.third > currentParsed.third
}

fun sha256Hex(bytes: ByteArray): String {
    val digest = MessageDigest.getInstance("SHA-256").digest(bytes)
    return digest.joinToString("") { "%02x".format(it) }
}

fun isValidSha256Hex(text: String): Boolean {
    val trimmed = text.trim()
    return trimmed.length == 64 && trimmed.all { it in '0'..'9' || it in 'a'..'f' || it in 'A'..'F' }
}

class ApkUpdater(
    client: OkHttpClient? = null,
) {
    private val httpClient: OkHttpClient by lazy {
        client ?: OkHttpClient.Builder()
            .connectTimeout(15, TimeUnit.SECONDS)
            .readTimeout(120, TimeUnit.SECONDS)
            .build()
    }
    private val json = Json { ignoreUnknownKeys = true }

    suspend fun checkForUpdate(
        repository: String = BuildConfig.RELEASE_REPOSITORY,
        currentVersion: String = BuildConfig.APP_VERSION,
    ): AndroidUpdateInfo? = withContext(Dispatchers.IO) {
        if (currentVersion == "dev") return@withContext null
        val endpoint = "https://api.github.com/repos/$repository/releases/latest"
        val req = Request.Builder()
            .url(endpoint)
            .header("Accept", "application/vnd.github+json")
            .header("User-Agent", "scrivi-android/$currentVersion")
            .get()
            .build()

        httpClient.newCall(req).execute().use { resp ->
            if (resp.code == 404) return@withContext null
            if (!resp.isSuccessful) {
                throw IOException("Check for updates: GitHub returned HTTP ${resp.code}")
            }
            val meta = json.decodeFromString<ReleaseMetadata>(resp.body?.string().orEmpty())
            if (meta.draft || meta.prerelease) return@withContext null
            if (!isNewerVersion(currentVersion, meta.tagName)) return@withContext null

            val filename = "scrivi-${meta.tagName}-android.apk"
            if (meta.assets.none { it.name == filename }) {
                return@withContext null
            }
            AndroidUpdateInfo(
                version = meta.tagName,
                downloadUrl = "https://github.com/$repository/releases/download/${meta.tagName}/$filename",
            )
        }
    }

    suspend fun downloadAndVerifyApk(context: Context, downloadUrl: String): File =
        withContext(Dispatchers.IO) {
            val shaReq = Request.Builder()
                .url("$downloadUrl.sha256")
                .header("User-Agent", "scrivi-android/${BuildConfig.APP_VERSION}")
                .get()
                .build()
            val expectedHex = httpClient.newCall(shaReq).execute().use { resp ->
                if (!resp.isSuccessful) {
                    throw IOException("Download update checksum failed: HTTP ${resp.code}")
                }
                val text = resp.body?.string().orEmpty().trim()
                if (!isValidSha256Hex(text)) {
                    throw IOException("Invalid APK checksum")
                }
                text.lowercase()
            }

            val apkReq = Request.Builder()
                .url(downloadUrl)
                .header("User-Agent", "scrivi-android/${BuildConfig.APP_VERSION}")
                .get()
                .build()
            val dir = File(context.cacheDir, "updates").apply { mkdirs() }
            val tempFile = File(dir, "update-download.apk")
            val finalFile = File(dir, "scrivi-update.apk")

            httpClient.newCall(apkReq).execute().use { resp ->
                if (!resp.isSuccessful) {
                    throw IOException("Download APK failed: HTTP ${resp.code}")
                }
                val body = resp.body ?: throw IOException("Empty APK response")
                val digest = MessageDigest.getInstance("SHA-256")
                tempFile.outputStream().use { out ->
                    body.byteStream().use { input ->
                        val buffer = ByteArray(64 * 1024)
                        while (true) {
                            val n = input.read(buffer)
                            if (n <= 0) break
                            out.write(buffer, 0, n)
                            digest.update(buffer, 0, n)
                        }
                    }
                }
                val actualHex = digest.digest().joinToString("") { "%02x".format(it) }
                if (actualHex != expectedHex) {
                    tempFile.delete()
                    throw IOException("APK checksum does not match; update was not installed")
                }
            }

            if (finalFile.exists()) finalFile.delete()
            if (!tempFile.renameTo(finalFile)) {
                tempFile.copyTo(finalFile, overwrite = true)
                tempFile.delete()
            }
            finalFile
        }

    fun createInstallIntent(context: Context, apkFile: File): Intent {
        val uri = FileProvider.getUriForFile(
            context,
            "${context.packageName}.fileprovider",
            apkFile
        )
        return Intent(Intent.ACTION_VIEW).apply {
            setDataAndType(uri, "application/vnd.android.package-archive")
            addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION)
            addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
        }
    }
}
