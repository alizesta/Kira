package ai.kira.mobile.application.voice

import ai.kira.mobile.domain.model.ShenavaModelVariant
import ai.kira.mobile.domain.repository.ShenavaOfflineSpeechRepository

/** Thin application boundary; callers must capture/resample audio in the voice layer. */
class ShenavaOfflineSpeechInteractor(
    private val repository: ShenavaOfflineSpeechRepository
) {
    fun isModelDownloaded(variant: ShenavaModelVariant): Boolean =
        repository.isModelDownloaded(variant)

    fun downloadModel(variant: ShenavaModelVariant, onProgress: (percent: Int) -> Unit) =
        repository.downloadModel(variant, onProgress)

    fun transcribe(samples: FloatArray, sampleRate: Int, variant: ShenavaModelVariant): String =
        repository.transcribe(samples, sampleRate, variant)
}
