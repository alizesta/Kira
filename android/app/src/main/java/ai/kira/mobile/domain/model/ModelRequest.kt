package ai.kira.mobile.domain.model

data class ModelMessage(val role: ModelMessageRole, val content: String)
enum class ModelMessageRole { USER, ASSISTANT }

class ModelImageAttachment(
    val mimeType: String,
    bytes: ByteArray
) {
    val bytes: ByteArray = bytes.copyOf()

    init {
        require(mimeType == "image/jpeg") { "Only JPEG screen context attachments are supported." }
        require(this.bytes.size in 4..MAX_IMAGE_ATTACHMENT_BYTES) {
            "Screen context attachment is empty or exceeds the configured byte limit."
        }
        require(
            this.bytes[0] == 0xff.toByte() &&
                this.bytes[1] == 0xd8.toByte() &&
                this.bytes[this.bytes.lastIndex - 1] == 0xff.toByte() &&
                this.bytes[this.bytes.lastIndex] == 0xd9.toByte()
        ) { "Screen context attachment does not have a JPEG envelope." }
    }

    private companion object { const val MAX_IMAGE_ATTACHMENT_BYTES = 512 * 1024 }
}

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
    val maxOutputTokens: Int = 2048,
    val imageAttachments: List<ModelImageAttachment> = emptyList()
) {
    init {
        require(requestId.isNotBlank() && requestId.length <= 128)
        require(systemInstruction.isNotBlank() && systemInstruction.length <= 32_000)
        require(history.size <= 100)
        require(history.all { it.content.isNotBlank() && it.content.length <= 100_000 })
        require(history.sumOf { it.content.length.toLong() } <= MAX_HISTORY_CHARS)
        require(imageAttachments.size <= 1)
        require(imageAttachments.isEmpty() || history.lastOrNull()?.role == ModelMessageRole.USER) {
            "Image context must be attached to the current user turn."
        }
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
