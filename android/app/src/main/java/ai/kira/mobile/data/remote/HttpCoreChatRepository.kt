package ai.kira.mobile.data.remote

import ai.kira.mobile.domain.model.CharacterId
import ai.kira.mobile.domain.model.CoreChatCompletion
import ai.kira.mobile.domain.model.CoreConversationRef
import ai.kira.mobile.domain.model.DeviceId
import ai.kira.mobile.domain.repository.CoreChatRepository
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import org.json.JSONArray
import org.json.JSONObject
import java.util.UUID

/** Calls the current Core chat endpoint as a transitional server-owned chat route. */
internal class HttpCoreChatRepository(
    private val transport: CoreJsonTransport
) : CoreChatRepository {
    override suspend fun createConversation(characterId: CharacterId, title: String): CoreConversationRef =
        io {
            require(title.length <= MAX_TITLE_CHARS)
            val response = transport.request(
                "POST",
                "/v1/conversations",
                JSONObject().put("character_id", characterId.value).put("title", title.trim())
            )
            val conversationId = response.optString("id").takeIf { it.isNotBlank() }
                ?: response.optString("conversation_id").takeIf { it.isNotBlank() }
                ?: invalidResponse("Core did not return a conversation identifier.")
            requireUuid(conversationId, "Core returned an invalid conversation identifier.")
            val returnedCharacter = response.optString("character_id")
            if (returnedCharacter.isNotBlank() && returnedCharacter != characterId.value) {
                throw SecurityException("Core created a conversation for a different character.")
            }
            CoreConversationRef(conversationId, characterId)
        }

    override suspend fun sendMessage(
        conversation: CoreConversationRef,
        deviceId: DeviceId,
        content: String,
        requestId: String
    ): CoreChatCompletion = io {
        requireUuid(conversation.id, "Invalid Core conversation identifier.")
        requireUuid(deviceId.value, "Invalid device identifier.")
        val text = content.trim()
        require(text.isNotEmpty() && text.length <= MAX_MESSAGE_CHARS)
        requireUuid(requestId, "Invalid stable Core request identifier.")
        val response = transport.requestWithIdempotency(
            "POST",
            "/v1/chat/messages",
            JSONObject()
                .put("conversation_id", conversation.id)
                .put("character_id", conversation.characterId.value)
                .put("content", text)
                .put("attachment_ids", JSONArray())
                .put("approved_screen_context", false)
                .put("device_id", deviceId.value)
                .put("client_request_id", requestId),
            requestId
        )
        val responseConversation = requiredString(response, "conversation_id", MAX_ID_CHARS)
        val responseCharacter = requiredString(response, "character_id", MAX_ID_CHARS)
        if (responseConversation != conversation.id || responseCharacter != conversation.characterId.value) {
            throw SecurityException("Core chat response does not match the active conversation and character.")
        }
        val route = response.optJSONObject("route")
            ?: invalidResponse("Core chat response is missing its selected route.")
        CoreChatCompletion(
            conversationId = responseConversation,
            userMessageId = requiredString(response, "user_message_id", MAX_ID_CHARS),
            assistantMessageId = requiredString(response, "assistant_message_id", MAX_ID_CHARS),
            characterId = conversation.characterId,
            content = requiredString(response, "content", MAX_MESSAGE_CHARS),
            providerId = requiredString(route, "provider", MAX_PROVIDER_CHARS),
            modelId = requiredString(route, "model", MAX_MODEL_CHARS),
            createdAt = requiredString(response, "created_at", MAX_TIMESTAMP_CHARS)
        )
    }

    private suspend fun <T> io(block: () -> T): T = withContext(Dispatchers.IO) {
        try {
            block()
        } catch (cancelled: CancellationException) {
            throw cancelled
        }
    }

    private fun requireUuid(value: String, message: String) {
        require(value.length == 36 && runCatching { UUID.fromString(value) }.getOrNull()?.toString() == value.lowercase()) {
            message
        }
    }

    private fun requiredString(json: JSONObject, key: String, maxChars: Int): String {
        val value = json.optString(key).trim()
        if (value.isEmpty() || value.length > maxChars) invalidResponse("Core returned an invalid $key field.")
        return value
    }

    private fun invalidResponse(message: String): Nothing =
        throw CoreTransportException(CoreFailureKind.INVALID_RESPONSE, message = message)

    private companion object {
        const val MAX_TITLE_CHARS = 200
        const val MAX_MESSAGE_CHARS = 100_000
        const val MAX_ID_CHARS = 128
        const val MAX_PROVIDER_CHARS = 64
        const val MAX_MODEL_CHARS = 160
        const val MAX_TIMESTAMP_CHARS = 64
    }
}
