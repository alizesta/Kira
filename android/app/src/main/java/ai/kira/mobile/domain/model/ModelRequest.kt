package ai.kira.mobile.domain.model

data class ModelMessage(val role: ModelMessageRole, val content: String)
enum class ModelMessageRole { USER, ASSISTANT }

data class ModelRequest(
    val requestId: String,
    val accountId: AccountId,
    val deviceId: DeviceId,
    val characterId: CharacterId,
    val conversationId: ConversationId,
    val sessionId: SessionId,
    val systemInstruction: String,
    val history: List<ModelMessage>,
    val temperature: Double = 0.7,
    val maxOutputTokens: Int = 2048
) {
    init {
        require(requestId.isNotBlank() && requestId.length <= 128)
        require(systemInstruction.isNotBlank() && systemInstruction.length <= 32_000)
        require(history.size <= 100)
        require(history.all { it.content.isNotBlank() && it.content.length <= 100_000 })
        require(history.sumOf { it.content.length.toLong() } <= MAX_HISTORY_CHARS)
        require(temperature in 0.0..2.0)
        require(maxOutputTokens in 1..8192)
    }

    private companion object { const val MAX_HISTORY_CHARS = 500_000 }
}

sealed interface ModelEvent {
    data class TextDelta(val text: String) : ModelEvent
    data class Completed(val providerId: String, val modelId: String) : ModelEvent
}

enum class ModelFailureKind {
    NO_ELIGIBLE_ROUTE, UNAUTHORIZED, RATE_LIMITED, REQUEST_REJECTED,
    PROVIDER_UNAVAILABLE, NETWORK_UNCERTAIN, INVALID_RESPONSE
}

class ModelGatewayException(
    val kind: ModelFailureKind,
    val safeToFailover: Boolean,
    message: String,
    cause: Throwable? = null
) : Exception(message, cause)
