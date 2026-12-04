package ai.kira.mobile.domain.policy

import ai.kira.mobile.domain.model.AccountId
import ai.kira.mobile.domain.model.DeviceId
import ai.kira.mobile.domain.model.ProviderCatalog
import ai.kira.mobile.domain.model.ProviderRoute
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Assert.assertThrows
import org.junit.Test

class DeviceModeCapabilityBoundaryTest {
    @Test
    fun acceptsOnlyIdentityDerivedFromTheCurrentInstallation() {
        val device = DeviceId("550e8400-e29b-41d4-a716-446655440000")
        DeviceModeCapabilityBoundary.requireLocalScope(AccountId("local:${device.value}"), device)
    }

    @Test
    fun rejectsSharedCoreAccountScopeFromLocalDataPlane() {
        val device = DeviceId("550e8400-e29b-41d4-a716-446655440000")
        assertThrows(SecurityException::class.java) {
            DeviceModeCapabilityBoundary.requireLocalScope(
                AccountId("550e8400-e29b-41d4-a716-446655440001"), device
            )
        }
    }

    @Test
    fun acceptsOnlyProviderRoutesBoundToSameInstallAndCatalogEndpoint() {
        val device = DeviceId("550e8400-e29b-41d4-a716-446655440000")
        val account = AccountId("local:${device.value}")
        val provider = ProviderCatalog.get("gemini")
        val route = ProviderRoute(
            account, device, provider.id, "gemini-2.5-flash", provider.baseUrl,
            enabled = true, priority = 0, hasKey = true, supportsChat = true, verifiedFree = true
        )
        DeviceModeCapabilityBoundary.requireLocalRoute(route, account, device)
    }

    @Test
    fun rejectsRouteFromAnotherAccountOrDevice() {
        val device = DeviceId("550e8400-e29b-41d4-a716-446655440000")
        val otherDevice = DeviceId("550e8400-e29b-41d4-a716-446655440001")
        val account = AccountId("local:${device.value}")
        val provider = ProviderCatalog.get("gemini")
        val route = ProviderRoute(
            AccountId("local:${otherDevice.value}"), otherDevice, provider.id, "gemini-2.5-flash",
            provider.baseUrl, enabled = true, priority = 0, hasKey = true, supportsChat = true, verifiedFree = true
        )
        assertThrows(SecurityException::class.java) {
            DeviceModeCapabilityBoundary.requireLocalRoute(route, account, device)
        }
    }

    @Test
    fun rejectsRouteWithEndpointOutsideTrustedCatalog() {
        val device = DeviceId("550e8400-e29b-41d4-a716-446655440000")
        val account = AccountId("local:${device.value}")
        val provider = ProviderCatalog.get("gemini")
        val route = ProviderRoute(
            account, device, provider.id, "gemini-2.5-flash", "https://attacker.example/api",
            enabled = true, priority = 0, hasKey = true, supportsChat = true, verifiedFree = true
        )
        assertThrows(SecurityException::class.java) {
            DeviceModeCapabilityBoundary.requireLocalRoute(route, account, device)
        }
    }

    @Test
    fun exposesImplementedAndUnavailableCapabilitiesExplicitly() {
        assertTrue(DeviceModeCapabilityBoundary.isAvailable("text_chat"))
        assertTrue(DeviceModeCapabilityBoundary.isAvailable("bounded_local_memory"))
        assertFalse(DeviceModeCapabilityBoundary.isAvailable("core_account_and_shared_sync"))
        assertFalse(DeviceModeCapabilityBoundary.isAvailable("skills_execution"))
        assertThrows(UnsupportedOperationException::class.java) {
            DeviceModeCapabilityBoundary.requireAvailable("skills_execution")
        }
        assertFalse(DeviceModeCapabilityBoundary.isAvailable("unknown_future_capability"))
    }
}
