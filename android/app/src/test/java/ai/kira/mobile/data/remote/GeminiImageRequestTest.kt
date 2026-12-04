package ai.kira.mobile.data.remote

import java.util.Base64
import ai.kira.mobile.domain.model.AccountId
import ai.kira.mobile.domain.model.CharacterId
import ai.kira.mobile.domain.model.ConversationId
import ai.kira.mobile.domain.model.DeviceId
import ai.kira.mobile.domain.model.ModelImageAttachment
import ai.kira.mobile.domain.model.ModelMessage
import ai.kira.mobile.domain.model.ModelMessageRole
import ai.kira.mobile.domain.model.ModelRequest
import ai.kira.mobile.domain.model.SessionId
import org.junit.Assert.assertEquals
import org.junit.Test

class GeminiImageRequestTest {
    @Test
    fun attachesJpegOnlyToCurrentUserTurnAsInlineData() {
        val bytes = byteArrayOf(0xff.toByte(), 0xd8.toByte(), 1, 2, 0xff.toByte(), 0xd9.toByte())
        val request = ModelRequest(
            requestId = "00000000-0000-0000-0000-000000000000",
            accountId = AccountId("acct"),
            deviceId = DeviceId("device"),
            characterId = CharacterId.KIRA,
            conversationId = ConversationId("conversation"),
            sessionId = SessionId("session"),
            systemInstruction = "You are Kira.",
            history = listOf(ModelMessage(ModelMessageRole.USER, "What is on my screen?")),
            imageAttachments = listOf(ModelImageAttachment("image/jpeg", bytes))
        )

        val body = OkHttpProviderTransport().geminiBody(request)
        val parts = body.getJSONArray("contents").getJSONObject(0).getJSONArray("parts")
        assertEquals("What is on my screen?", parts.getJSONObject(0).getString("text"))
        val inlineData = parts.getJSONObject(1).getJSONObject("inline_data")
        assertEquals("image/jpeg", inlineData.getString("mime_type"))
        assertEquals(Base64.getEncoder().encodeToString(bytes), inlineData.getString("data"))
    }
}
