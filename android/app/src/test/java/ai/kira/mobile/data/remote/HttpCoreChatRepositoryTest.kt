package ai.kira.mobile.data.remote

import ai.kira.mobile.domain.model.CharacterId
import ai.kira.mobile.domain.model.CoreConversationRef
import ai.kira.mobile.domain.model.DeviceId
import kotlinx.coroutines.runBlocking
import org.json.JSONObject
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertThrows
import org.junit.Test

class HttpCoreChatRepositoryTest {
    @Test
    fun createsConversationAndSendsOnlyUserContentAndScope() = runBlocking {
        val transport = FakeTransport()
        transport.responses["POST:/v1/conversations"] =
            JSONObject().put("id", CONVERSATION_ID).put("character_id", "mika")
        transport.responses["POST:/v1/chat/messages"] = completion()
        val repository = HttpCoreChatRepository(transport)

        val conversation = repository.createConversation(CharacterId.MIKA, "سلام")
        val result = repository.sendMessage(conversation, DeviceId(DEVICE_ID), "متن کاربر", REQUEST_ID)

        assertEquals(CONVERSATION_ID, conversation.id)
        assertEquals("پاسخ", result.content)
        assertEquals("gemini", result.providerId)
        assertEquals(listOf("/v1/conversations", "/v1/chat/messages"), transport.paths)
        val body = transport.bodies.last()!!
        assertEquals("متن کاربر", body.getString("content"))
        assertEquals(CONVERSATION_ID, body.getString("conversation_id"))
        assertEquals("mika", body.getString("character_id"))
        assertFalse(body.has("system_instruction"))
        assertFalse(body.has("history"))
        assertFalse(body.has("api_key"))
        assertEquals(false, body.getBoolean("approved_screen_context"))
        assertEquals(REQUEST_ID, body.getString("client_request_id"))
        assertEquals(listOf(REQUEST_ID), transport.idempotencyKeys)
    }

    @Test
    fun rejectsResponseForDifferentCharacterOrConversation() = runBlocking {
        val transport = FakeTransport()
        transport.responses["POST:/v1/chat/messages"] = completion().put("character_id", "ren")
        val repository = HttpCoreChatRepository(transport)
        assertThrows(SecurityException::class.java) {
            runBlocking {
                repository.sendMessage(CoreConversationRef(CONVERSATION_ID, CharacterId.MIKA), DeviceId(DEVICE_ID), "hello")
            }
        }
    }

    @Test
    fun malformedSuccessfulChatResponseFailsClosed() = runBlocking {
        val transport = FakeTransport()
        transport.responses["POST:/v1/chat/messages"] = JSONObject().put("content", "ok")
        val error = assertThrows(CoreTransportException::class.java) {
            runBlocking {
                HttpCoreChatRepository(transport).sendMessage(
                    CoreConversationRef(CONVERSATION_ID, CharacterId.MIKA), DeviceId(DEVICE_ID), "hello"
                )
            }
        }
        assertEquals(CoreFailureKind.INVALID_RESPONSE, error.kind)
    }

    private fun completion() = JSONObject()
        .put("conversation_id", CONVERSATION_ID)
        .put("character_id", "mika")
        .put("user_message_id", UUID_USER)
        .put("assistant_message_id", UUID_ASSISTANT)
        .put("content", "پاسخ")
        .put("created_at", "2026-12-05T00:00:00Z")
        .put("route", JSONObject().put("provider", "gemini").put("model", "gemini-2.5-flash"))

    private class FakeTransport : CoreJsonTransport {
        val responses = mutableMapOf<String, JSONObject>()
        val paths = mutableListOf<String>()
        val bodies = mutableListOf<JSONObject?>()
        val idempotencyKeys = mutableListOf<String>()
        override fun request(method: String, path: String, body: JSONObject?, authenticated: Boolean): JSONObject {
            paths += path
            bodies += body
            return responses["$method:$path"] ?: JSONObject()
        }
        override fun requestWithIdempotency(
            method: String,
            path: String,
            body: JSONObject?,
            idempotencyKey: String,
            authenticated: Boolean
        ): JSONObject {
            idempotencyKeys += idempotencyKey
            return request(method, path, body, authenticated)
        }
    }

    private companion object {
        const val REQUEST_ID = "550e8400-e29b-41d4-a716-446655440004"
        const val CONVERSATION_ID = "550e8400-e29b-41d4-a716-446655440000"
        const val DEVICE_ID = "550e8400-e29b-41d4-a716-446655440001"
        const val UUID_USER = "550e8400-e29b-41d4-a716-446655440002"
        const val UUID_ASSISTANT = "550e8400-e29b-41d4-a716-446655440003"
    }
}
