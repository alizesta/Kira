package ai.kira.mobile.platform.notifications

import android.content.ComponentName
import android.content.Context
import android.provider.Settings

/** Device-local, default-off consent for ephemeral notification metadata access. */
object NotificationCapabilityPreferences {
    private const val PREFERENCES = "kira_notification_capability"
    private const val ENABLED = "enabled"

    fun isEnabled(context: Context): Boolean =
        context.applicationContext.getSharedPreferences(PREFERENCES, Context.MODE_PRIVATE)
            .getBoolean(ENABLED, false)

    fun clear(context: Context) {
        val cleared = context.applicationContext.getSharedPreferences(PREFERENCES, Context.MODE_PRIVATE)
            .edit().clear().commit()
        check(cleared) { "Notification preferences could not be cleared." }
    }

    fun setEnabled(context: Context, enabled: Boolean) {
        val saved = context.applicationContext.getSharedPreferences(PREFERENCES, Context.MODE_PRIVATE)
            .edit()
            .putBoolean(ENABLED, enabled)
            .commit()
        check(saved) { "Notification consent could not be persisted." }
    }

    fun hasListenerAccess(context: Context): Boolean {
        val component = ComponentName(context, KiraNotificationListenerService::class.java)
            .flattenToString()
        val configured = Settings.Secure.getString(
            context.contentResolver,
            "enabled_notification_listeners"
        ).orEmpty()
        return configured.split(':').any { it.equals(component, ignoreCase = true) }
    }
}
