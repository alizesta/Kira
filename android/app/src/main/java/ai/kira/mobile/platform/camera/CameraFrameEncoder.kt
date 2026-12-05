package ai.kira.mobile.platform.camera

import android.graphics.Bitmap
import ai.kira.mobile.platform.screen.ScreenContextFrame
import ai.kira.mobile.platform.screen.ScreenFramePolicy
import java.io.ByteArrayOutputStream

/** Converts the system camera's preview thumbnail into the same bounded in-memory image contract as screen context. */
internal object CameraFrameEncoder {
    private const val MAX_SOURCE_PIXELS = 4_000_000L

    fun encode(source: Bitmap): ScreenContextFrame? {
        if (source.isRecycled || source.width <= 0 || source.height <= 0) return null
        if (source.width.toLong() * source.height > MAX_SOURCE_PIXELS) return null
        val size = ScreenFramePolicy.captureSize(source.width, source.height) ?: return null
        val working = if (size.first == source.width && size.second == source.height) {
            source
        } else {
            Bitmap.createScaledBitmap(source, size.first, size.second, true)
        }
        try {
            for (quality in JPEG_QUALITIES) {
                val output = BoundedFrameOutputStream(ScreenFramePolicy.MAX_FRAME_BYTES)
                val compressed = runCatching {
                    working.compress(Bitmap.CompressFormat.JPEG, quality, output)
                }.getOrDefault(false)
                if (!compressed || !ScreenFramePolicy.acceptsEncodedFrame(output.size())) continue
                return ScreenContextFrame(
                    jpegBytes = output.toByteArray(),
                    width = working.width,
                    height = working.height,
                    capturedAtMillis = System.currentTimeMillis()
                )
            }
            return null
        } finally {
            if (working !== source && !working.isRecycled) working.recycle()
        }
    }

    private class BoundedFrameOutputStream(private val maximumBytes: Int) : ByteArrayOutputStream(16 * 1024) {
        override fun write(value: Int) {
            if (count >= maximumBytes) throw FrameSizeLimitExceeded()
            super.write(value)
        }

        override fun write(buffer: ByteArray, offset: Int, length: Int) {
            if (length < 0 || offset < 0 || offset > buffer.size - length) {
                throw IndexOutOfBoundsException()
            }
            if (count.toLong() + length > maximumBytes) throw FrameSizeLimitExceeded()
            super.write(buffer, offset, length)
        }
    }

    private class FrameSizeLimitExceeded : RuntimeException()

    private val JPEG_QUALITIES = intArrayOf(82, 72, 62, 52, 42)
}
