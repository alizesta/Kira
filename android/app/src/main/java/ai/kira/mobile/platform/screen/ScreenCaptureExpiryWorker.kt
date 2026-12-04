package ai.kira.mobile.platform.screen

import android.content.Context
import android.content.Intent
import androidx.work.Worker
import androidx.work.WorkerParameters

/** One-shot safety backstop; the foreground service also enforces the session limit directly. */
class ScreenCaptureExpiryWorker(
    context: Context,
    parameters: WorkerParameters
) : Worker(context, parameters) {
    override fun doWork(): Result {
        applicationContext.stopService(
            Intent(applicationContext, KiraScreenCaptureService::class.java)
        )
        return Result.success()
    }
}
