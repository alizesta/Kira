package ai.kira.mobile.ui

import android.graphics.BitmapFactory
import androidx.compose.foundation.Image
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.runtime.Composable
import androidx.compose.runtime.produceState
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.unit.dp
import ai.kira.mobile.platform.screen.ScreenContextFrame
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext

@Composable
internal fun ScreenContextFramePreview(
    frame: ScreenContextFrame,
    modifier: Modifier = Modifier
) {
    val preview = produceState<androidx.compose.ui.graphics.ImageBitmap?>(
        initialValue = null,
        key1 = frame.capturedAtMillis
    ) {
        value = withContext(Dispatchers.IO) {
            BitmapFactory.decodeByteArray(frame.jpegBytes, 0, frame.jpegBytes.size)?.asImageBitmap()
        }
    }
    preview.value?.let { bitmap ->
        Image(
            bitmap = bitmap,
            contentDescription = "پیش‌نمایش فریم انتخاب‌شده از صفحه",
            modifier = modifier.fillMaxWidth().heightIn(max = 280.dp),
            contentScale = ContentScale.Fit
        )
    }
}
