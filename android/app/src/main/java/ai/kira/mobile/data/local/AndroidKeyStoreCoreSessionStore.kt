package ai.kira.mobile.data.local

import android.content.Context
import android.security.keystore.KeyGenParameterSpec
import android.security.keystore.KeyProperties
import android.util.Base64
import java.nio.charset.StandardCharsets
import java.security.KeyStore
import android.security.keystore.KeyPermanentlyInvalidatedException
import javax.crypto.Cipher
import javax.crypto.KeyGenerator
import javax.crypto.SecretKey
import javax.crypto.spec.GCMParameterSpec

/** Persists only AES-GCM ciphertext; the encryption key is non-exportable in Android Keystore. */
internal class AndroidKeyStoreCoreSessionStore(context: Context) : CoreSessionTokenStore {
    private val preferences = context.applicationContext.getSharedPreferences(PREFERENCES_NAME, Context.MODE_PRIVATE)
    private val lock = Any()

    override fun read(): StoredCoreSessionTokens? = synchronized(lock) {
        val encryptedAccess = preferences.getString(ACCESS_TOKEN_KEY, null)
        val encryptedRefresh = preferences.getString(REFRESH_TOKEN_KEY, null)
        if (encryptedAccess == null && encryptedRefresh == null) return@synchronized null
        if (encryptedAccess.isNullOrBlank() || encryptedRefresh.isNullOrBlank()) {
            clearLocked()
            throw IllegalStateException("Stored Kira Core session is incomplete; sign in again.")
        }
        try {
            StoredCoreSessionTokens(
                accessToken = decrypt(encryptedAccess, ACCESS_AAD),
                refreshToken = decrypt(encryptedRefresh, REFRESH_AAD),
                accountId = preferences.getString(ACCOUNT_ID_KEY, null),
                expiresAtEpochSeconds = preferences.getLong(EXPIRES_AT_KEY, 0L).takeIf { it > 0L },
                deviceRegistered = preferences.getBoolean(DEVICE_REGISTERED_KEY, false)
            )
        } catch (error: Exception) {
            deleteKey()
            clearLocked()
            throw IllegalStateException("Stored Kira Core session is unavailable; sign in again.", error)
        }
    }

    override fun save(tokens: StoredCoreSessionTokens) = synchronized(lock) {
        require(tokens.accessToken.isNotBlank() && tokens.accessToken.length <= MAX_TOKEN_CHARS)
        require(tokens.refreshToken.isNotBlank() && tokens.refreshToken.length <= MAX_TOKEN_CHARS)
        require(tokens.accountId == null || (tokens.accountId.length <= MAX_ACCOUNT_ID_CHARS && tokens.accountId.none { it.isISOControl() }))
        val editor = preferences.edit()
            .putString(ACCESS_TOKEN_KEY, encrypt(tokens.accessToken, ACCESS_AAD))
            .putString(REFRESH_TOKEN_KEY, encrypt(tokens.refreshToken, REFRESH_AAD))
            .putLong(EXPIRES_AT_KEY, tokens.expiresAtEpochSeconds ?: 0L)
            .putBoolean(DEVICE_REGISTERED_KEY, tokens.deviceRegistered)
        if (tokens.accountId == null) editor.remove(ACCOUNT_ID_KEY)
        else editor.putString(ACCOUNT_ID_KEY, tokens.accountId)
        if (!editor.commit()) throw IllegalStateException("Kira Core session could not be stored securely.")
    }

    override fun accessToken(): String? = read()?.accessToken

    override fun clear() = synchronized(lock) { clearLocked() }

    /** Removes the encrypted local session and its app-owned Keystore key. */
    fun erase() = synchronized(lock) {
        clearLocked()
        deleteKey()
    }

    private fun clearLocked() {
        if (!preferences.edit().clear().commit()) {
            throw IllegalStateException("Kira Core session could not be cleared from local storage.")
        }
    }

    private fun encrypt(value: String, aad: String): String {
        return try {
            encryptWithKey(value, aad)
        } catch (_: KeyPermanentlyInvalidatedException) {
            deleteKey()
            encryptWithKey(value, aad)
        }
    }

    private fun encryptWithKey(value: String, aad: String): String {
        val cipher = Cipher.getInstance("AES/GCM/NoPadding")
        cipher.init(Cipher.ENCRYPT_MODE, getOrCreateKey())
        cipher.updateAAD(aad.toByteArray(StandardCharsets.UTF_8))
        val combined = cipher.iv + cipher.doFinal(value.toByteArray(StandardCharsets.UTF_8))
        return Base64.encodeToString(combined, Base64.NO_WRAP)
    }

    private fun decrypt(value: String, aad: String): String {
        val combined = Base64.decode(value, Base64.NO_WRAP)
        require(combined.size > IV_LENGTH + TAG_LENGTH_BYTES)
        val cipher = Cipher.getInstance("AES/GCM/NoPadding")
        cipher.init(
            Cipher.DECRYPT_MODE,
            getOrCreateKey(),
            GCMParameterSpec(TAG_LENGTH_BITS, combined.copyOfRange(0, IV_LENGTH))
        )
        cipher.updateAAD(aad.toByteArray(StandardCharsets.UTF_8))
        return String(cipher.doFinal(combined.copyOfRange(IV_LENGTH, combined.size)), StandardCharsets.UTF_8)
    }

    private fun deleteKey() {
        KeyStore.getInstance("AndroidKeyStore").apply {
            load(null)
            if (containsAlias(KEY_ALIAS)) deleteEntry(KEY_ALIAS)
        }
    }

    private fun getOrCreateKey(): SecretKey {
        val store = KeyStore.getInstance("AndroidKeyStore").apply { load(null) }
        (store.getKey(KEY_ALIAS, null) as? SecretKey)?.let { return it }
        val generator = KeyGenerator.getInstance(KeyProperties.KEY_ALGORITHM_AES, "AndroidKeyStore")
        generator.init(
            KeyGenParameterSpec.Builder(KEY_ALIAS, KeyProperties.PURPOSE_ENCRYPT or KeyProperties.PURPOSE_DECRYPT)
                .setBlockModes(KeyProperties.BLOCK_MODE_GCM)
                .setEncryptionPaddings(KeyProperties.ENCRYPTION_PADDING_NONE)
                .setRandomizedEncryptionRequired(true)
                .build()
        )
        return generator.generateKey()
    }

    private companion object {
        const val PREFERENCES_NAME = "kira_core_session_v1"
        const val KEY_ALIAS = "kira.android.core.session.v1"
        const val ACCESS_TOKEN_KEY = "access_token"
        const val REFRESH_TOKEN_KEY = "refresh_token"
        const val ACCOUNT_ID_KEY = "account_id"
        const val EXPIRES_AT_KEY = "expires_at_epoch_seconds"
        const val DEVICE_REGISTERED_KEY = "device_registered"
        const val ACCESS_AAD = "kira-core-access-v1"
        const val REFRESH_AAD = "kira-core-refresh-v1"
        const val IV_LENGTH = 12
        const val TAG_LENGTH_BITS = 128
        const val TAG_LENGTH_BYTES = TAG_LENGTH_BITS / 8
        const val MAX_TOKEN_CHARS = 8192
        const val MAX_ACCOUNT_ID_CHARS = 128
    }
}
