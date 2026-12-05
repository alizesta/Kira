package ai.kira.mobile.platform.screen

import android.app.Activity
import ai.kira.mobile.BuildConfig
import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.app.Service
import android.content.Context
import android.content.Intent
import android.content.pm.ServiceInfo
import android.graphics.Bitmap
import android.graphics.Canvas
import android.graphics.Paint
import android.graphics.PixelFormat
import android.hardware.display.DisplayManager
import android.hardware.display.VirtualDisplay
import android.media.Image
import android.media.ImageReader
import android.media.projection.MediaProjection
import android.media.projection.MediaProjectionManager
import android.os.Build
import android.os.Handler
import android.os.HandlerThread
import android.os.IBinder
import android.os.Looper
import android.os.SystemClock
import androidx.core.app.NotificationCompat
import androidx.work.ExistingWorkPolicy
import androidx.work.OneTimeWorkRequestBuilder
import androidx.work.WorkManager
import ai.kira.mobile.MainActivity
import java.io.ByteArrayOutputStream
import java.util.concurrent.TimeUnit
import kotlin.math.roundToInt

/**
 * User-consented screen context session. Frames are redacted, bounded and published in RAM only.
 * No frame is written to disk, uploaded or sent to a model by this service.
 */
class KiraScreenCaptureService : Service() {
    private var projection: MediaProjection? = null
    private var projectionCallback: MediaProjection.Callback? = null
    private var imageReader: ImageReader? = null
    private var virtualDisplay: VirtualDisplay? = null
    private var captureThread: HandlerThread? = null
    private var lastFrameAtElapsed = 0L
    private val mainHandler = Handler(Looper.getMainLooper())
    private val sessionTimeout = Runnable {
        cancelExpiryWork()
        stopSession()
        ScreenContextFrameBus.setStatus("نشست صفحه به سقف زمانی مجاز رسید و متوقف شد.")
        stopSelf()
    }

    override fun onBind(intent: Intent?): IBinder? = null

    override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
        when (intent?.action) {
            ACTION_ERASE -> {
                cancelExpiryWork()
                mainHandler.removeCallbacks(sessionTimeout)
                stopSession()
                ScreenContextFrameBus.clearSelectedFrame()
                ScreenContextFrameBus.clearLatestFrame()
                ScreenContextFrameBus.setStatus("داده‌های تصویری موقت پاک شدند.")
                stopSelfResult(startId)
                return START_NOT_STICKY
            }
            ACTION_STOP -> {
                cancelExpiryWork()
                mainHandler.removeCallbacks(sessionTimeout)
                stopSession()
                stopSelfResult(startId)
                return START_NOT_STICKY
            }
            ACTION_START -> Unit
            else -> {
                stopSelfResult(startId)
                return START_NOT_STICKY
            }
        }

        if (!BuildConfig.KIRA_ENABLE_SCREEN_CONTEXT) {
            cancelExpiryWork()
            mainHandler.removeCallbacks(sessionTimeout)
            stopSession()
            stopSelfResult(startId)
            return START_NOT_STICKY
        }

        if (projection != null) return START_NOT_STICKY
        val resultCode = intent.getIntExtra(EXTRA_RESULT_CODE, Activity.RESULT_CANCELED)
        @Suppress("DEPRECATION")
        val resultData = intent.getParcelableExtra<Intent>(EXTRA_RESULT_DATA)
        if (resultCode != Activity.RESULT_OK || resultData == null) {
            stopSelfResult(startId)
            return START_NOT_STICKY
        }

