package ai.kira.mobile.platform.notifications

import kotlinx.coroutines.flow.MutableSharedFlow
import kotlinx.coroutines.flow.SharedFlow
import kotlinx.coroutines.flow.asSharedFlow

/** Ephemeral, already-filtered notification text. Never persisted or connected to action dispatch. */
data class SafeNotificationDigest(
    val title: String,
    val body: String,
    val receivedAtMillis: Long
)

object NotificationDigestBus {
    private val mutableEvents = MutableSharedFlow<SafeNotificationDigest>(
        replay = 0,
        extraBufferCapacity = 8
    )
    val events: SharedFlow<SafeNotificationDigest> = mutableEvents.asSharedFlow()

    internal fun publish(digest: SafeNotificationDigest) {
        mutableEvents.tryEmit(digest)
    }
}
