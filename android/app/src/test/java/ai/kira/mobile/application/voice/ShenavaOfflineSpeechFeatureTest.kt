package ai.kira.mobile.application.voice

import ai.kira.mobile.domain.model.ShenavaModelVariant
import ai.kira.mobile.domain.repository.ShenavaOfflineSpeechRepository
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class ShenavaOfflineSpeechFeatureTest {
    @Test
    fun delegatesModelStateDownloadProgressAndOfflineInference() {
        val repository = FakeRepository()
        val feature = ShenavaOfflineSpeechInteractor(repository)
        var progress = -1

        assertFalse(feature.isModelDownloaded(ShenavaModelVariant.KOOCHIK_INT8))
        feature.downloadModel(ShenavaModelVariant.KOOCHIK_INT8) { progress = it }
        assertTrue(feature.isModelDownloaded(ShenavaModelVariant.KOOCHIK_INT8))
        assertEquals(100, progress)
        assertEquals("سلام", feature.transcribe(floatArrayOf(0.0f, 0.1f), 16_000, ShenavaModelVariant.KOOCHIK_INT8))
        assertEquals(16_000, repository.lastSampleRate)
    }

    private class FakeRepository : ShenavaOfflineSpeechRepository {
        private var downloaded = false
        var lastSampleRate: Int? = null
        override fun isModelDownloaded(variant: ShenavaModelVariant) = downloaded
        override fun downloadModel(variant: ShenavaModelVariant, onProgress: (Int) -> Unit) {
            downloaded = true
            onProgress(100)
        }
        override fun transcribe(samples: FloatArray, sampleRate: Int, variant: ShenavaModelVariant): String {
            check(downloaded)
            lastSampleRate = sampleRate
            return "سلام"
        }
    }
}
