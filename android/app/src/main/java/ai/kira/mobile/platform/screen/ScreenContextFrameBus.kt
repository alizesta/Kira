package ai.kira.mobile.platform.screen

import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow

/** Ephemeral screen context; at most one live and one user-pinned bounded frame are retained in process memory. */
data class ScreenContextFrame(
    val jpegBytes: ByteArray,
    val width: Int,
    val height: Int,
    val capturedAtMillis: Long
)

object ScreenContextFrameBus {
    private val mutableActive = MutableStateFlow(false)
    private val mutableStatus = MutableStateFlow<String?>(null)
    private val mutableLatestFrame = MutableStateFlow<ScreenContextFrame?>(null)
    private val mutableSelectedFrame = MutableStateFlow<ScreenContextFrame?>(null)
    private var frameGeneration = 0L

    val active: StateFlow<Boolean> = mutableActive.asStateFlow()
    val status: StateFlow<String?> = mutableStatus.asStateFlow()
    val latestFrame: StateFlow<ScreenContextFrame?> = mutableLatestFrame.asStateFlow()
    val selectedFrame: StateFlow<ScreenContextFrame?> = mutableSelectedFrame.asStateFlow()

    @Synchronized
    internal fun setActive(value: Boolean) {
        mutableActive.value = value
    }

    internal fun setStatus(value: String?) {
        mutableStatus.value = value
    }

    @Synchronized
    internal fun publish(frame: ScreenContextFrame) {
        if (mutableActive.value) mutableLatestFrame.value = frame
    }

    @Synchronized
    internal fun pinLatestFrame() {
        mutableLatestFrame.value?.let { mutableSelectedFrame.value = it }
    }

    /** Publishes a user-captured still as a manually attachable frame; it is never sent automatically. */
    @Synchronized
    internal fun currentGeneration(): Long = frameGeneration

    @Synchronized
    internal fun publishSelected(frame: ScreenContextFrame, expectedGeneration: Long): Boolean {
        if (expectedGeneration != frameGeneration) return false
        mutableLatestFrame.value = null
        mutableSelectedFrame.value = frame
        return true
    }

    @Synchronized
    internal fun clearForErasure() {
        frameGeneration++
        mutableActive.value = false
        mutableLatestFrame.value = null
        mutableSelectedFrame.value = null
    }

    @Synchronized
    internal fun clearLatestFrame() {
        mutableLatestFrame.value = null
    }

    @Synchronized
    internal fun clearSelectedFrame() {
        mutableSelectedFrame.value = null
    }
}
