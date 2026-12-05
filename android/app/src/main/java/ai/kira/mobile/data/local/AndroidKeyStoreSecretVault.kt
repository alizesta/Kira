package ai.kira.mobile.data.local

import android.security.keystore.KeyGenParameterSpec
import android.security.keystore.KeyProperties
import android.util.Base64
import ai.kira.mobile.domain.model.ProviderCatalog
import java.nio.charset.StandardCharsets
import java.security.InvalidKeyException
import java.security.KeyStore
import javax.crypto.Cipher
import javax.crypto.KeyGenerator
import javax.crypto.SecretKey
import javax.crypto.spec.GCMParameterSpec

/** Per-provider AES-GCM keys; plaintext credentials never leave this adapter. */
internal class AndroidKeyStoreSecretVault {
    fun encrypt(providerId: String, value: String): String {
        require(value.isNotBlank())
        val alias = aliasFor(providerId)
        val payload = try {
            encryptWith(getOrCreateKey(alias), value)
        } catch (_: InvalidKeyException) {
            deleteKey(alias)
            encryptWith(createKey(alias), value)
        }
        return Base64.encodeToString(payload, Base64.NO_WRAP)
    }

    fun decrypt(providerId: String, value: String): String {
        if (value.isBlank()) throw IllegalStateException("Provider credential is missing.")
        return try {
            val payload = Base64.decode(value, Base64.NO_WRAP)
            require(payload.size > IV_LENGTH)
            val cipher = Cipher.getInstance("AES/GCM/NoPadding")
            cipher.init(
                Cipher.DECRYPT_MODE,
                getOrCreateKey(aliasFor(providerId)),
                GCMParameterSpec(TAG_LENGTH_BITS, payload.copyOfRange(0, IV_LENGTH))
            )
            String(cipher.doFinal(payload.copyOfRange(IV_LENGTH, payload.size)), StandardCharsets.UTF_8)
        } catch (error: Exception) {
            throw IllegalStateException("Stored provider credential cannot be decrypted; reconnect is required.", error)
        }
    }

    private fun encryptWith(key: SecretKey, value: String): ByteArray {
        val cipher = Cipher.getInstance("AES/GCM/NoPadding")
        cipher.init(Cipher.ENCRYPT_MODE, key)
        return cipher.iv + cipher.doFinal(value.toByteArray(StandardCharsets.UTF_8))
    }

    private fun getOrCreateKey(alias: String): SecretKey {
        val store = KeyStore.getInstance("AndroidKeyStore").apply { load(null) }
        return (store.getKey(alias, null) as? SecretKey) ?: createKey(alias)
    }

    private fun createKey(alias: String): SecretKey {
        val generator = KeyGenerator.getInstance(KeyProperties.KEY_ALGORITHM_AES, "AndroidKeyStore")
        generator.init(
            KeyGenParameterSpec.Builder(alias, KeyProperties.PURPOSE_ENCRYPT or KeyProperties.PURPOSE_DECRYPT)
                .setBlockModes(KeyProperties.BLOCK_MODE_GCM)
                .setEncryptionPaddings(KeyProperties.ENCRYPTION_PADDING_NONE)
                .setRandomizedEncryptionRequired(true)
                .build()
        )
        return generator.generateKey()
    }

    fun deleteAllKeys() {
        val store = KeyStore.getInstance("AndroidKeyStore").apply { load(null) }
        val aliases = java.util.Collections.list(store.aliases())
            .filter { it.startsWith(PROVIDER_ALIAS_PREFIX) }
        aliases.forEach { store.deleteEntry(it) }
    }

    private fun deleteKey(alias: String) {
        KeyStore.getInstance("AndroidKeyStore").apply {
            load(null)
            if (containsAlias(alias)) deleteEntry(alias)
        }
    }

    private fun aliasFor(providerId: String): String =
        PROVIDER_ALIAS_PREFIX + ProviderCatalog.get(providerId).id + ".v1"

    private companion object {
        const val PROVIDER_ALIAS_PREFIX = "kira.android.provider."
        const val IV_LENGTH = 12
        const val TAG_LENGTH_BITS = 128
    }
}
