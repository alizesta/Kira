package ai.kira.mobile.platform.screen

import kotlinx.coroutines.flow.MutableSharedFlow
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.SharedFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asSharedFlow
import kotlinx.coroutines.flow.asStateFlow

/** Ephemeral screen context; frames are never persisted and have no replay buffer. */
data class ScreenContextFrame(
    val jpegBytes: ByteArray,
    val width: Int,
    val height: Int,
    val capturedAtMillis: Long
)

object ScreenContextFrameBus {
    private val mutableActive = MutableStateFlow(false)
    private val mutableFrames = MutableSharedFlow<ScreenContextFrame>(
        replay = 0,
        extraBufferCapacity = 1
    )

    val active: StateFlow<Boolean> = mutableActive.asStateFlow()
    val frames: SharedFlow<ScreenContextFrame> = mutableFrames.asSharedFlow()
    internal val hasSubscribers: Boolean get() = mutableFrames.subscriptionCount.value > 0

    internal fun setActive(value: Boolean) {
        mutableActive.value = value
    }

    internal fun publish(frame: ScreenContextFrame) {
        mutableFrames.tryEmit(frame)
    }
}
