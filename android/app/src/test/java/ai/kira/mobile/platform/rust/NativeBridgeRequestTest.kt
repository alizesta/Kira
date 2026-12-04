package ai.kira.mobile.platform.rust

import org.json.JSONObject
import org.junit.Assert.assertEquals
import org.junit.Assert.assertThrows
import org.junit.Test

class NativeBridgeRequestTest {
    @Test
    fun serializesVersionedTypedOperationEnvelope() {
        val json = JSONObject(
            NativeBridgeRequest(
                requestId = "request-123",
                operation = NativeBridgeRequest.Operation.HEALTH_CHECK
            ).toJson()
        )
        assertEquals(1, json.getInt("contract_version"))
        assertEquals("request-123", json.getString("request_id"))
        assertEquals("health_check", json.getString("operation"))
    }

    @Test
    fun rejectsNonAsciiOrOversizedRequestIdentifiers() {
        assertThrows(IllegalArgumentException::class.java) {
            NativeBridgeRequest(requestId = "درخواست").toJson()
        }
        assertThrows(IllegalArgumentException::class.java) {
            NativeBridgeRequest(requestId = "x".repeat(81)).toJson()
        }
    }
}