        ScreenContextFrameBus.clearSelectedFrame()
        ScreenContextFrameBus.clearLatestFrame()
        ScreenContextFrameBus.setStatus(null)
        try {
            createNotificationChannel()
            val notification = buildNotification()
            if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q) {
                startForeground(
                    NOTIFICATION_ID,
                    notification,
                    ServiceInfo.FOREGROUND_SERVICE_TYPE_MEDIA_PROJECTION
                )
            } else {
                startForeground(NOTIFICATION_ID, notification)
            }
            val manager = getSystemService(MediaProjectionManager::class.java)
                ?: throw IllegalStateException("MediaProjection is unavailable.")
            val mediaProjection = manager.getMediaProjection(resultCode, resultData)
                ?: throw SecurityException("Screen capture consent is no longer valid.")
            startCapture(mediaProjection)
        } catch (error: Exception) {
            stopSession()
            ScreenContextFrameBus.setStatus(
                error.message?.filterNot(Char::isISOControl)?.take(160)
                    ?: "نشست اشتراک صفحه به‌درستی شروع نشد."
            )
            stopSelfResult(startId)
        }
        return START_NOT_STICKY
    }

    private fun startCapture(mediaProjection: MediaProjection) {
        val metrics = resources.displayMetrics
        val sourceWidth = metrics.widthPixels.coerceAtLeast(1)
        val sourceHeight = metrics.heightPixels.coerceAtLeast(1)
        val captureSize = ScreenFramePolicy.captureSize(sourceWidth, sourceHeight)
            ?: throw IllegalArgumentException("Display dimensions exceed the supported capture bounds.")
        val width = captureSize.first
        val height = captureSize.second

        val thread = HandlerThread("KiraScreenCapture").apply { start() }
        captureThread = thread
        val handler = Handler(thread.looper)
        val reader = ImageReader.newInstance(width, height, PixelFormat.RGBA_8888, 2)
        imageReader = reader
        reader.setOnImageAvailableListener(::processLatestImage, handler)

        val callback = object : MediaProjection.Callback() {
            override fun onStop() {
                cancelExpiryWork()
                mainHandler.removeCallbacks(sessionTimeout)
                stopSession()
                stopSelf()
            }
        }
        projectionCallback = callback
        mediaProjection.registerCallback(callback, Handler(mainLooper))
        projection = mediaProjection
        virtualDisplay = mediaProjection.createVirtualDisplay(
            "KiraScreenContext",
            width,
            height,
            metrics.densityDpi,
            DisplayManager.VIRTUAL_DISPLAY_FLAG_AUTO_MIRROR,
            reader.surface,
            null,
            handler
        ) ?: throw IllegalStateException("Could not start the screen capture display.")
        ScreenContextFrameBus.setActive(true)
        ScreenContextFrameBus.setStatus("نشست اشتراک صفحه فعال است؛ حداکثر زمان هر نشست ۱۵ دقیقه است.")
        mainHandler.postDelayed(sessionTimeout, MAX_SESSION_MILLIS)
        scheduleExpiryWork()
    }

    private fun processLatestImage(reader: ImageReader) {
        val image = try {
            reader.acquireLatestImage()
        } catch (_: RuntimeException) {
            null
        } ?: return
        try {
            if (!ScreenContextFrameBus.active.value) return
            val now = SystemClock.elapsedRealtime()
            if (now - lastFrameAtElapsed < FRAME_INTERVAL_MILLIS) return
            lastFrameAtElapsed = now
            val frame = redactAndEncode(image) ?: return
            if (!ScreenContextFrameBus.active.value) return
            ScreenContextFrameBus.publish(frame)
        } catch (_: Exception) {
            // A malformed/oversized frame is dropped; capture continues without retaining it.
        } finally {
            image.close()
        }
    }

    private fun redactAndEncode(image: Image): ScreenContextFrame? {
        val plane = image.planes.firstOrNull() ?: return null
        val pixelStride = plane.pixelStride
        val rowStride = plane.rowStride
        if (pixelStride < 4 || rowStride < image.width * pixelStride || image.width <= 0 || image.height <= 0) return null
        if (image.width.toLong() * image.height > MAX_SOURCE_PIXELS) return null

        val buffer = plane.buffer.duplicate()
        val lastPixelEnd = (image.height - 1L) * rowStride + (image.width - 1L) * pixelStride + 4L
        if (lastPixelEnd > buffer.limit()) return null
        val pixels = IntArray(image.width * image.height)
        for (y in 0 until image.height) {
            val rowOffset = y * rowStride
            val pixelRowOffset = y * image.width
            for (x in 0 until image.width) {
                val offset = rowOffset + x * pixelStride
                val red = buffer.get(offset).toInt() and 0xff
                val green = buffer.get(offset + 1).toInt() and 0xff
                val blue = buffer.get(offset + 2).toInt() and 0xff
                val alpha = buffer.get(offset + 3).toInt() and 0xff
                pixels[pixelRowOffset + x] = (alpha shl 24) or (red shl 16) or (green shl 8) or blue
            }
        }
        val visible = Bitmap.createBitmap(image.width, image.height, Bitmap.Config.ARGB_8888)
        visible.setPixels(pixels, 0, image.width, 0, 0, image.width, image.height)
        val canvas = Canvas(visible)
        val redactionPaint = Paint().apply { color = android.graphics.Color.BLACK }
        val displayMetrics = resources.displayMetrics
        val scaleX = image.width.toFloat() / displayMetrics.widthPixels.coerceAtLeast(1)
        val scaleY = image.height.toFloat() / displayMetrics.heightPixels.coerceAtLeast(1)
        val statusBarHeight = (systemDimension("status_bar_height") * scaleY).roundToInt()
        val navigationBarHeightPixels = systemDimension(
            if (image.width > image.height) "navigation_bar_height_landscape" else "navigation_bar_height"
        ).takeIf { it > 0 } ?: systemDimension("navigation_bar_height")
        val navigationBarHeight = (navigationBarHeightPixels * scaleY).roundToInt()
        val navigationBarWidth = (systemDimension("navigation_bar_width") * scaleX).roundToInt()
        val insets = ScreenFramePolicy.systemChromeInsets(
            image.width,
            image.height,
            statusBarHeight,
            navigationBarHeight,
            navigationBarWidth
        )
        if (insets.top > 0) {
            canvas.drawRect(0f, 0f, image.width.toFloat(), insets.top.toFloat(), redactionPaint)
        }
        if (insets.bottom > 0) {
            canvas.drawRect(
                0f,
                (image.height - insets.bottom).toFloat(),
                image.width.toFloat(),
                image.height.toFloat(),
                redactionPaint
            )
        }
        if (insets.left > 0) {
            canvas.drawRect(0f, 0f, insets.left.toFloat(), image.height.toFloat(), redactionPaint)
        }
        if (insets.right > 0) {
            canvas.drawRect(
                (image.width - insets.right).toFloat(),
                0f,
                image.width.toFloat(),
                image.height.toFloat(),
                redactionPaint
            )
        }

        val outputBitmap = visible

            return try {
                val bytes = ByteArrayOutputStream().use { output ->
                    if (!outputBitmap.compress(Bitmap.CompressFormat.JPEG, JPEG_QUALITY, output)) return null
                    output.toByteArray()
                }
                if (!ScreenFramePolicy.acceptsEncodedFrame(bytes.size)) return null
                ScreenContextFrame(bytes, outputBitmap.width, outputBitmap.height, System.currentTimeMillis())
            } finally {
                outputBitmap.recycle()
            }
    }

    private fun systemDimension(name: String): Int {
        val resourceId = resources.getIdentifier(name, "dimen", "android")
        if (resourceId == 0) return 0
        return runCatching { resources.getDimensionPixelSize(resourceId) }.getOrDefault(0)
    }

    private fun scheduleExpiryWork() {
        runCatching {
            val request = OneTimeWorkRequestBuilder<ScreenCaptureExpiryWorker>()
                .setInitialDelay(MAX_SESSION_MILLIS, TimeUnit.MILLISECONDS)
                .build()
            WorkManager.getInstance(applicationContext).enqueueUniqueWork(
                EXPIRY_WORK_NAME,
                ExistingWorkPolicy.REPLACE,
                request
            )
        }
    }

    private fun cancelExpiryWork() {
        runCatching {
            WorkManager.getInstance(applicationContext).cancelUniqueWork(EXPIRY_WORK_NAME)
        }
    }

    private fun createNotificationChannel() {
        if (Build.VERSION.SDK_INT < Build.VERSION_CODES.O) return
        val manager = getSystemService(NotificationManager::class.java) ?: return
        manager.createNotificationChannel(
            NotificationChannel(
                CHANNEL_ID,
                "Kira screen context",
                NotificationManager.IMPORTANCE_LOW
            ).apply {
                description = "Visible indicator while the user-approved screen context session is active."
                setShowBadge(false)
            }
        )
    }

    private fun buildNotification(): Notification {
        val openApp = PendingIntent.getActivity(
            this,
            OPEN_REQUEST_CODE,
            Intent(this, MainActivity::class.java).addFlags(Intent.FLAG_ACTIVITY_SINGLE_TOP),
            PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE
        )
        val stopService = PendingIntent.getService(
            this,
            STOP_REQUEST_CODE,
            Intent(this, KiraScreenCaptureService::class.java).setAction(ACTION_STOP),
            PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE
        )
        return NotificationCompat.Builder(this, CHANNEL_ID)
            .setSmallIcon(android.R.drawable.ic_menu_view)
            .setContentTitle("Kira · اشتراک صفحه فعال است")
            .setContentText("فریم‌ها فقط در حافظه پردازش می‌شوند؛ برای توقف لمس کن.")
            .setContentIntent(openApp)
            .setOngoing(true)
            .setOnlyAlertOnce(true)
            .setCategory(NotificationCompat.CATEGORY_SERVICE)
            .addAction(0, "توقف", stopService)
            .build()
    }

    private fun stopSession() {
        mainHandler.removeCallbacks(sessionTimeout)
        val currentProjection = projection
        projection = null
        val callback = projectionCallback
        projectionCallback = null
        if (currentProjection != null) {
            if (callback != null) {
                runCatching { currentProjection.unregisterCallback(callback) }
            }
            runCatching { currentProjection.stop() }
        }
        runCatching { virtualDisplay?.release() }
        virtualDisplay = null
        runCatching { imageReader?.setOnImageAvailableListener(null, null) }
        runCatching { imageReader?.close() }
        imageReader = null
        captureThread?.quitSafely()
        captureThread = null
        lastFrameAtElapsed = 0L
        ScreenContextFrameBus.setActive(false)
        ScreenContextFrameBus.pinLatestFrame()
        ScreenContextFrameBus.clearLatestFrame()
        ScreenContextFrameBus.setStatus("نشست اشتراک صفحه متوقف شد؛ آخرین فریم فقط در حافظه برای انتخاب دستی باقی ماند.")
        stopForeground(STOP_FOREGROUND_REMOVE)
    }

    override fun onDestroy() {
        stopSession()
        super.onDestroy()
    }

    companion object {
        private const val ACTION_START = "ai.kira.mobile.screen.START"
        private const val ACTION_STOP = "ai.kira.mobile.screen.STOP"
        private const val ACTION_ERASE = "ai.kira.mobile.screen.ERASE"
        private const val EXTRA_RESULT_CODE = "screen_result_code"
        private const val EXTRA_RESULT_DATA = "screen_result_data"
        private const val CHANNEL_ID = "kira_screen_context"
        private const val NOTIFICATION_ID = 3201
        private const val OPEN_REQUEST_CODE = 3202
        private const val STOP_REQUEST_CODE = 3203
        private const val MAX_SOURCE_PIXELS = 4_000_000L
        private const val FRAME_INTERVAL_MILLIS = 1_500L
        private const val JPEG_QUALITY = 65
        private const val MAX_SESSION_MILLIS = 15 * 60 * 1000L
        private const val EXPIRY_WORK_NAME = "kira-screen-context-expiry"

        fun start(context: Context, resultCode: Int, resultData: Intent) {
            val intent = Intent(context, KiraScreenCaptureService::class.java)
                .setAction(ACTION_START)
                .putExtra(EXTRA_RESULT_CODE, resultCode)
                .putExtra(EXTRA_RESULT_DATA, resultData)
            androidx.core.content.ContextCompat.startForegroundService(context, intent)
        }

        fun stop(context: Context) {
            context.startService(
                Intent(context, KiraScreenCaptureService::class.java).setAction(ACTION_STOP)
            )
        }

        fun erase(context: Context) {
            context.startService(
                Intent(context, KiraScreenCaptureService::class.java).setAction(ACTION_ERASE)
            )
        }
    }
}
