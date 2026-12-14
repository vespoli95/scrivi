package com.scrivi.app.sync

import com.scrivi.app.BuildConfig
import com.scrivi.app.data.SYNC_SCHEMA_VERSION
import com.scrivi.app.data.SyncSnapshot
import kotlinx.serialization.SerialName
import kotlinx.serialization.Serializable
import kotlinx.serialization.encodeToString
import kotlinx.serialization.json.Json
import okhttp3.MediaType.Companion.toMediaType
import okhttp3.OkHttpClient
import okhttp3.Request
import okhttp3.RequestBody.Companion.toRequestBody
import java.io.IOException
import java.util.concurrent.TimeUnit

const val SYNC_GIST_FILENAME = "scrivi-sync.json"
const val DEFAULT_GITHUB_API_BASE = "https://api.github.com"

sealed class FetchGistResult {
    data object NotModified : FetchGistResult()
    data class Updated(val snapshot: SyncSnapshot, val etag: String?) : FetchGistResult()
}

@Serializable
private data class GistFilePayload(val content: String)

@Serializable
private data class CreateGistPayload(
    val description: String,
    val public: Boolean,
    val files: Map<String, GistFilePayload>,
)

@Serializable
private data class UpdateGistPayload(
    val files: Map<String, GistFilePayload>,
)

@Serializable
private data class GistFileResponse(
    val content: String? = null,
    val truncated: Boolean = false,
    @SerialName("raw_url") val rawUrl: String? = null,
)

@Serializable
private data class GistResponse(
    val id: String = "",
    val files: Map<String, GistFileResponse> = emptyMap(),
)

class GistSyncClient(
    private val apiBase: String = DEFAULT_GITHUB_API_BASE,
    client: OkHttpClient? = null,
) {
    private val httpClient: OkHttpClient by lazy {
        client ?: OkHttpClient.Builder()
            .connectTimeout(15, TimeUnit.SECONDS)
            .readTimeout(25, TimeUnit.SECONDS)
            .writeTimeout(25, TimeUnit.SECONDS)
            .build()
    }
    private val json = Json {
        ignoreUnknownKeys = true
        prettyPrint = true
        encodeDefaults = true
    }

    private val mediaType = "application/json; charset=utf-8".toMediaType()

    private fun Request.Builder.withGitHubHeaders(token: String): Request.Builder =
        header("Authorization", "Bearer $token")
            .header("Accept", "application/vnd.github+json")
            .header("User-Agent", "scrivi-android/${BuildConfig.APP_VERSION}")
            .header("X-GitHub-Api-Version", "2022-11-28")

    private fun formatHttpError(action: String, code: Int): String = when (code) {
        401 -> "$action: GitHub rejected the token (401 Unauthorized)"
        403 -> "$action: GitHub denied access or rate-limited (403)"
        404 -> "$action: sync Gist not found (404)"
        else -> "$action: GitHub returned HTTP $code"
    }

    fun createSyncGist(token: String, snapshot: SyncSnapshot): Pair<String, String?> {
        val canonical = canonicalizeSnapshot(snapshot)
        val content = json.encodeToString(canonical)
        val bodyText = json.encodeToString(
            CreateGistPayload(
                description = "Scrivi synced todos",
                public = false,
                files = mapOf(SYNC_GIST_FILENAME to GistFilePayload(content))
            )
        )
        val url = "${apiBase.trimEnd('/')}/gists"
        val req = Request.Builder()
            .url(url)
            .withGitHubHeaders(token)
            .post(bodyText.toRequestBody(mediaType))
            .build()

        httpClient.newCall(req).execute().use { resp ->
            if (!resp.isSuccessful) {
                throw IOException(formatHttpError("Create sync Gist", resp.code))
            }
            val etag = resp.header("ETag")
            val respStr = resp.body?.string().orEmpty()
            val parsed = json.decodeFromString<GistResponse>(respStr)
            if (parsed.id.isBlank()) {
                throw IOException("GitHub returned an empty Gist ID")
            }
            return parsed.id to etag
        }
    }

    fun fetchSyncGist(token: String, gistId: String, etag: String?): FetchGistResult {
        val url = "${apiBase.trimEnd('/')}/gists/${gistId.trim()}"
        val builder = Request.Builder()
            .url(url)
            .withGitHubHeaders(token)
            .get()
        if (!etag.isNullOrBlank()) {
            builder.header("If-None-Match", etag)
        }
        httpClient.newCall(builder.build()).execute().use { resp ->
            if (resp.code == 304) {
                return FetchGistResult.NotModified
            }
            if (!resp.isSuccessful) {
                throw IOException(formatHttpError("Fetch sync Gist", resp.code))
            }
            val newEtag = resp.header("ETag")
            val respStr = resp.body?.string().orEmpty()
            val parsed = json.decodeFromString<GistResponse>(respStr)
            val file = parsed.files[SYNC_GIST_FILENAME]
                ?: return FetchGistResult.Updated(SyncSnapshot(), newEtag)

            val rawContent = if (file.truncated) {
                val rawUrl = file.rawUrl
                    ?: throw IOException("Truncated Gist file has no raw_url")
                val rawReq = Request.Builder()
                    .url(rawUrl)
                    .header("User-Agent", "scrivi-android/${BuildConfig.APP_VERSION}")
                    .get()
                    .build()
                httpClient.newCall(rawReq).execute().use { rawResp ->
                    if (!rawResp.isSuccessful) {
                        throw IOException(formatHttpError("Fetch raw sync file", rawResp.code))
                    }
                    rawResp.body?.string().orEmpty()
                }
            } else {
                file.content.orEmpty()
            }

            if (rawContent.isBlank()) {
                return FetchGistResult.Updated(SyncSnapshot(), newEtag)
            }

            val snapshot = json.decodeFromString<SyncSnapshot>(rawContent)
            if (snapshot.schemaVersion > SYNC_SCHEMA_VERSION) {
                throw IOException(
                    "Remote sync format v${snapshot.schemaVersion} is newer than this app supports (v$SYNC_SCHEMA_VERSION); please update Scrivi"
                )
            }
            return FetchGistResult.Updated(canonicalizeSnapshot(snapshot), newEtag)
        }
    }

    fun updateSyncGist(token: String, gistId: String, snapshot: SyncSnapshot): String? {
        val canonical = canonicalizeSnapshot(snapshot)
        val content = json.encodeToString(canonical)
        val bodyText = json.encodeToString(
            UpdateGistPayload(files = mapOf(SYNC_GIST_FILENAME to GistFilePayload(content)))
        )
        val url = "${apiBase.trimEnd('/')}/gists/${gistId.trim()}"
        val req = Request.Builder()
            .url(url)
            .withGitHubHeaders(token)
            .patch(bodyText.toRequestBody(mediaType))
            .build()

        httpClient.newCall(req).execute().use { resp ->
            if (!resp.isSuccessful) {
                throw IOException(formatHttpError("Upload sync Gist", resp.code))
            }
            return resp.header("ETag")
        }
    }
}
