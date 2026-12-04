package ai.kira.mobile.platform.screen

import kotlin.math.min

/** Pure resource/redaction policy shared by the projection adapter and its unit tests. */
internal object ScreenFramePolicy {
    const val MAX_CAPTURE_DIMENSION = 1_280
    const val MAX_FRAME_BYTES = 512 * 1024
    private const val SYSTEM_CHROME_REDACTION_FRACTION = 0.055f

    fun captureSize(sourceWidth: Int, sourceHeight: Int): Pair<Int, Int>? {
        if (sourceWidth !in 1..16_384 || sourceHeight !in 1..16_384) return null
        val scale = min(1f, MAX_CAPTURE_DIMENSION.toFloat() / maxOf(sourceWidth, sourceHeight))
        return (sourceWidth * scale).toInt().coerceAtLeast(1) to
            (sourceHeight * scale).toInt().coerceAtLeast(1)
    }

    fun systemChromeInset(frameHeight: Int): Int {
        if (frameHeight <= 0) return 0
        return (frameHeight * SYSTEM_CHROME_REDACTION_FRACTION).toInt().coerceIn(1, frameHeight / 4)
    }

    fun acceptsEncodedFrame(byteCount: Int): Boolean = byteCount in 1..MAX_FRAME_BYTES
}
