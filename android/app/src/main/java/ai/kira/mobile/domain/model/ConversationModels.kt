package ai.kira.mobile.domain.model

data class ConversationSummary(
    val accountId: AccountId,
    val deviceId: DeviceId,
    val characterId: CharacterId,
    val conversationId: ConversationId,
    val sessionId: SessionId,
    val title: String,
    val createdAtMillis: Long,
    val updatedAtMillis: Long
)

data class NewChatMessage(
    val accountId: AccountId,
    val deviceId: DeviceId,
    val characterId: CharacterId,
    val conversationId: ConversationId,
    val sessionId: SessionId,
    val role: MessageRole,
    val content: String,
    val route: String = "",
    val createdAtMillis: Long
)

data class ChatMessageRecord(
    val accountId: AccountId,
    val deviceId: DeviceId,
    val characterId: CharacterId,
    val conversationId: ConversationId,
    val sessionId: SessionId,
    val messageId: MessageId,
    val role: MessageRole,
    val content: String,
    val route: String,
    val sequence: Long,
    val createdAtMillis: Long
)
