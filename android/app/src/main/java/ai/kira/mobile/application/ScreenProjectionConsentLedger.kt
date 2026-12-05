package ai.kira.mobile.application

import android.app.Activity
import android.content.Intent
import java.util.UUID
import java.util.concurrent.ConcurrentHashMap

/** Ephemeral MediaProjection result data; never persisted and consumable only once by the dispatcher. */
internal class ScreenProjectionConsentLedger(
    private val nowMillis: () -> Long = System::currentTimeMillis
) {
    data class Consent(val resultCode: Int, val resultData: Intent)

    private data class Grant(
        val accountId: String,
        val deviceId: String,
        val resultCode: Int,
        val resultData: Intent,
        val expiresAtMillis: Long
    )

    private val grants = ConcurrentHashMap<String, Grant>()

    @Synchronized
    fun issue(accountId: String, deviceId: String, resultCode: Int, resultData: Intent): String {
        require(accountId.isNotBlank() && deviceId.isNotBlank())
        require(resultCode == Activity.RESULT_OK)
        val now = nowMillis().coerceAtLeast(0L)
        grants.entries.removeIf { it.value.expiresAtMillis < now }
        require(grants.size < MAX_GRANTS) { "Too many pending screen-capture grants." }
        val expiry = if (now > Long.MAX_VALUE - TTL_MILLIS) Long.MAX_VALUE else now + TTL_MILLIS
        val token = UUID.randomUUID().toString()
        grants[token] = Grant(accountId, deviceId, resultCode, Intent(resultData), expiry)
        return token
    }

    fun isValid(token: String?, accountId: String, deviceId: String): Boolean {
        if (token.isNullOrBlank()) return false
        val grant = grants[token] ?: return false
        val now = nowMillis().coerceAtLeast(0L)
        if (grant.expiresAtMillis < now) {
            grants.remove(token, grant)
            return false
        }
        return grant.accountId == accountId && grant.deviceId == deviceId
    }

    fun consume(token: String?, accountId: String, deviceId: String): Consent? {
        if (token.isNullOrBlank()) return null
        val grant = grants[token] ?: return null
        val now = nowMillis().coerceAtLeast(0L)
        if (grant.accountId != accountId || grant.deviceId != deviceId || grant.expiresAtMillis < now) {
            if (grant.expiresAtMillis < now) grants.remove(token, grant)
            return null
        }
        if (!grants.remove(token, grant)) return null
        return Consent(grant.resultCode, Intent(grant.resultData))
    }

    private companion object {
        const val TTL_MILLIS = 30_000L
        const val MAX_GRANTS = 8
    }
}