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
    fun serializesMemoryAndEmotionPayloadsWithoutChangingTheAbiEnvelope() {
        val memory = JSONObject(
            NativeBridgeRequest(
                requestId = "memory-request-1",
                operation = NativeBridgeRequest.Operation.MEMORY_RETRIEVE,
                payload = JSONObject().put("query", "زبان فارسی").put("limit", 6)
            ).toJson()
        )
        assertEquals(1, memory.getInt("contract_version"))
        assertEquals("memory_retrieve", memory.getString("operation"))
        assertEquals("زبان فارسی", memory.getJSONObject("payload").getString("query"))
        assertEquals(6, memory.getJSONObject("payload").getInt("limit"))

        val emotion = JSONObject(
            NativeBridgeRequest(
                requestId = "emotion-request-1",
                operation = NativeBridgeRequest.Operation.EMOTION_APPLY_EVENT,
                payload = JSONObject().put(
                    "event",
                    JSONObject().put("character_id", "kira")
                )
            ).toJson()
        )
        assertEquals("emotion_apply_event", emotion.getString("operation"))
        assertEquals("kira", emotion.getJSONObject("payload").getJSONObject("event").getString("character_id"))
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
