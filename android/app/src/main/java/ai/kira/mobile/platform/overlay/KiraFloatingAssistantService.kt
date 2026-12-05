package ai.kira.mobile.platform.overlay

import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.app.Service
import android.content.Context
import android.content.Intent
import android.content.pm.ServiceInfo
import android.graphics.Color
import android.graphics.PixelFormat
import android.graphics.drawable.GradientDrawable
import android.os.Build
import android.os.IBinder
import android.provider.Settings
import android.view.Gravity
import android.view.View
import android.view.WindowManager
import android.widget.LinearLayout
import android.widget.TextView
import androidx.core.app.NotificationCompat
import ai.kira.mobile.MainActivity

/**
 * Explicitly user-started overlay containing only Open Kira and Stop controls.
 * It has no capture, input monitoring, polling, boot receiver or autonomous work.
 */
class KiraFloatingAssistantService : Service() {
    private var overlayView: View? = null
    private var windowManager: WindowManager? = null

    override fun onBind(intent: Intent?): IBinder? = null

    override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
        when (intent?.action) {
            ACTION_STOP -> {
                stopSelfResult(startId)
                return START_NOT_STICKY
            }
            ACTION_START -> Unit
            else -> {
                stopSelfResult(startId)
                return START_NOT_STICKY
            }
        }

