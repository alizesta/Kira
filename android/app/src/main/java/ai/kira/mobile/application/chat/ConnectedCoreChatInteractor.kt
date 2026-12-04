package ai.kira.mobile.application.chat

import ai.kira.mobile.domain.model.CharacterId
import ai.kira.mobile.domain.model.CoreChatCompletion
import ai.kira.mobile.domain.model.CoreConversationRef
import ai.kira.mobile.domain.repository.CoreChatRepository
import ai.kira.mobile.domain.repository.LocalIdentityRepository
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import java.util.UUID

/** Server-owned Connected-mode chat. It deliberately does not append to the device transcript. */
class ConnectedCoreChatInteractor(
    private val chat: CoreChatRepository,
    private val identity: LocalIdentityRepository
) {
    suspend fun send(
        characterId: CharacterId,
        currentConversationId: String?,
        rawText: String,
        requestId: String = UUID.randomUUID().toString(),
        beforeDispatch: suspend () -> Unit = {},
        onConversationResolved: suspend (String) -> Unit = {}
    ): CoreChatTurnResult {
        require(requestId.length == MAX_UUID_CHARS &&
            runCatching { UUID.fromString(requestId).toString() == requestId.lowercase() }.getOrDefault(false)
        ) { "A valid stable chat request ID is required." }
        val text = rawText.trim()
        require(text.isNotEmpty() && text.length <= MAX_MESSAGE_CHARS)
        val local = withContext(Dispatchers.IO) { identity.getOrCreate() }
        beforeDispatch()
        val conversation = if (currentConversationId == null) {
            chat.createConversation(characterId, text.take(MAX_TITLE_CHARS))
        } else {
            require(currentConversationId.length == MAX_UUID_CHARS &&
                runCatching { UUID.fromString(currentConversationId) }.getOrNull()?.toString() == currentConversationId.lowercase()
            ) { "Invalid connected conversation identifier." }
            CoreConversationRef(currentConversationId, characterId)
        }
        onConversationResolved(conversation.id)
        val completion = chat.sendMessage(conversation, local.deviceId, text, requestId)
        return CoreChatTurnResult(conversation.id, completion)
    }

    private companion object {
        const val MAX_MESSAGE_CHARS = 100_000
        const val MAX_TITLE_CHARS = 60
        const val MAX_UUID_CHARS = 36
    }
}

data class CoreChatTurnResult(
    val conversationId: String,
    val completion: CoreChatCompletion
)
