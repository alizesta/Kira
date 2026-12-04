package ai.kira.mobile.platform.documents

import android.content.ContentResolver
import android.database.Cursor
import android.net.Uri
import android.provider.OpenableColumns
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import org.json.JSONArray
import org.json.JSONObject
import org.json.JSONTokener
import java.io.ByteArrayOutputStream
import java.nio.ByteBuffer
import java.nio.charset.CodingErrorAction
import java.nio.charset.StandardCharsets

data class SelectedDocumentContext(
    val displayName: String,
    val mimeType: String,
    val byteCount: Int,
    val text: String
)

/**
 * Reads only a user-selected content:// document. URI permission is deliberately
 * not persisted: access is limited to this picker grant and this read operation.
 */
class AndroidDocumentReader(
    private val contentResolver: ContentResolver
) {
    suspend fun read(uri: Uri): SelectedDocumentContext = withContext(Dispatchers.IO) {
        require(uri.scheme == ContentResolver.SCHEME_CONTENT && !uri.authority.isNullOrBlank()) {
            "فقط فایل انتخاب‌شده از طریق مرورگر اسناد اندروید قابل خواندن است."
        }

        val mimeType = contentResolver.getType(uri)
            ?.substringBefore(';')
            ?.trim()
            ?.lowercase()
            ?: throw IllegalArgumentException("نوع فایل توسط ارائه‌دهنده مشخص نشده است.")
        require(mimeType in ALLOWED_MIME_TYPES) {
            "این نوع فایل پشتیبانی نمی‌شود؛ فقط متن، Markdown، CSV و JSON مجاز هستند."
        }

        val metadata = queryMetadata(uri)
        require(metadata.second <= MAX_DOCUMENT_BYTES.toLong() || metadata.second < 0L) {
            "حجم فایل از سقف ۴۸ کیلوبایت بیشتر است."
        }

        val bytes = contentResolver.openInputStream(uri)?.use { input ->
            val output = ByteArrayOutputStream()
            val buffer = ByteArray(DEFAULT_BUFFER_SIZE)
            while (true) {
                val count = input.read(buffer)
                if (count < 0) break
                if (output.size() + count > MAX_DOCUMENT_BYTES) {
                    throw IllegalArgumentException("حجم فایل از سقف ۴۸ کیلوبایت بیشتر است.")
                }
                output.write(buffer, 0, count)
            }
            output.toByteArray()
        } ?: throw IllegalStateException("خواندن فایل انتخاب‌شده ممکن نشد.")

        val decoded = StandardCharsets.UTF_8.newDecoder()
            .onMalformedInput(CodingErrorAction.REPORT)
            .onUnmappableCharacter(CodingErrorAction.REPORT)
            .decode(ByteBuffer.wrap(bytes))
            .toString()
        require(decoded.none { it == '\u0000' || (it.code < 0x20 && it !in "\n\r\t") }) {
            "فایل شامل نویسه‌های کنترلی پشتیبانی‌نشده است."
        }
        require(decoded.length <= MAX_DOCUMENT_CHARS) {
            "متن سند از سقف ۱۰ هزار نویسه بیشتر است."
        }
        if (mimeType == MIME_JSON) validateJson(decoded)

        SelectedDocumentContext(
            displayName = metadata.first,
            mimeType = mimeType,
            byteCount = bytes.size,
            text = decoded
        )
    }

    private fun queryMetadata(uri: Uri): Pair<String, Long> {
        val projection = arrayOf(OpenableColumns.DISPLAY_NAME, OpenableColumns.SIZE)
        val cursor: Cursor? = contentResolver.query(uri, projection, null, null, null)
        cursor?.use {
            if (it.moveToFirst()) {
                val rawName = it.getString(it.getColumnIndexOrThrow(OpenableColumns.DISPLAY_NAME)).orEmpty()
                val safeName = rawName.substringAfterLast('/').substringAfterLast('\\')
                    .filterNot { character -> character.isISOControl() }
                    .take(MAX_DISPLAY_NAME_CHARS)
                    .ifBlank { "document" }
                val sizeIndex = it.getColumnIndex(OpenableColumns.SIZE)
                val size = if (sizeIndex >= 0 && !it.isNull(sizeIndex)) it.getLong(sizeIndex) else -1L
                return safeName to size
            }
        }
        return "document" to -1L
    }

    private fun validateJson(text: String) {
        val parser = JSONTokener(text)
        val value = parser.nextValue()
        require(value is JSONObject || value is JSONArray) { "فایل JSON باید یک شیء یا آرایه باشد." }
        require(parser.nextClean() == '\u0000') { "فایل JSON دارای دادهٔ اضافی پس از مقدار اصلی است." }
    }

    private companion object {
        const val MAX_DOCUMENT_BYTES = 48 * 1024
        const val MAX_DOCUMENT_CHARS = 10_000
        const val MAX_DISPLAY_NAME_CHARS = 120
        const val MIME_JSON = "application/json"
        val ALLOWED_MIME_TYPES = setOf(
            "text/plain",
            "text/markdown",
            "text/csv",
            "application/json"
        )
    }
}
