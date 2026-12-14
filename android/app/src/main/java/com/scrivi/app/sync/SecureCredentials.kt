package com.scrivi.app.sync

import android.content.Context
import android.content.SharedPreferences
import androidx.security.crypto.EncryptedSharedPreferences
import androidx.security.crypto.MasterKey

data class SyncCredentials(
    val token: String,
    val gistId: String,
)

class SecureCredentials(context: Context) {
    private val appContext = context.applicationContext
    private val lock = Any()
    private val prefs: SharedPreferences by lazy { createPrefs(appContext) }

    @Volatile
    private var loaded = false

    @Volatile
    private var cachedCredentials: SyncCredentials? = null

    @Volatile
    private var cachedEtag: String? = null

    private fun createPrefs(context: Context): SharedPreferences {
        return try {
            val masterKey = MasterKey.Builder(context)
                .setKeyScheme(MasterKey.KeyScheme.AES256_GCM)
                .build()
            EncryptedSharedPreferences.create(
                context,
                PREFS_NAME,
                masterKey,
                EncryptedSharedPreferences.PrefKeyEncryptionScheme.AES256_SIV,
                EncryptedSharedPreferences.PrefValueEncryptionScheme.AES256_GCM
            )
        } catch (_: Throwable) {
            context.getSharedPreferences(FALLBACK_PREFS_NAME, Context.MODE_PRIVATE)
        }
    }

    fun warmUp() {
        if (loaded) return
        synchronized(lock) {
            if (loaded) return
            val token = prefs.getString(KEY_TOKEN, null)?.trim().orEmpty()
            val gistId = prefs.getString(KEY_GIST_ID, null)?.trim().orEmpty()
            cachedCredentials = if (token.isEmpty() || gistId.isEmpty()) {
                null
            } else {
                SyncCredentials(token = token, gistId = gistId)
            }
            cachedEtag = prefs.getString(KEY_ETAG, null)?.takeIf { it.isNotBlank() }
            loaded = true
        }
    }

    fun peekCached(): SyncCredentials? = cachedCredentials

    fun load(): SyncCredentials? {
        if (!loaded) warmUp()
        return cachedCredentials
    }

    fun save(credentials: SyncCredentials, etag: String?) {
        val clean = SyncCredentials(
            token = credentials.token.trim(),
            gistId = credentials.gistId.trim(),
        )
        val cleanEtag = etag?.takeIf { it.isNotBlank() }
        synchronized(lock) {
            cachedCredentials = clean
            cachedEtag = cleanEtag
            loaded = true
            prefs.edit()
                .putString(KEY_TOKEN, clean.token)
                .putString(KEY_GIST_ID, clean.gistId)
                .apply {
                    if (cleanEtag == null) remove(KEY_ETAG) else putString(KEY_ETAG, cleanEtag)
                }
                .apply()
        }
    }

    fun etag(): String? {
        if (!loaded) warmUp()
        return cachedEtag
    }

    fun setEtag(etag: String?) {
        val cleanEtag = etag?.takeIf { it.isNotBlank() }
        synchronized(lock) {
            cachedEtag = cleanEtag
            loaded = true
            prefs.edit().apply {
                if (cleanEtag == null) remove(KEY_ETAG) else putString(KEY_ETAG, cleanEtag)
            }.apply()
        }
    }

    fun clear() {
        synchronized(lock) {
            cachedCredentials = null
            cachedEtag = null
            loaded = true
            prefs.edit()
                .remove(KEY_TOKEN)
                .remove(KEY_GIST_ID)
                .remove(KEY_ETAG)
                .apply()
        }
    }

    companion object {
        private const val PREFS_NAME = "scrivi_sync_secure"
        private const val FALLBACK_PREFS_NAME = "scrivi_sync_prefs"
        private const val KEY_TOKEN = "sync_token"
        private const val KEY_GIST_ID = "sync_gist_id"
        private const val KEY_ETAG = "sync_etag"
    }
}
