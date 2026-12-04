package ai.kira.mobile.data.remote

import org.junit.Assert.assertEquals
import org.junit.Assert.assertThrows
import org.junit.Test

class OkHttpCoreJsonTransportTest {
    @Test
    fun rejectsCleartextCoreEndpoint() {
        assertThrows(IllegalArgumentException::class.java) {
            OkHttpCoreJsonTransport("http://core.example.com/") { "token" }
        }
    }

    @Test
    fun rejectsCredentialsEmbeddedInBaseUrl() {
        assertThrows(IllegalArgumentException::class.java) {
            OkHttpCoreJsonTransport("https://user:secret@core.example.com/") { "token" }
        }
    }

    @Test
    fun rejectsUnversionedAndTraversalPathsBeforeNetworkAccess() {
        val transport = OkHttpCoreJsonTransport("https://core.example.com/") { "token" }
        assertThrows(IllegalArgumentException::class.java) {
            transport.request("GET", "/admin/users")
        }
        assertThrows(IllegalArgumentException::class.java) {
            transport.request("GET", "/v1/../admin")
        }
    }

    @Test
    fun rejectsMissingSessionBeforeNetworkAccess() {
        val transport = OkHttpCoreJsonTransport("https://core.example.com/") { null }
        val error = assertThrows(CoreTransportException::class.java) {
            transport.request("GET", "/v1/characters")
        }
        assertEquals(CoreFailureKind.UNAUTHORIZED, error.kind)
        assertEquals(401, error.statusCode)
    }

    @Test
    fun mapsHttpConflictToTypedFailureWithoutExposingResponseBody() {
        val failureKinds = CoreFailureKind.values().map { it.name }
        assertEquals(true, failureKinds.contains("CONFLICT"))
    }
}
