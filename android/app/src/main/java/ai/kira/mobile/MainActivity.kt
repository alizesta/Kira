package ai.kira.mobile

import android.os.Bundle
import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import ai.kira.mobile.ui.KiraApplicationRoot
import ai.kira.mobile.ui.theme.KiraTheme

/** Thin Android entry point: lifecycle and Compose host only. */
class MainActivity : ComponentActivity() {
    override fun onStop() {
        val container = (application as KiraMobileApplication).container
        container.stopVoiceInputIfInitialized()
        container.stopVoiceOutputIfInitialized()
        super.onStop()
    }

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        val container = (application as KiraMobileApplication).container

        setContent {
            KiraTheme {
                KiraApplicationRoot(container = container)
            }
        }
    }
}
