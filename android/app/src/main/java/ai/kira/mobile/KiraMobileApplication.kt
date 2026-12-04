package ai.kira.mobile

import android.app.Application
import ai.kira.mobile.application.KiraContainer

/** Owns the single process-scoped Android composition root. */
class KiraMobileApplication : Application() {
    val container: KiraContainer by lazy(LazyThreadSafetyMode.SYNCHRONIZED) {
        KiraContainer(applicationContext)
    }

    override fun onTerminate() {
        if (this::container.isInitialized) container.shutdownVoiceOutputIfInitialized()
        super.onTerminate()
    }
}
