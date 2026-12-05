package ai.kira.mobile

import android.app.Application
import ai.kira.mobile.application.KiraContainer

/** Owns the single process-scoped Android composition root. */
class KiraMobileApplication : Application() {
    private val containerDelegate = lazy(LazyThreadSafetyMode.SYNCHRONIZED) {
        KiraContainer(applicationContext)
    }
    val container: KiraContainer get() = containerDelegate.value

    override fun onTerminate() {
        if (containerDelegate.isInitialized()) {
            container.shutdownVoiceInputIfInitialized()
            container.shutdownVoiceOutputIfInitialized()
        }
        super.onTerminate()
    }
}
