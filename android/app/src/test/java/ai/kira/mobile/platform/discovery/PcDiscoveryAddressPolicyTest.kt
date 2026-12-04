package ai.kira.mobile.platform.discovery

import java.net.InetAddress
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class PcDiscoveryAddressPolicyTest {
    @Test
    fun acceptsOnlyWellFormedSha256Fingerprints() {
        assertTrue(PcDiscoveryAddressPolicy.isValidFingerprint("a".repeat(64)))
        assertFalse(PcDiscoveryAddressPolicy.isValidFingerprint("a".repeat(63)))
        assertFalse(PcDiscoveryAddressPolicy.isValidFingerprint("g".repeat(64)))
    }

    @Test
    fun acceptsOnlyPrivateOrLinkLocalAddresses() {
        assertTrue(PcDiscoveryAddressPolicy.isAllowed(InetAddress.getByName("192.168.1.20")))
        assertTrue(PcDiscoveryAddressPolicy.isAllowed(InetAddress.getByName("10.0.0.5")))
        assertTrue(PcDiscoveryAddressPolicy.isAllowed(InetAddress.getByName("169.254.10.2")))
        assertFalse(PcDiscoveryAddressPolicy.isAllowed(InetAddress.getByName("127.0.0.1")))
        assertFalse(PcDiscoveryAddressPolicy.isAllowed(InetAddress.getByName("8.8.8.8")))
        assertFalse(PcDiscoveryAddressPolicy.isAllowed(InetAddress.getByName("0.0.0.0")))
    }
}
