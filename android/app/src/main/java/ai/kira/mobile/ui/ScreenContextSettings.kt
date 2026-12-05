package ai.kira.mobile.ui

import android.Manifest
import android.app.Activity
import android.content.pm.PackageManager
import android.media.projection.MediaProjectionManager
import android.os.Build
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.material3.Button
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.unit.dp
import androidx.core.content.ContextCompat
import kotlinx.coroutines.launch
import ai.kira.mobile.application.KiraContainer
import ai.kira.mobile.domain.model.CapabilityInvocation
import ai.kira.mobile.domain.model.CapabilityOrigin
import ai.kira.mobile.domain.model.LocalIdentity
import ai.kira.mobile.platform.screen.ScreenContextFrameBus
import ai.kira.mobile.ui.components.KiraCard

@Composable
internal fun ScreenContextSettings(container: KiraContainer, identity: LocalIdentity?) {
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    val active by ScreenContextFrameBus.active.collectAsState()
    val sessionStatus by ScreenContextFrameBus.status.collectAsState()
    val frame by ScreenContextFrameBus.latestFrame.collectAsState()
    val selectedFrame by ScreenContextFrameBus.selectedFrame.collectAsState()
    val displayFrame = frame ?: selectedFrame
    var status by remember { mutableStateOf<String?>(null) }

    val projectionLauncher = rememberLauncherForActivityResult(
        ActivityResultContracts.StartActivityForResult()
    ) { result ->
        val data = result.data
        if (result.resultCode == Activity.RESULT_OK && data != null) {
            val current = identity
            if (current == null) {
                status = "هویت نصب آماده نیست."
            } else {
                scope.launch {
                    try {
                        val token = container.capabilityDispatcher.issueMediaProjectionConsent(
                            current.accountId, current.deviceId, result.resultCode, data
                        )
                        val dispatched = container.capabilityDispatcher.dispatch(
                            CapabilityInvocation(
                                "kira.android.screen.capture.start",
                                current.accountId,
                                current.deviceId,
                                null,
                                CapabilityOrigin.USER_INTERFACE,
                                "{}",
                                token
                            )
                        )
                        status = if (dispatched.success) "درخواست شروع نشست صفحه ارسال شد."
                            else "شروع نشست صفحه رد شد: ${dispatched.safeErrorCode}"
                    } catch (_: Exception) {
                        status = "شروع نشست اشتراک صفحه ناموفق بود."
                    }
                }
            }
        } else {
            status = "درخواست اشتراک صفحه لغو شد؛ هیچ تصویری دریافت نشد."
        }
    }

    fun requestProjectionConsent() {
        val manager = context.getSystemService(MediaProjectionManager::class.java)
        if (manager == null) {
            status = "قابلیت اشتراک صفحه در این دستگاه موجود نیست."
            return
        }
        projectionLauncher.launch(manager.createScreenCaptureIntent())
    }

    val notificationPermissionLauncher = rememberLauncherForActivityResult(
        ActivityResultContracts.RequestPermission()
    ) { granted ->
        if (granted) requestProjectionConsent()
        else status = "برای نمایش اعلان دائمیِ وضعیت ضبط، اجازهٔ اعلان لازم است."
    }

    KiraCard {
        Text("زمینهٔ صفحه · نشست اختیاری", style = MaterialTheme.typography.titleMedium)
        Text(
            "اشتراک صفحه فقط پس از تأیید پنجرهٔ سیستمی اندروید شروع می‌شود. فریم‌ها فقط در حافظه می‌مانند؛ ارسال به مدل فقط با پیوست دستی در چت Device و فشردن ارسال انجام می‌شود. Connected فعلاً تصویر نمی‌پذیرد.",
            style = MaterialTheme.typography.bodySmall,
            color = MaterialTheme.colorScheme.onSurfaceVariant
        )
        Button(
            onClick = {
                if (active) {
                    val current = identity
                    if (current != null) scope.launch {
                        val dispatched = container.capabilityDispatcher.dispatchFromUserInterface(
                            "kira.android.screen.capture.stop", current.accountId, current.deviceId
                        )
                        status = if (dispatched.success) "درخواست توقف نشست صفحه ارسال شد."
                            else "توقف نشست صفحه ناموفق بود."
                    }
                } else if (
                    Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU &&
                    ContextCompat.checkSelfPermission(context, Manifest.permission.POST_NOTIFICATIONS) != PackageManager.PERMISSION_GRANTED
                ) {
                    notificationPermissionLauncher.launch(Manifest.permission.POST_NOTIFICATIONS)
                } else {
                    requestProjectionConsent()
                }
            }
        ) { Text(if (active) "توقف اشتراک صفحه" else "شروع اشتراک صفحه") }
        Text(
            if (active) "نشست صفحه فعال است؛ برای توقف از همین‌جا یا اعلان دائمی استفاده کن."
            else "نشست صفحه غیرفعال است.",
            style = MaterialTheme.typography.labelSmall
        )
        if (displayFrame != null) {
            Text(
                (if (selectedFrame != null) "فریم انتخاب‌شده: " else "آخرین فریم زنده: ") +
                    displayFrame!!.width + "×" + displayFrame!!.height + " · " +
                    displayFrame!!.jpegBytes.size + " بایت",
                style = MaterialTheme.typography.labelSmall
            )
        }
        if (selectedFrame != null) {
            TextButton(onClick = { ScreenContextFrameBus.clearSelectedFrame() }) {
                Text("پاک کردن فریم انتخاب‌شده")
            }
        }
        if (displayFrame != null) ScreenContextFramePreview(displayFrame)
        if (sessionStatus != null) Text(sessionStatus!!, style = MaterialTheme.typography.bodySmall)
        if (status != null) Text(status!!, style = MaterialTheme.typography.bodySmall)
        Text(
            "نوار وضعیت و نوار پایین سیستم سیاه می‌شوند. تصویر روی دیسک ذخیره نمی‌شود؛ فریم انتخاب‌شده فقط پس از پیوست دستی و ارسال پیام به Gemini Vision در Device فرستاده می‌شود.",
            style = MaterialTheme.typography.labelSmall,
            color = MaterialTheme.colorScheme.onSurfaceVariant
        )
    }
}
