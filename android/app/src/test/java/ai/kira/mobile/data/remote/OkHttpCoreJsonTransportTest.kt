package ai.kira.mobile.data.remote

import okhttp3.Interceptor
import okhttp3.MediaType.Companion.toMediaType
import okhttp3.OkHttpClient
import okhttp3.Protocol
import okhttp3.Response
import okhttp3.ResponseBody.Companion.toResponseBody
import org.json.JSONObject
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertThrows
import org.junit.Assert.assertTrue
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
    fun sendsVersionedAuthenticatedRequestAndMapsConflictWithoutLeakingBody() {
        var captured: okhttp3.Request? = null
        val client = OkHttpClient.Builder().addInterceptor(Interceptor { chain ->
            captured = chain.request()
            Response.Builder()
                .request(chain.request())
                .protocol(Protocol.HTTP_1_1)
                .code(409)
                .message("Conflict")
                .body("""{"current_revision":9,"detail":"private server detail"}"""
                    .toResponseBody("application/json".toMediaType()))
                .build()
        }).build()
        val transport = OkHttpCoreJsonTransport(
            baseUrl = "https://core.example.com/",
            accessToken = { "session-token" },
            client = client
        )
        val error = assertThrows(CoreTransportException::class.java) {
            transport.request("GET", "/v1/characters")
        }
        assertEquals(CoreFailureKind.CONFLICT, error.kind)
        assertEquals(409, error.statusCode)
        assertEquals(9L, error.currentRevision)
        assertFalse(error.message.orEmpty().contains("private server detail"))
        assertEquals("Bearer session-token", captured?.header("Authorization"))
        assertEquals("1", captured?.header("X-Kira-API-Version"))
    }

    @Test
    fun sendsOnlyValidatedHistoryQueryParameters() {
        var captured: okhttp3.Request? = null
        val client = OkHttpClient.Builder().addInterceptor(Interceptor { chain ->
            captured = chain.request()
            Response.Builder()
                .request(chain.request())
                .protocol(Protocol.HTTP_1_1)
                .code(200)
                .message("OK")
                .body("""{"items":[],"has_more":false,"next_cursor":null,"pagination_version":"keyset-v1"}"""
                    .toResponseBody("application/json".toMediaType()))
                .build()
        }).build()
        val transport = OkHttpCoreJsonTransport("https://core.example.com/", { "token" }, client)

        transport.requestWithQuery(
            "GET", "/v1/conversations",
            mapOf("character_id" to "kira", "cursor" to "opaque.cursor", "limit" to "200")
        )

        assertEquals("kira", captured?.url?.queryParameter("character_id"))
        assertEquals("opaque.cursor", captured?.url?.queryParameter("cursor"))
        assertEquals("200", captured?.url?.queryParameter("limit"))
    }

    @Test
    fun rejectsUnknownOrInvalidHistoryQueryParametersBeforeNetworkAccess() {
        val transport = OkHttpCoreJsonTransport("https://core.example.com/") { "token" }
        assertThrows(IllegalArgumentException::class.java) {
            transport.requestWithQuery("GET", "/v1/conversations", mapOf("include_secrets" to "true"))
        }
        assertThrows(IllegalArgumentException::class.java) {
            transport.requestWithQuery("GET", "/v1/conversations", mapOf("limit" to "0"))
        }
    }

    @Test
    fun rejectsOversizedRequestBody() {
        val transport = OkHttpCoreJsonTransport("https://core.example.com/") { "token" }
        val error = assertThrows(CoreTransportException::class.java) {
            transport.request("POST", "/v1/test", JSONObject().put("data", "x".repeat(1_100_000)))
        }
        assertEquals(CoreFailureKind.REQUEST_REJECTED, error.kind)
    }

}
