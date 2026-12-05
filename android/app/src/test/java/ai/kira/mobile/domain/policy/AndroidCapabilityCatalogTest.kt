package ai.kira.mobile.domain.policy

import ai.kira.mobile.domain.model.CapabilityAvailability
import ai.kira.mobile.domain.model.CapabilityEffect
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class AndroidCapabilityCatalogTest {
    @Test
    fun capabilityIdsAreStableUniqueAndVersioned() {
        val descriptors = AndroidCapabilityCatalog.all
        assertTrue(descriptors.isNotEmpty())
        assertEquals(descriptors.size, descriptors.map { it.id }.distinct().size)
        descriptors.forEach {
            assertTrue(it.id.startsWith("kira.android."))
            assertEquals(1, it.version)
            assertTrue(it.maxInputBytes in 1..1_048_576)
            assertTrue(it.timeoutMillis in 1..120_000)
            assertTrue(it.concurrencyLimit in 1..16)
        }
    }

    @Test
    fun unimplementedSystemCapabilitiesFailClosed() {
        assertEquals(
            CapabilityAvailability.IMPLEMENTED,
            AndroidCapabilityCatalog.get("kira.android.screen.capture.start")?.availability
        )
        assertEquals(
            CapabilityAvailability.UNSUPPORTED,
            AndroidCapabilityCatalog.get("kira.android.camera.capture")?.availability
        )
        assertFalse(AndroidCapabilityCatalog.all.any {
            it.availability == CapabilityAvailability.IMPLEMENTED &&
                it.effect == CapabilityEffect.SYSTEM_CONFIGURATION
        })
    }

    @Test
    fun everyImplementedCaptureActionHasAnExplicitDispatcherContract() {
        val screenStart = AndroidCapabilityCatalog.get("kira.android.screen.capture.start")!!
        assertEquals(CapabilityAvailability.IMPLEMENTED, screenStart.availability)
        assertEquals("consent_token", screenStart.inputs.single().name)
        assertEquals(36, screenStart.inputs.single().maxLength)

        val screenStop = AndroidCapabilityCatalog.get("kira.android.screen.capture.stop")!!
        assertEquals(CapabilityAvailability.IMPLEMENTED, screenStop.availability)

        val speechStop = AndroidCapabilityCatalog.get("kira.android.voice.speak.stop")!!
        assertEquals(CapabilityAvailability.IMPLEMENTED, speechStop.availability)
    }

    @Test
    fun speechAndDocumentContractsHaveBoundedInputsAndExplicitEffects() {
        val speak = AndroidCapabilityCatalog.get("kira.android.voice.speak")!!
        assertTrue(speak.requiresUserConfirmation)
        assertEquals(20_000, speak.inputs.single().maxLength)

        val document = AndroidCapabilityCatalog.get("kira.android.document.read")!!
        assertEquals(CapabilityEffect.READ_ONLY, document.effect)
        assertEquals(2_048, document.inputs.single().maxLength)
    }
}
