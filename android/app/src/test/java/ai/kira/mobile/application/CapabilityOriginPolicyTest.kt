package ai.kira.mobile.application

import ai.kira.mobile.domain.model.CapabilityOrigin
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class CapabilityOriginPolicyTest {
    @Test
    fun credentialMutationsAndCameraLaunchAreUiOnly() {
        listOf(
            "kira.android.provider.discover.setup",
            "kira.android.provider.connect",
            "kira.android.camera.capture"
        ).forEach { capabilityId ->
            assertTrue(CapabilityOriginPolicy.allows(capabilityId, CapabilityOrigin.USER_INTERFACE))
            assertFalse(CapabilityOriginPolicy.allows(capabilityId, CapabilityOrigin.MODEL))
            assertFalse(CapabilityOriginPolicy.allows(capabilityId, CapabilityOrigin.SKILL))
        }
    }

    @Test
    fun approvedNonCredentialCapabilitiesKeepTheirDeclaredOrigins() {
        assertTrue(CapabilityOriginPolicy.allows("kira.android.memory.write", CapabilityOrigin.MODEL))
        assertTrue(CapabilityOriginPolicy.allows("kira.android.voice.speak", CapabilityOrigin.SKILL))
        assertTrue(CapabilityOriginPolicy.allows("kira.android.provider.route.enabled", CapabilityOrigin.MODEL))
    }
}