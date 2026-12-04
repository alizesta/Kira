package ai.kira.mobile.platform.screen

import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow

/** Ephemeral screen context; at most one bounded frame is retained in process memory. */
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

    val active: StateFlow<Boolean> = mutableActive.asStateFlow()
    val status: StateFlow<String?> = mutableStatus.asStateFlow()
    val latestFrame: StateFlow<ScreenContextFrame?> = mutableLatestFrame.asStateFlow()

    internal fun setActive(value: Boolean) {
        mutableActive.value = value
    }

    internal fun setStatus(value: String?) {
        mutableStatus.value = value
    }

    internal fun publish(frame: ScreenContextFrame) {
        mutableLatestFrame.value = frame
    }

    internal fun clear() {
        mutableLatestFrame.value = null
    }
}
