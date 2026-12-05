package ai.kira.mobile.ui

import android.Manifest
import android.content.Intent
import android.content.pm.PackageManager
import android.net.Uri
import android.os.Build
import android.provider.Settings
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Switch
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.core.content.ContextCompat
import ai.kira.mobile.platform.overlay.FloatingAssistantState
import ai.kira.mobile.platform.overlay.KiraFloatingAssistantService
import ai.kira.mobile.ui.components.KiraCard

@Composable
internal fun FloatingAssistantSettings() {
    val context = LocalContext.current
    val running by FloatingAssistantState.running.collectAsState()
    val serviceStatus by FloatingAssistantState.status.collectAsState()
    var pendingStart by remember { mutableStateOf(false) }
    var localStatus by remember { mutableStateOf<String?>(null) }

    fun startAssistant() {
        FloatingAssistantState.setStatus(null)
        try {
            ContextCompat.startForegroundService(
                context,
                Intent(context, KiraFloatingAssistantService::class.java)
                    .setAction(KiraFloatingAssistantService.ACTION_START)
            )
            localStatus = "درخواست فعال‌سازی دستیار شناور ثبت شد."
        } catch (_: Exception) {
            pendingStart = false
            localStatus = "شروع سرویس دستیار شناور ممکن نشد."
        }
    }

    val notificationPermissionLauncher = rememberLauncherForActivityResult(
        ActivityResultContracts.RequestPermission()
    ) { granted ->
        if (granted) {
            startAssistant()
        } else {
            pendingStart = false
            localStatus = "برای اجرای سرویسِ قابل مشاهده، اجازهٔ اعلان لازم است."
        }
    }

    val overlaySettingsLauncher = rememberLauncherForActivityResult(
        ActivityResultContracts.StartActivityForResult()
    ) {
        if (pendingStart && Settings.canDrawOverlays(context)) {
            if (
                Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU &&
                ContextCompat.checkSelfPermission(context, Manifest.permission.POST_NOTIFICATIONS) !=
                PackageManager.PERMISSION_GRANTED
            ) {
                notificationPermissionLauncher.launch(Manifest.permission.POST_NOTIFICATIONS)
            } else {
                startAssistant()
            }
        } else if (pendingStart) {
            pendingStart = false
            localStatus = "مجوز نمایش روی برنامه‌های دیگر داده نشد؛ دستیار شناور فعال نشد."
        }
    }

    LaunchedEffect(running, serviceStatus) {
        if (running || serviceStatus != null) pendingStart = false
    }

    KiraCard {
        Text("دستیار شناور Kira", style = MaterialTheme.typography.titleMedium)
        Text(
            "این گزینه به‌صورت پیش‌فرض خاموش است. پس از اجازهٔ صریح Android، یک دکمهٔ کوچک برای باز کردن Kira نمایش داده می‌شود. هیچ تصویر، صدا یا ورودی‌ای جمع‌آوری نمی‌شود و سرویس فقط تا زمان توقف دستی فعال می‌ماند.",
            style = MaterialTheme.typography.bodySmall,
            color = MaterialTheme.colorScheme.onSurfaceVariant
        )
        Row(verticalAlignment = Alignment.CenterVertically) {
            Column(modifier = Modifier.weight(1f)) {
                Text(if (running) "دستیار شناور فعال است" else "دستیار شناور خاموش است")
                Text(
                    "نیازمند مجوز نمایش روی برنامه‌های دیگر و اعلان دائمی",
                    style = MaterialTheme.typography.labelSmall,
                    color = MaterialTheme.colorScheme.onSurfaceVariant
                )
            }
            Switch(
                checked = running || pendingStart,
                onCheckedChange = { enabled ->
                    localStatus = null
                    if (!enabled) {
                        pendingStart = false
                        KiraFloatingAssistantService.stop(context)
                    } else {
                        pendingStart = true
                        FloatingAssistantState.setStatus(null)
                        if (!Settings.canDrawOverlays(context)) {
                            overlaySettingsLauncher.launch(
                                Intent(
                                    Settings.ACTION_MANAGE_OVERLAY_PERMISSION,
                                    Uri.parse("package:${context.packageName}")
                                )
                            )
                        } else if (
                            Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU &&
                            ContextCompat.checkSelfPermission(context, Manifest.permission.POST_NOTIFICATIONS) !=
                            PackageManager.PERMISSION_GRANTED
                        ) {
                            notificationPermissionLauncher.launch(Manifest.permission.POST_NOTIFICATIONS)
                        } else {
                            startAssistant()
                        }
                    }
                }
            )
        }
        serviceStatus?.let {
            Text(it, style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
        }
        localStatus?.let {
            Text(it, style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
        }
    }
}
