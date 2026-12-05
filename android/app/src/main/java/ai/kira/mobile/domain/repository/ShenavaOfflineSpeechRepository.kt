package ai.kira.mobile.domain.repository

import ai.kira.mobile.domain.model.ShenavaModelVariant

/** Local model management and offline-only inference. Audio capture belongs to the voice UX layer. */
interface ShenavaOfflineSpeechRepository {
    fun isModelDownloaded(variant: ShenavaModelVariant): Boolean
    fun downloadModel(variant: ShenavaModelVariant, onProgress: (percent: Int) -> Unit)
    fun cancelDownload() = Unit

    /** Accepts normalized mono PCM float samples at 16 kHz; performs no network access. */
    fun transcribe(samples: FloatArray, sampleRate: Int, variant: ShenavaModelVariant): String
}
