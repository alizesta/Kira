package ai.kira.mobile.application

import java.nio.charset.StandardCharsets
import org.json.JSONArray
import org.json.JSONObject
import org.junit.Assert.assertEquals
import org.junit.Assert.assertThrows
import org.junit.Test

class LocalDataArchiveCodecTest {
    private val archiveId = "123e4567-e89b-12d3-a456-426614174000"

    @Test
    fun roundTripsBoundedConversationAndMemoryPreview() {
        val bytes = LocalDataArchiveCodec.encode(validPayload(), archiveId, 100L)

        val parsed = LocalDataArchiveCodec.parseAndValidate(bytes)

        assertEquals(archiveId, parsed.preview.archiveId)
        assertEquals(1, parsed.preview.conversationCount)
        assertEquals(2, parsed.preview.messageCount)
        assertEquals(1, parsed.preview.longTermMemoryCount)
        assertEquals(bytes.size, parsed.preview.byteCount)
    }

    @Test
    fun rejectsPayloadTamperingEvenWhenJsonRemainsValid() {
        val envelope = JSONObject(
            LocalDataArchiveCodec.encode(validPayload(), archiveId, 100L).toString(StandardCharsets.UTF_8)
        )
        envelope.getJSONObject("payload")
            .getJSONArray("conversations")
            .getJSONObject(0)
            .put("title", "Tampered title")

        assertThrows(IllegalArgumentException::class.java) {
            LocalDataArchiveCodec.parseAndValidate(envelope.toString().toByteArray(StandardCharsets.UTF_8))
        }
    }

    @Test
    fun rejectsUnknownFieldsThatCouldSmuggleCredentialsOrUnsupportedState() {
        val payload = validPayload().put("provider_credentials", JSONArray())
        val bytes = LocalDataArchiveCodec.encode(payload, archiveId, 100L)

        assertThrows(IllegalArgumentException::class.java) {
            LocalDataArchiveCodec.parseAndValidate(bytes)
        }
    }

    @Test
    fun rejectsSystemRoleMessagesFromUntrustedArchives() {
        val payload = validPayload()
        payload.getJSONArray("conversations")
            .getJSONObject(0)
            .getJSONArray("messages")
            .getJSONObject(0)
            .put("role", "system")
        val bytes = LocalDataArchiveCodec.encode(payload, archiveId, 100L)

        assertThrows(IllegalArgumentException::class.java) {
            LocalDataArchiveCodec.parseAndValidate(bytes)
        }
    }

    @Test
    fun rejectsNonIncreasingMessageSequences() {
        val payload = validPayload()
        payload.getJSONArray("conversations")
            .getJSONObject(0)
            .getJSONArray("messages")
            .getJSONObject(1)
            .put("sequence", 1)
        val bytes = LocalDataArchiveCodec.encode(payload, archiveId, 100L)

        assertThrows(IllegalArgumentException::class.java) {
            LocalDataArchiveCodec.parseAndValidate(bytes)
        }
    }

    @Test
    fun rejectsMalformedUtf8RatherThanReplacingInvalidBytes() {
        assertThrows(IllegalArgumentException::class.java) {
            LocalDataArchiveCodec.parseAndValidate(byteArrayOf(0xC3.toByte(), 0x28))
        }
    }

    private fun validPayload(): JSONObject {
        val messages = JSONArray()
            .put(JSONObject()
                .put("turn_id", "turn-1")
                .put("role", "user")
                .put("content", "Hello")
                .put("route", "device:test")
                .put("sequence", 1)
                .put("created_at", 110L))
            .put(JSONObject()
                .put("turn_id", "turn-2")
                .put("role", "assistant")
                .put("content", "Hi")
                .put("route", "device:test")
                .put("sequence", 2)
                .put("created_at", 120L))
        val conversations = JSONArray().put(
            JSONObject()
                .put("source_conversation_id", "source-conversation")
                .put("source_session_id", "source-session")
                .put("character_id", "kira")
                .put("title", "Test conversation")
                .put("created_at", 100L)
                .put("updated_at", 120L)
                .put("messages", messages)
        )
        val memories = JSONArray().put(
            JSONObject()
                .put("character_id", "ren")
                .put("content", "A bounded local memory")
                .put("created_at", 90L)
        )
        return JSONObject()
            .put("conversations", conversations)
            .put("long_term_memories", memories)
    }
}