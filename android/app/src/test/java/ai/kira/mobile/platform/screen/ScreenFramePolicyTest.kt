package ai.kira.mobile.platform.screen

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class ScreenFramePolicyTest {
    @Test
    fun scalesLargeFramesWithoutChangingAspectRatioMaterially() {
        val size = ScreenFramePolicy.captureSize(2400, 1080)
        assertNotNull(size)
        assertEquals(1280, size!!.first)
        assertEquals(576, size.second)
    }

    @Test
    fun rejectsInvalidAndExtremeDisplayDimensions() {
        assertNull(ScreenFramePolicy.captureSize(0, 1080))
        assertNull(ScreenFramePolicy.captureSize(1920, -1))
        assertNull(ScreenFramePolicy.captureSize(20_000, 1080))
    }

    @Test
    fun redactsOnlyBoundedSystemChromeInsets() {
        assertEquals(0, ScreenFramePolicy.systemChromeInset(0))
        assertEquals(0, ScreenFramePolicy.systemChromeInset(3))
        val inset = ScreenFramePolicy.systemChromeInset(1080)
        assertTrue(inset in 1..270)
        assertEquals(59, inset)
    }

    @Test
    fun acceptsOnlyNonEmptyFramesWithinMemoryBudget() {
        assertFalse(ScreenFramePolicy.acceptsEncodedFrame(0))
        assertTrue(ScreenFramePolicy.acceptsEncodedFrame(1))
        assertTrue(ScreenFramePolicy.acceptsEncodedFrame(512 * 1024))
        assertFalse(ScreenFramePolicy.acceptsEncodedFrame(512 * 1024 + 1))
    }
}
