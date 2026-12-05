package ai.kira.mobile.platform.rust

import ai.kira.mobile.domain.model.AccountId
import ai.kira.mobile.domain.model.CharacterId
import ai.kira.mobile.domain.model.DeviceId
import kotlinx.coroutines.sync.Mutex
import java.io.File
import java.io.IOException
import kotlinx.coroutines.CancellationException
import java.security.MessageDigest

/**
 * Device-mode adapter for the shared Rust Memory and Emotion domain engines.
 *
 * Each active account/device gets one process-local session per character. Data is kept
 * under the app-private files directory and never placed in shared storage or Core sync.
 */
class RustDomainRepository(private val filesDirectory: File) {
    private val sessionMutex = Mutex()
    private val sessions = mutableMapOf<String, RustEngineSession>()
    private var activeOwnerScope: String? = null

    private companion object { const val MAX_QUERY_CHARS = 500 }

    suspend fun retrieveMemoryContext(
        accountId: AccountId,
        deviceId: DeviceId,
        characterId: CharacterId,
        query: String,
        limit: Int = 6
    ): List<String> {
        val boundedQuery = safePrefix(query.trim(), MAX_QUERY_CHARS)
        if (boundedQuery.isBlank()) return emptyList()
        return try {
            sessionFor(accountId, deviceId, characterId)
                .retrieveMemories(boundedQuery, limit)
                .mapNotNull { fact ->
                    fact.optString("text")
                        .takeIf { it.isNotBlank() && it != "null" }
                }
        } catch (cancelled: CancellationException) {
            throw cancelled
        } catch (_: NativeBridgeException) {
            emptyList()
        } catch (_: IOException) {
            emptyList()
        } catch (_: LinkageError) {
            emptyList()
        }
    }

    /** User-authored, explicitly requested memory write. requestId is the idempotency key. */
    suspend fun remember(
        accountId: AccountId,
        deviceId: DeviceId,
        characterId: CharacterId,
        requestId: String,
        text: String
    ) = sessionFor(accountId, deviceId, characterId).addMemoryNote(text, requestId)

    /** Typed, character-bound event supplied by a trusted application classifier/runtime. */
    suspend fun applyEmotionEvent(
        accountId: AccountId,
        deviceId: DeviceId,
        characterId: CharacterId,
        event: org.json.JSONObject
    ): org.json.JSONObject {
        require(event.optString("character_id") == characterId.value) {
            "Emotion event scope does not match the requested character."
        }
        return sessionFor(accountId, deviceId, characterId).applyEmotionEvent(event)
    }

    suspend fun emotionSnapshot(
        accountId: AccountId,
        deviceId: DeviceId,
        characterId: CharacterId
    ): org.json.JSONObject = sessionFor(accountId, deviceId, characterId).emotionSnapshot()

    suspend fun closeAll() {
        sessionMutex.lock()
        try {
            val active = sessions.values.toList()
            sessions.clear()
            activeOwnerScope = null
            active.forEach { it.close() }
        } finally {
            sessionMutex.unlock()
        }
    }

    private suspend fun sessionFor(
        accountId: AccountId,
        deviceId: DeviceId,
        characterId: CharacterId
    ): RustEngineSession {
        val ownerScope = accountId.value + "\u0000" + deviceId.value
        val sessionKey = ownerScope + "\u0000" + characterId.value
        sessionMutex.lock()
        try {
            if (activeOwnerScope != null && activeOwnerScope != ownerScope) {
                val stale = sessions.values.toList()
                sessions.clear()
                activeOwnerScope = ownerScope
                stale.forEach { it.close() }
            } else if (activeOwnerScope == null) {
                activeOwnerScope = ownerScope
            }
            sessions[sessionKey]?.let { return it }

            val scopeHash = sha256(ownerScope)
            val directory = File(
                filesDirectory,
                "kira-native/" + scopeHash + "/" + characterId.value
            )
            return RustEngineBridge.openSession(filesDirectory, characterId.value, directory).also {
                sessions[sessionKey] = it
            }
        } finally {
            sessionMutex.unlock()
        }
    }

    private fun safePrefix(value: String, maxChars: Int): String {
        if (value.length <= maxChars) return value
        var end = maxChars
        if (end > 0 && end < value.length &&
            Character.isHighSurrogate(value[end - 1]) && Character.isLowSurrogate(value[end])
        ) {
            end--
        }
        return value.substring(0, end)
    }

    private fun sha256(value: String): String {
        val digest = MessageDigest.getInstance("SHA-256").digest(value.toByteArray(Charsets.UTF_8))
        val alphabet = "0123456789abcdef"
        return buildString(digest.size * 2) {
            digest.forEach { byte ->
                val unsigned = byte.toInt() and 0xff
                append(alphabet[unsigned ushr 4])
                append(alphabet[unsigned and 0x0f])
            }
        }
    }
}
