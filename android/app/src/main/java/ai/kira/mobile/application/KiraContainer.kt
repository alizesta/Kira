package ai.kira.mobile.application

import android.content.Context

/**
 * Single dependency-composition root for the Android process.
 *
 * Feature repositories and interactors are added here by their owning implementation
 * tasks. UI code receives this container and never constructs infrastructure itself.
 */
class KiraContainer(context: Context) {
    val appContext: Context = context.applicationContext
}