        if (!Settings.canDrawOverlays(this)) {
            FloatingAssistantState.setStatus("مجوز نمایش روی برنامه‌های دیگر لغو شده است.")
            stopSelfResult(startId)
            return START_NOT_STICKY
        }
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU &&
            checkSelfPermission(android.Manifest.permission.POST_NOTIFICATIONS) !=
            android.content.pm.PackageManager.PERMISSION_GRANTED
        ) {
            FloatingAssistantState.setStatus("برای نمایش اعلان دائمیِ کنترل دستیار، مجوز اعلان لازم است.")
            stopSelfResult(startId)
            return START_NOT_STICKY
        }
        if (overlayView != null) return START_NOT_STICKY

        try {
            createNotificationChannel()
            val notification = buildNotification()
            if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.UPSIDE_DOWN_CAKE) {
                startForeground(
                    NOTIFICATION_ID,
                    notification,
                    ServiceInfo.FOREGROUND_SERVICE_TYPE_SPECIAL_USE
                )
            } else {
                startForeground(NOTIFICATION_ID, notification)
            }
            addOverlay()
            FloatingAssistantState.setRunning(true)
            FloatingAssistantState.setStatus("دکمهٔ شناور فعال است؛ از خود دکمه یا اعلان می‌توانی آن را متوقف کنی.")
        } catch (_: Exception) {
            removeOverlay()
            FloatingAssistantState.setRunning(false)
            FloatingAssistantState.setStatus("فعال‌سازی دستیار شناور ناموفق بود؛ مجوزها و محدودیت‌های Android را بررسی کن.")
            stopForeground(STOP_FOREGROUND_REMOVE)
            stopSelfResult(startId)
        }
        return START_NOT_STICKY
    }

    private fun addOverlay() {
        val manager = getSystemService(WindowManager::class.java)
            ?: throw IllegalStateException("Window manager is unavailable.")
        val container = LinearLayout(this).apply {
            orientation = LinearLayout.HORIZONTAL
            gravity = Gravity.CENTER
            background = GradientDrawable().apply {
                setColor(Color.rgb(34, 38, 54))
                cornerRadius = dp(28).toFloat()
            }
            contentDescription = "کنترل شناور Kira"
            importantForAccessibility = View.IMPORTANT_FOR_ACCESSIBILITY_YES
        }
        val open = TextView(this).apply {
            text = "Kira"
            textSize = 14f
            setTextColor(Color.WHITE)
            gravity = Gravity.CENTER
            setPadding(dp(14), 0, dp(14), 0)
            minimumWidth = dp(64)
            minimumHeight = dp(48)
            contentDescription = "باز کردن برنامه Kira"
            isFocusable = true
            isClickable = true
            setOnClickListener {
                startActivity(
                    Intent(this@KiraFloatingAssistantService, MainActivity::class.java)
                        .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK or Intent.FLAG_ACTIVITY_SINGLE_TOP)
                )
            }
        }
        val close = TextView(this).apply {
            text = "×"
            textSize = 22f
            setTextColor(Color.WHITE)
            gravity = Gravity.CENTER
            minimumWidth = dp(48)
            minimumHeight = dp(48)
            contentDescription = "بستن دستیار شناور"
            isFocusable = true
            isClickable = true
            setOnClickListener { stopSelf() }
        }
        container.addView(open, LinearLayout.LayoutParams(
            LinearLayout.LayoutParams.WRAP_CONTENT, dp(48)
        ))
        container.addView(close, LinearLayout.LayoutParams(dp(48), dp(48)))

        val params = WindowManager.LayoutParams(
            WindowManager.LayoutParams.WRAP_CONTENT,
            WindowManager.LayoutParams.WRAP_CONTENT,
            WindowManager.LayoutParams.TYPE_APPLICATION_OVERLAY,
            WindowManager.LayoutParams.FLAG_NOT_FOCUSABLE or
                WindowManager.LayoutParams.FLAG_LAYOUT_IN_SCREEN,
            PixelFormat.TRANSLUCENT
        ).apply {
            gravity = Gravity.TOP or Gravity.END
            x = dp(12)
            y = dp(120)
        }
        manager.addView(container, params)
        windowManager = manager
        overlayView = container
    }

    private fun removeOverlay() {
        val view = overlayView
        overlayView = null
        if (view != null) runCatching { windowManager?.removeViewImmediate(view) }
        windowManager = null
    }

    private fun createNotificationChannel() {
        if (Build.VERSION.SDK_INT < Build.VERSION_CODES.O) return
        val manager = getSystemService(NotificationManager::class.java) ?: return
        manager.createNotificationChannel(
            NotificationChannel(
                CHANNEL_ID,
                "Kira floating assistant",
                NotificationManager.IMPORTANCE_LOW
            ).apply {
                description = "وضعیت و کنترل دستیار شناور Kira"
                setShowBadge(false)
            }
        )
    }

    private fun buildNotification(): android.app.Notification {
        val openIntent = PendingIntent.getActivity(
            this,
            OPEN_REQUEST_CODE,
            Intent(this, MainActivity::class.java).addFlags(Intent.FLAG_ACTIVITY_SINGLE_TOP),
            PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE
        )
        val stopIntent = PendingIntent.getService(
            this,
            STOP_REQUEST_CODE,
            Intent(this, KiraFloatingAssistantService::class.java).setAction(ACTION_STOP),
            PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE
        )
        return NotificationCompat.Builder(this, CHANNEL_ID)
            .setSmallIcon(android.R.drawable.ic_dialog_info)
            .setContentTitle("Kira · دستیار شناور فعال است")
            .setContentText("برای باز کردن Kira از حباب استفاده کن؛ برای توقف از اعلان اقدام کن.")
            .setContentIntent(openIntent)
            .setOngoing(true)
            .setOnlyAlertOnce(true)
            .setCategory(NotificationCompat.CATEGORY_SERVICE)
            .addAction(0, "توقف", stopIntent)
            .build()
    }

    private fun dp(value: Int): Int =
        (value * resources.displayMetrics.density).toInt().coerceAtLeast(1)

    override fun onDestroy() {
        val wasRunning = FloatingAssistantState.running.value
        removeOverlay()
        FloatingAssistantState.setRunning(false)
        if (wasRunning) {
            FloatingAssistantState.setStatus(
                if (Settings.canDrawOverlays(this)) {
                    "دستیار شناور متوقف شد."
                } else {
                    "مجوز نمایش روی برنامه‌های دیگر لغو شده است؛ دستیار شناور متوقف شد."
                }
            )
        }
        stopForeground(STOP_FOREGROUND_REMOVE)
        super.onDestroy()
    }

    companion object {
        const val ACTION_START = "ai.kira.mobile.overlay.START"
        const val ACTION_STOP = "ai.kira.mobile.overlay.STOP"
        private const val CHANNEL_ID = "kira_floating_assistant"
        private const val NOTIFICATION_ID = 3210
        private const val OPEN_REQUEST_CODE = 3211
        private const val STOP_REQUEST_CODE = 3212

        fun stop(context: Context) {
            context.startService(
                Intent(context, KiraFloatingAssistantService::class.java).setAction(ACTION_STOP)
            )
        }
    }
}
