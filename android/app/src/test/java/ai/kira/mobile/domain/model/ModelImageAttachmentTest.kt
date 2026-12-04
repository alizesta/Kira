package ai.kira.mobile.domain.model

import org.junit.Assert.assertEquals
import org.junit.Assert.assertThrows
import org.junit.Test

class ModelImageAttachmentTest {
    @Test
    fun acceptsOnlyBoundedJpegAttachments() {
        val image = ModelImageAttachment("image/jpeg", byteArrayOf(1, 2, 3))
        assertEquals("image/jpeg", image.mimeType)
        assertThrows(IllegalArgumentException::class.java) {
            ModelImageAttachment("image/png", byteArrayOf(1))
        }
        assertThrows(IllegalArgumentException::class.java) {
            ModelImageAttachment("image/jpeg", byteArrayOf())
        }
        assertThrows(IllegalArgumentException::class.java) {
            ModelImageAttachment("image/jpeg", ByteArray(512 * 1024 + 1))
        }
    }
}
