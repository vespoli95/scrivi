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
    private val prefs: SharedPreferences = createPrefs(context)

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

    fun load(): SyncCredentials? {
        val token = prefs.getString(KEY_TOKEN, null)?.trim().orEmpty()
        val gistId = prefs.getString(KEY_GIST_ID, null)?.trim().orEmpty()
        if (token.isEmpty() || gistId.isEmpty()) return null
        return SyncCredentials(token = token, gistId = gistId)
    }

    fun save(credentials: SyncCredentials, etag: String?) {
        prefs.edit()
            .putString(KEY_TOKEN, credentials.token.trim())
            .putString(KEY_GIST_ID, credentials.gistId.trim())
            .apply {
                if (etag.isNullOrBlank()) remove(KEY_ETAG) else putString(KEY_ETAG, etag)
            }
            .apply()
    }

    fun etag(): String? = prefs.getString(KEY_ETAG, null)?.takeIf { it.isNotBlank() }

    fun setEtag(etag: String?) {
        prefs.edit().apply {
            if (etag.isNullOrBlank()) remove(KEY_ETAG) else putString(KEY_ETAG, etag)
        }.apply()
    }

    fun clear() {
        prefs.edit()
            .remove(KEY_TOKEN)
            .remove(KEY_GIST_ID)
            .remove(KEY_ETAG)
            .apply()
    }

    companion object {
        private const val PREFS_NAME = "scrivi_sync_secure"
        private const val FALLBACK_PREFS_NAME = "scrivi_sync_prefs"
        private const val KEY_TOKEN = "sync_token"
        private const val KEY_GIST_ID = "sync_gist_id"
        private const val KEY_ETAG = "sync_etag"
    }
}
