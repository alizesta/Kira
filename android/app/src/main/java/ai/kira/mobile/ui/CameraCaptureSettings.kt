package ai.kira.mobile.ui

import androidx.compose.material3.Button
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.launch
import ai.kira.mobile.application.KiraContainer
import ai.kira.mobile.domain.model.LocalIdentity
import ai.kira.mobile.platform.screen.ScreenContextFrameBus
import ai.kira.mobile.ui.components.KiraCard

@Composable
internal fun CameraCaptureSettings(
    container: KiraContainer,
    identity: LocalIdentity?
) {
    val scope = rememberCoroutineScope()
    val selectedFrame by ScreenContextFrameBus.selectedFrame.collectAsState()
    val frameStatus by ScreenContextFrameBus.status.collectAsState()
    var busy by remember { mutableStateOf(false) }
    var status by remember { mutableStateOf<String?>(null) }

    KiraCard {
        Text("دوربین · ثبت اختیاری تصویر", style = MaterialTheme.typography.titleMedium)
        Text(
            "دوربین فقط با اقدام تو و از طریق رابط سیستمی Android باز می‌شود. Kira فقط پیش‌نمایش کم‌وضوح را موقتاً در حافظه نگه می‌دارد؛ هیچ تصویری ذخیره یا خودکار ارسال نمی‌شود.",
            style = MaterialTheme.typography.bodySmall,
            color = MaterialTheme.colorScheme.onSurfaceVariant
        )
        Button(
            enabled = identity != null && !busy,
            onClick = {
                val current = identity ?: return@Button
                busy = true
                status = null
                scope.launch {
                    try {
                        val result = container.capabilityDispatcher.dispatchFromUserInterface(
                            "kira.android.camera.capture",
                            current.accountId,
                            current.deviceId
                        )
                        status = if (result.success) {
                            "دوربین سیستمی باز شد؛ بعد از ثبت، تصویر فقط برای پیوست دستی آماده می‌شود."
                        } else {
                            "باز کردن دوربین رد شد: " + (result.safeErrorCode ?: "UNKNOWN")
                        }
                    } catch (cancelled: CancellationException) {
                        throw cancelled
                    } catch (_: Exception) {
                        status = "باز کردن دوربین ناموفق بود."
                    } finally {
                        busy = false
                    }
                }
            }
        ) { Text(if (busy) "در حال باز کردن دوربین…" else "باز کردن دوربین") }

        if (selectedFrame != null) {
            Text("پیش‌نمایش انتخاب‌شده برای چت", style = MaterialTheme.typography.labelMedium)
            ScreenContextFramePreview(selectedFrame!!)
            TextButton(onClick = { ScreenContextFrameBus.clearSelectedFrame() }) {
                Text("پاک کردن تصویر انتخاب‌شده")
            }
        }
        frameStatus?.let {
            Text(it, style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
        }
        status?.let {
            Text(it, style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
        }
    }
}
