package ai.kira.mobile.platform.notifications

import android.app.Notification
import android.service.notification.NotificationListenerService
import android.service.notification.StatusBarNotification
import ai.kira.mobile.BuildConfig

/**
 * Optional read-only notification adapter.
 *
 * It never invokes Notification.Action, PendingIntent, RemoteInput or content-intent APIs.
 * Content is filtered and emitted in memory only; no notification text is logged or persisted.
 */
class KiraNotificationListenerService : NotificationListenerService() {
    override fun onNotificationPosted(sbn: StatusBarNotification?) {
        if (!BuildConfig.KIRA_ENABLE_NOTIFICATION_BRIDGE ||
            sbn == null || !NotificationCapabilityPreferences.isEnabled(this)
        ) return
        if (sbn.isOngoing || sbn.notification.flags and Notification.FLAG_GROUP_SUMMARY != 0) return
        if (sbn.packageName in BLOCKED_PACKAGES) return

        val extras = sbn.notification.extras ?: return
        val title = extras.getCharSequence(Notification.EXTRA_TITLE)?.toString().orEmpty()
        val body = (
            extras.getCharSequence(Notification.EXTRA_BIG_TEXT)?.toString()
                ?: extras.getCharSequence(Notification.EXTRA_TEXT)?.toString()
            ).orEmpty()
        if (title.isBlank() && body.isBlank()) return

        val safeTitle = title.trim().take(MAX_FIELD_CHARS)
        val safeBody = body.trim().take(MAX_FIELD_CHARS)
        if (!NotificationPrivacyFilter.isSafe(safeTitle, safeBody)) return

        NotificationDigestBus.publish(
            SafeNotificationDigest(
                title = safeTitle,
                body = safeBody,
                receivedAtMillis = sbn.postTime
            )
        )
    }

    override fun onNotificationRemoved(sbn: StatusBarNotification?) = Unit

    private companion object {
        const val MAX_FIELD_CHARS = 240
        val BLOCKED_PACKAGES = setOf(
            "android",
            "com.android.systemui",
            "com.google.android.gms",
            "com.google.android.apps.authenticator2",
            "com.google.android.apps.walletnfcrel"
        )
    }
}

internal object NotificationPrivacyFilter {
    private val sensitiveContent = Regex(
        """(?i)\b(otp|one[- ]time|verification|verify|password|passcode|security code|auth(?:entication)? code|sign[- ]in request|login attempt|new login|approve sign[- ]in|authentication request|bank|credit card|debit card|balance|transaction|payment|money transfer|wire transfer|deposit|withdrawal|purchase|refund|cashback|statement|medical|prescription|diagnosis|recovery code|social security)\b"""
    )
    private val sensitivePersianContent = Regex(
        """(رمز(?: عبور| یکبار مصرف)?|کد(?: تایید| تأیید| امنیتی| ورود| یکبار مصرف)?|احراز هویت|درخواست ورود|ورود جدید|تأیید ورود|بانک|بانکی|کارت(?: بانکی| اعتباری)?|موجودی|تراکنش|پرداخت|واریز|برداشت|انتقال وجه|خرید|بازپرداخت|مبلغ|پزشکی|نسخه|تشخیص|بازیابی حساب|شماره ملی)"""
    )
    private val currencyAmount = Regex(
        """(?i)(?:[$€£¥₹]\\s*[0-9]+(?:[.,][0-9]{1,2})?|\\b[0-9]+(?:[.,][0-9]{1,2})?\\s*(?:USD|EUR|GBP|CAD|AUD|JPY|INR|dollars?|euros?|pounds?|bucks)\\b|[0-9]+(?:[.,][0-9]+)?\\s*(?:تومان|ریال|دلار|یورو|درهم))"""
    )
    private val emailAddress = Regex("""[A-Z0-9._%+-]+@[A-Z0-9.-]+\.[A-Z]{2,}""", RegexOption.IGNORE_CASE)
    private val phoneNumber = Regex("""(?<![\p{L}\p{N}])(?:\+?[0-9۰-۹٠-٩][0-9۰-۹٠-٩ .()\-]{7,}[0-9۰-۹٠-٩])(?![\p{L}\p{N}])""")
    private val longNumericToken = Regex("""(?<![0-9۰-۹٠-٩])[0-9۰-۹٠-٩]{4,}(?![0-9۰-۹٠-٩])""")

    fun isSafe(title: String, body: String): Boolean {
        val content = "$title\n$body"
        if (content.length > 2 * 240) return false
        val normalized = content.map { character ->
            when (character) {
                in '۰'..'۹' -> ('0'.code + (character.code - '۰'.code)).toChar()
                in '٠'..'٩' -> ('0'.code + (character.code - '٠'.code)).toChar()
                else -> character
            }
        }.joinToString("")
        if (sensitiveContent.containsMatchIn(normalized)) return false
        if (sensitivePersianContent.containsMatchIn(normalized)) return false
        if (currencyAmount.containsMatchIn(normalized)) return false
        if (emailAddress.containsMatchIn(normalized)) return false
        if (phoneNumber.containsMatchIn(normalized)) return false
        if (longNumericToken.containsMatchIn(normalized)) return false
        return true
    }
}
