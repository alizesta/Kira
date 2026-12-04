package ai.kira.mobile.domain.model

import org.junit.Assert.assertEquals
import org.junit.Assert.assertThrows
import org.junit.Test

class ModelImageAttachmentTest {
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
