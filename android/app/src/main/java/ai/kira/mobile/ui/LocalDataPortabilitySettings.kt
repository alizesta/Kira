package ai.kira.mobile.ui

import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.material3.Button
import androidx.compose.material3.Checkbox
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.unit.dp
import ai.kira.mobile.application.KiraContainer
import ai.kira.mobile.application.LocalDataPortabilityService
import ai.kira.mobile.domain.model.LocalIdentity
import ai.kira.mobile.ui.components.KiraCard
import java.io.ByteArrayOutputStream
import java.io.InputStream
import java.text.DateFormat
import java.util.Date
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext

@Composable
internal fun LocalDataPortabilitySettings(container: KiraContainer, identity: LocalIdentity?) {
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    var exportConsent by remember(identity) { mutableStateOf(false) }
    var importConsent by remember(identity) { mutableStateOf(false) }
    var confirmImport by remember(identity) { mutableStateOf(false) }
    var pendingArchive by remember(identity) { mutableStateOf<ByteArray?>(null) }
    var pendingPreview by remember(identity) { mutableStateOf<LocalDataPortabilityService.Preview?>(null) }
    var busy by remember(identity) { mutableStateOf(false) }
    var status by remember(identity) { mutableStateOf<String?>(null) }

    val exportLauncher = rememberLauncherForActivityResult(
        ActivityResultContracts.CreateDocument("application/json")
    ) { uri ->
        val current = identity
        if (uri == null) {
            status = "ذخیرهٔ خروجی لغو شد."
        } else if (current == null || !exportConsent) {
            status = "برای خروجی گرفتن، هویت محلی و رضایت صریح لازم است."
        } else {
            busy = true
            scope.launch {
                try {
                    val bytes = withContext(Dispatchers.IO) {
                        container.localDataPortability.export(current.accountId, current.deviceId, explicitConsent = true)
                    }
                    withContext(Dispatchers.IO) {
                        val output = context.contentResolver.openOutputStream(uri, "w")
                            ?: throw IllegalStateException("Selected destination cannot be opened.")
                        output.use {
                            it.write(bytes)
                            it.flush()
                        }
                    }
                    status = "خروجی JSON ذخیره شد (" + bytes.size + " بایت). فایل رمزنگاری نشده است؛ آن را در محل امن نگه دار."
                } catch (error: CancellationException) {
                    throw error
                } catch (_: Exception) {
                    status = "ساخت یا ذخیرهٔ خروجی ناموفق بود؛ دادهٔ محلی تغییر نکرد."
                } finally {
                    busy = false
                }
            }
        }
    }

    val importLauncher = rememberLauncherForActivityResult(
        ActivityResultContracts.OpenDocument()
    ) { uri ->
        val current = identity
        if (uri == null) {
            status = "انتخاب فایل ورودی لغو شد."
        } else if (current == null || !importConsent) {
            status = "برای بررسی فایل، هویت محلی و رضایت صریح لازم است."
        } else {
            busy = true
            pendingArchive = null
            pendingPreview = null
            confirmImport = false
            scope.launch {
                try {
                    val bytes = withContext(Dispatchers.IO) {
                        val input = context.contentResolver.openInputStream(uri)
                            ?: throw IllegalStateException("Selected archive cannot be opened.")
                        input.use { readBounded(it, MAX_LOCAL_ARCHIVE_BYTES) }
                    }
                    val preview = withContext(Dispatchers.IO) {
                        container.localDataPortability.preview(bytes, explicitConsent = true)
                    }
                    pendingArchive = bytes
                    pendingPreview = preview
                    status = "فایل معتبر است. هیچ داده‌ای هنوز وارد نشده است؛ خلاصه را بررسی و جداگانه تأیید کن."
                } catch (error: CancellationException) {
                    throw error
                } catch (_: Exception) {
                    status = "فایل نامعتبر، خراب یا بزرگ‌تر از حد مجاز است؛ هیچ داده‌ای وارد نشد."
                } finally {
                    busy = false
                }
            }
        }
    }

    KiraCard {
        Text("پشتیبان‌گیری و بازیابی محلی", style = MaterialTheme.typography.titleMedium)
        Text(
            "فقط تاریخچهٔ Device و حافظهٔ بلندمدت محلی Kira/Ren/Mika منتقل می‌شود. کلیدهای Provider، نشست‌ها، Outbox، حافظهٔ موقت، هویت دستگاه و کش/Conflictهای Core صادر یا وارد نمی‌شوند.",
            style = MaterialTheme.typography.bodySmall,
            color = MaterialTheme.colorScheme.onSurfaceVariant
        )
        Text(
            "خروجی یک فایل JSON خوانا و بدون رمزنگاری است. آن را مانند اطلاعات شخصی حساس نگه دار؛ این checksum فقط خرابی ناخواسته را تشخیص می‌دهد و اصالت فرستنده را ثابت نمی‌کند.",
            style = MaterialTheme.typography.bodySmall,
            color = MaterialTheme.colorScheme.error
        )
        Row(verticalAlignment = Alignment.CenterVertically) {
            Checkbox(
                checked = exportConsent,
                onCheckedChange = { exportConsent = it },
                enabled = identity != null && !busy
            )
            Text("می‌دانم فایل رمزنگاری نمی‌شود و اجازهٔ خروجی گرفتن از داده‌های محلی را می‌دهم.", style = MaterialTheme.typography.bodySmall)
        }
        Button(
            onClick = { exportLauncher.launch("kira-local-backup.json") },
            enabled = identity != null && exportConsent && !busy
        ) { Text("ذخیرهٔ پشتیبان JSON") }

        Spacer(Modifier.height(8.dp))
        Text("بازیابی", style = MaterialTheme.typography.titleSmall)
        Row(verticalAlignment = Alignment.CenterVertically) {
            Checkbox(
                checked = importConsent,
                onCheckedChange = {
                    importConsent = it
                    if (!it) {
                        pendingArchive = null
                        pendingPreview = null
                        confirmImport = false
                    }
                },
                enabled = identity != null && !busy
            )
            Text("اجازه می‌دهم فایل انتخابی بررسی شود؛ تا تأیید نهایی چیزی وارد نمی‌شود.", style = MaterialTheme.typography.bodySmall)
        }
        Button(
            onClick = {
                pendingArchive = null
                pendingPreview = null
                confirmImport = false
                importLauncher.launch(arrayOf("application/json", "text/json"))
            },
            enabled = identity != null && importConsent && !busy
        ) { Text("انتخاب فایل پشتیبان") }

        val preview = pendingPreview
        if (preview != null) {
            Column(verticalArrangement = Arrangement.spacedBy(4.dp)) {
                Text("پیش‌نمایش فایل", style = MaterialTheme.typography.titleSmall)
                Text("شناسه: " + preview.archiveId, style = MaterialTheme.typography.bodySmall)
                Text("تاریخ: " + DateFormat.getDateTimeInstance().format(Date(preview.createdAtMillis)), style = MaterialTheme.typography.bodySmall)
                Text("گفت‌وگوها: " + preview.conversationCount + " · پیام‌ها: " + preview.messageCount, style = MaterialTheme.typography.bodySmall)
                Text("حافظهٔ بلندمدت: " + preview.longTermMemoryCount + " · حجم: " + preview.byteCount + " بایت", style = MaterialTheme.typography.bodySmall)
                Row(verticalAlignment = Alignment.CenterVertically) {
                    Checkbox(
                        checked = confirmImport,
                        onCheckedChange = { confirmImport = it },
                        enabled = !busy
                    )
                    Text("واردکردن افزایشی را تأیید می‌کنم؛ داده‌های موجود بازنویسی نمی‌شوند.", style = MaterialTheme.typography.bodySmall)
                }
                Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                    Button(
                        onClick = {
                            val current = identity ?: return@Button
                            val bytes = pendingArchive ?: return@Button
                            busy = true
                            scope.launch {
                                try {
                                    val result = withContext(Dispatchers.IO) {
                                        container.localDataPortability.importArchive(
                                            bytes, current.accountId, current.deviceId, explicitConsent = true
                                        )
                                    }
                                    status = if (result.imported) {
                                        "بازیابی انجام شد: " + result.conversationsAdded + " گفت‌وگو، " +
                                            result.messagesAdded + " پیام و " + result.memoriesAdded + " حافظه اضافه شد."
                                    } else {
                                        "این محتوای پشتیبان قبلاً وارد شده بود؛ تغییری انجام نشد."
                                    }
                                    pendingArchive = null
                                    pendingPreview = null
                                    confirmImport = false
                                } catch (error: CancellationException) {
                                    throw error
                                } catch (_: Exception) {
                                    status = "بازیابی انجام نشد؛ تراکنش لغو شد و داده‌های قبلی حفظ شدند."
                                } finally {
                                    busy = false
                                }
                            }
                        },
                        enabled = identity != null && confirmImport && pendingArchive != null && !busy
                    ) { Text("تأیید و بازیابی") }
                    TextButton(
                        onClick = {
                            pendingArchive = null
                            pendingPreview = null
                            confirmImport = false
                            status = "پیش‌نمایش کنار گذاشته شد؛ داده‌ای وارد نشد."
                        },
                        enabled = !busy
                    ) { Text("لغو") }
                }
            }
        }
        if (busy) CircularProgressIndicator()
        if (status != null) {
            Text(status!!, style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
        }
    }
}

private fun readBounded(input: InputStream, maxBytes: Int): ByteArray {
    val output = ByteArrayOutputStream()
    val buffer = ByteArray(8 * 1024)
    var total = 0
    while (true) {
        val count = input.read(buffer)
        if (count < 0) break
        total += count
        require(total <= maxBytes) { "Archive exceeds the allowed size." }
        output.write(buffer, 0, count)
    }
    return output.toByteArray()
}

private const val MAX_LOCAL_ARCHIVE_BYTES = 16 * 1024 * 1024