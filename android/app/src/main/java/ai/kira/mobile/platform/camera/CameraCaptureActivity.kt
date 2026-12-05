package ai.kira.mobile.platform.camera

import android.graphics.Bitmap
import android.os.Bundle
import androidx.activity.ComponentActivity
import androidx.activity.result.contract.ActivityResultContracts
import ai.kira.mobile.platform.screen.ScreenContextFrameBus

/**
 * Non-exported trampoline for Android's visible system camera UI.
 * Kira never opens the camera device or requests CAMERA permission itself.
 */
class CameraCaptureActivity : ComponentActivity() {
    private var frameGenerationAtLaunch: Long = 0L

    private val cameraLauncher = registerForActivityResult(
        ActivityResultContracts.TakePicturePreview()
    ) { bitmap: Bitmap? ->
        if (bitmap == null) {
            ScreenContextFrameBus.setStatus("گرفتن تصویر لغو شد؛ تصویر تازه‌ای دریافت نشد.")
        } else {
            val frame = runCatching { CameraFrameEncoder.encode(bitmap) }.getOrNull()
            if (frame == null) {
                ScreenContextFrameBus.setStatus("تصویر دوربین از محدودیت اندازه یا حجم مجاز عبور کرد و نگه‌داری نشد.")
            } else {
                if (ScreenContextFrameBus.publishSelected(frame, frameGenerationAtLaunch)) {
                    ScreenContextFrameBus.setStatus(
                        "پیش‌نمایش دوربین آماده است؛ فقط با انتخاب پیوست و فشردن ارسال در چت استفاده می‌شود."
                    )
                } else {
                    ScreenContextFrameBus.setStatus("تصویر پس از پاک‌سازی داده‌ها دور انداخته شد.")
                }
            }
        }
        finish()
    }

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        if (savedInstanceState == null) {
            frameGenerationAtLaunch = ScreenContextFrameBus.currentGeneration()
            try {
                cameraLauncher.launch(null)
            } catch (_: Exception) {
                ScreenContextFrameBus.setStatus("برنامهٔ دوربین در این دستگاه در دسترس نیست.")
                finish()
            }
        }
    }
}
