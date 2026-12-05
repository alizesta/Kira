package ai.kira.mobile.application

import ai.kira.mobile.domain.model.CapabilityExecutionResult
import ai.kira.mobile.domain.model.CapabilityInvocation
import java.security.MessageDigest
import java.util.ArrayDeque

/** Bounded in-memory audit metadata. Inputs, outputs, confirmation tokens and document text are never stored. */
internal class CapabilityAuditTrail(
    private val nowMillis: () -> Long = System::currentTimeMillis,
    private val capacity: Int = DEFAULT_CAPACITY
) {
    data class Event(
        val timestampMillis: Long,
        val capabilityId: String,
        val origin: String,
        val scopeFingerprint: String,
        val success: Boolean,
        val safeErrorCode: String?
    )

    private val events = ArrayDeque<Event>()

    init {
        require(capacity in 1..MAX_CAPACITY)
    }

    @Synchronized
    fun record(invocation: CapabilityInvocation, result: CapabilityExecutionResult) {
        val account = invocation.accountId.value
        val device = invocation.deviceId.value
        val fingerprint = sha256(account + ":" + device).take(16)
        val event = Event(
            timestampMillis = nowMillis().coerceAtLeast(0L),
            capabilityId = invocation.capabilityId.take(128).filter { it.isLetterOrDigit() || it in "._-" },
            origin = invocation.origin.name,
            scopeFingerprint = fingerprint,
            success = result.success,
            safeErrorCode = result.safeErrorCode?.take(64)
        )
        events.addLast(event)
        while (events.size > capacity) events.removeFirst()
    }

    @Synchronized
    fun snapshot(): List<Event> = events.toList()

    private fun sha256(value: String): String {
        val bytes = MessageDigest.getInstance("SHA-256").digest(value.toByteArray(Charsets.UTF_8))
        val hex = "0123456789abcdef"
        return buildString(bytes.size * 2) {
            bytes.forEach { byte ->
                val unsigned = byte.toInt() and 0xff
                append(hex[unsigned ushr 4])
                append(hex[unsigned and 0x0f])
            }
        }
    }

    companion object {
        const val DEFAULT_CAPACITY = 128
        const val MAX_CAPACITY = 512
    }
}