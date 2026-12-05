package ai.kira.mobile.application

import java.util.UUID
import java.util.concurrent.ConcurrentHashMap

/** In-memory, one-use grants bound to the exact invocation payload and identity scope. */
internal class CapabilityConfirmationLedger(
    private val nowMillis: () -> Long = System::currentTimeMillis,
    private val ttlMillis: Long = DEFAULT_TTL_MILLIS,
    private val maxEntries: Int = DEFAULT_MAX_ENTRIES
) {
    private data class Grant(
        val capabilityId: String,
        val accountId: String,
        val deviceId: String,
        val characterId: String?,
        val inputDigest: String,
        val expiresAtMillis: Long
    )

    private val grants = ConcurrentHashMap<String, Grant>()

    init {
        require(ttlMillis in 1L..MAX_TTL_MILLIS)
        require(maxEntries in 1..MAX_ENTRIES)
    }

    @Synchronized
    fun issue(
        capabilityId: String,
        accountId: String,
        deviceId: String,
        characterId: String?,
        inputDigest: String
    ): String {
        require(capabilityId.isNotBlank() && accountId.isNotBlank() && deviceId.isNotBlank())
        require(inputDigest.matches(Regex("[a-f0-9]{64}")))
        val now = nowMillis().coerceAtLeast(0L)
        grants.entries.removeIf { it.value.expiresAtMillis < now }
        require(grants.size < maxEntries) { "Too many pending capability confirmations." }
        val expiry = if (now > Long.MAX_VALUE - ttlMillis) Long.MAX_VALUE else now + ttlMillis
        val token = UUID.randomUUID().toString()
        grants[token] = Grant(capabilityId, accountId, deviceId, characterId, inputDigest, expiry)
        return token
    }

    fun consume(
        token: String?,
        capabilityId: String,
        accountId: String,
        deviceId: String,
        characterId: String?,
        inputDigest: String
    ): Boolean {
        if (token.isNullOrBlank()) return false
        val grant = grants[token] ?: return false
        val now = nowMillis().coerceAtLeast(0L)
        val matches = grant.capabilityId == capabilityId &&
            grant.accountId == accountId &&
            grant.deviceId == deviceId &&
            grant.characterId == characterId &&
            grant.inputDigest == inputDigest &&
            grant.expiresAtMillis >= now
        if (!matches) {
            if (grant.expiresAtMillis < now) grants.remove(token, grant)
            return false
        }
        return grants.remove(token, grant)
    }

    companion object {
        const val DEFAULT_TTL_MILLIS = 60_000L
        const val DEFAULT_MAX_ENTRIES = 128
        const val MAX_TTL_MILLIS = 300_000L
        const val MAX_ENTRIES = 512
    }
}