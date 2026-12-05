package ai.kira.mobile.platform.rust

import org.json.JSONArray
import org.json.JSONObject
import org.junit.Assert.assertEquals
import org.junit.Test

class NativeVoiceRequestTest {
    @Test
    fun serializesVersionedVoiceProsodyOperation() {
        val request = NativeBridgeRequest(
            requestId = "voice-request-1",
            operation = NativeBridgeRequest.Operation.VOICE_PROSODY,
            payload = JSONObject()
                .put("emotions", JSONArray(listOf("happy", "calm")))
                .put("intensity", 75.0)
        )
        val json = JSONObject(request.toJson())
        assertEquals(1, json.getInt("contract_version"))
        assertEquals("voice_resolve_prosody", json.getString("operation"))
        assertEquals("voice-request-1", json.getString("request_id"))
        assertEquals(2, json.getJSONObject("payload").getJSONArray("emotions").length())
        assertEquals(75.0, json.getJSONObject("payload").getDouble("intensity"), 0.001)
    }
}
