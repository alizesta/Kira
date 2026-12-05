package ai.kira.mobile.platform.overlay

import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow

/** Process-local presentation state; the overlay is never restored automatically after process death. */
internal object FloatingAssistantState {
    private val mutableRunning = MutableStateFlow(false)
    private val mutableStatus = MutableStateFlow<String?>(null)

    val running: StateFlow<Boolean> = mutableRunning.asStateFlow()
    val status: StateFlow<String?> = mutableStatus.asStateFlow()

    internal fun setRunning(value: Boolean) {
        mutableRunning.value = value
    }

    internal fun setStatus(value: String?) {
        mutableStatus.value = value
    }
}
