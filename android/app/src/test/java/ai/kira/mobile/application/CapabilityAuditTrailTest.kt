package ai.kira.mobile.application

import ai.kira.mobile.domain.model.AccountId
import ai.kira.mobile.domain.model.CapabilityExecutionResult
import ai.kira.mobile.domain.model.CapabilityInvocation
import ai.kira.mobile.domain.model.CapabilityOrigin
import ai.kira.mobile.domain.model.CharacterId
import ai.kira.mobile.domain.model.DeviceId
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class CapabilityAuditTrailTest {
    @Test
    fun auditIsBoundedAndNeverStoresInputOutputOrTokens() {
        var now = 100L
        val trail = CapabilityAuditTrail(nowMillis = { now }, capacity = 2)
        repeat(3) { index ->
            val invocation = CapabilityInvocation(
                "kira.android.voice.speak",
                AccountId("local:device"),
                DeviceId("device"),
                CharacterId.KIRA,
                CapabilityOrigin.USER_INTERFACE,
                """{"text":"private text $index"}""",
                "private-confirmation-token"
            )
            trail.record(
                invocation,
                CapabilityExecutionResult("kira.android.voice.speak", true, """{"spoken":"private text"}""")
            )
            now += 1L
        }

        val events = trail.snapshot()
        assertEquals(2, events.size)
        assertEquals(102L, events.last().timestampMillis)
        assertEquals("USER_INTERFACE", events.last().origin)
        assertEquals(16, events.last().scopeFingerprint.length)
        assertFalse(events.any { it.scopeFingerprint.contains("local:device") })
        assertNull(events.last().safeErrorCode)
        assertTrue(events.all { it.capabilityId == "kira.android.voice.speak" })
    }
}