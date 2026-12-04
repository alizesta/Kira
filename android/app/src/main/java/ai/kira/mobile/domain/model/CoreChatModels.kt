package ai.kira.mobile.domain.model

data class CoreConversationRef(
    val id: String,
    val characterId: CharacterId
)

data class CoreChatCompletion(
    val conversationId: String,
    val userMessageId: String,
    val assistantMessageId: String,
    val characterId: CharacterId,
    val content: String,
    val providerId: String,
    val modelId: String,
    val createdAt: String
) {
    val isTransitionalCoreRoute: Boolean get() = true
    val routeLabel: String get() = "Kira Core chat (transitional; not canonical Harness)"
}
