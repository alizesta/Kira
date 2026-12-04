package ai.kira.mobile.domain.model

import org.junit.Assert.assertEquals
import org.junit.Assert.assertThrows
import org.junit.Test

class ModelImageAttachmentTest {
    @Test
    fun modelRequestRequiresImageOnCurrentUserTurn() {
        val image = ModelImageAttachment(
            "image/jpeg",
            byteArrayOf(0xff.toByte(), 0xd8.toByte(), 1, 2, 0xff.toByte(), 0xd9.toByte())
        )
        assertThrows(IllegalArgumentException::class.java) {
            ModelRequest(
                requestId = "00000000-0000-0000-0000-000000000000",
                accountId = AccountId("acct"),
                deviceId = DeviceId("device"),
                characterId = CharacterId.KIRA,
                conversationId = ConversationId("conversation"),
                sessionId = SessionId("session"),
                systemInstruction = "You are Kira.",
                history = listOf(ModelMessage(ModelMessageRole.ASSISTANT, "previous response")),
                imageAttachments = listOf(image)
            )
        }
    }

    @Test
    fun acceptsOnlyBoundedJpegAttachments() {
        val image = ModelImageAttachment("image/jpeg", byteArrayOf(0xff.toByte(), 0xd8.toByte(), 1, 2, 0xff.toByte(), 0xd9.toByte()))
        assertEquals("image/jpeg", image.mimeType)
        assertThrows(IllegalArgumentException::class.java) {
            ModelImageAttachment("image/png", byteArrayOf(1))
        }
        assertThrows(IllegalArgumentException::class.java) {
            ModelImageAttachment("image/jpeg", byteArrayOf())
        }
        assertThrows(IllegalArgumentException::class.java) {
            val oversized = ByteArray(512 * 1024 + 1)
            oversized[0] = 0xff.toByte()
            oversized[1] = 0xd8.toByte()
            oversized[oversized.lastIndex - 1] = 0xff.toByte()
            oversized[oversized.lastIndex] = 0xd9.toByte()
            ModelImageAttachment("image/jpeg", oversized)
        }
    }
}
