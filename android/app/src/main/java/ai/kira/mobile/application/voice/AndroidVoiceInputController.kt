package ai.kira.mobile.application.voice

import android.content.Context
import ai.kira.mobile.domain.model.ShenavaModelVariant
import ai.kira.mobile.domain.repository.ShenavaOfflineSpeechRepository
import ai.kira.mobile.platform.audio.AndroidAudioCapture
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.cancel
import kotlinx.coroutines.cancelAndJoin
import kotlinx.coroutines.asCoroutineDispatcher
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import java.util.concurrent.Executors
import java.util.concurrent.atomic.AtomicBoolean

sealed interface VoiceInputState {
    data object Idle : VoiceInputState
    data class Downloading(val progress: Int) : VoiceInputState
    data class Recording(val partialTranscript: String = "", val elapsedMillis: Long = 0L) : VoiceInputState
    data class Processing(val partialTranscript: String) : VoiceInputState
    data class Ready(val transcript: String) : VoiceInputState
    data class Failed(val message: String) : VoiceInputState
}

/** Coordinates explicit capture, bounded partial decoding and final edit-before-send transcription. */
class AndroidVoiceInputController(
    context: Context,
    private val speech: ShenavaOfflineSpeechRepository
) {
    private val capture = AndroidAudioCapture(context)
    private val worker = Executors.newSingleThreadExecutor { runnable ->
        Thread(runnable, "kira-voice-capture").apply { isDaemon = true }
    }.asCoroutineDispatcher()
    private val scope = CoroutineScope(SupervisorJob() + worker)
    private val mutableState = MutableStateFlow<VoiceInputState>(VoiceInputState.Idle)
    val state: StateFlow<VoiceInputState> = mutableState.asStateFlow()

    @Volatile private var captureJob: Job? = null
    @Volatile private var downloadJob: Job? = null
    @Volatile private var partialDecodeJob: Job? = null
    private val partialDecodeActive = AtomicBoolean(false)
    @Volatile private var disposed = false

    fun isModelDownloaded(): Boolean = speech.isModelDownloaded(ShenavaModelVariant.KOOCHIK_INT8)

    fun downloadModel() {
        if (disposed || downloadJob?.isActive == true || captureJob?.isActive == true) return
        downloadJob = scope.launch {
            mutableState.value = VoiceInputState.Downloading(0)
            try {
                withContext(Dispatchers.IO) {
                    speech.downloadModel(ShenavaModelVariant.KOOCHIK_INT8) { progress ->
                        mutableState.value = VoiceInputState.Downloading(progress.coerceIn(0, 100))
                    }
                }
                mutableState.value = VoiceInputState.Idle
            } catch (error: CancellationException) {
                throw error
            } catch (_: Exception) {
                mutableState.value = VoiceInputState.Failed("دانلود مدل شنوا ناموفق بود؛ اتصال و فضای خالی را بررسی کن.")
            }
        }
    }

    fun start() {
        if (disposed || captureJob?.isActive == true || downloadJob?.isActive == true) return
        if (!isModelDownloaded()) {
            mutableState.value = VoiceInputState.Failed("ابتدا مدل آفلاین شنوا را دانلود کن.")
            return
        }
        capture.prepare()
        mutableState.value = VoiceInputState.Recording()
        captureJob = scope.launch {
            try {
                val samples = capture.capture { snapshot, elapsedMillis ->
                    val current = mutableState.value as? VoiceInputState.Recording ?: return@capture
                    if (partialDecodeActive.compareAndSet(false, true)) {
                        partialDecodeJob = scope.launch(Dispatchers.Default) {
                            try {
                                val partial = speech.transcribe(
                                    snapshot,
                                    SAMPLE_RATE,
                                    ShenavaModelVariant.KOOCHIK_INT8
                                )
                                val latest = mutableState.value as? VoiceInputState.Recording
                                if (latest != null) {
                                    mutableState.value = VoiceInputState.Recording(
                                        partial,
                                        maxOf(latest.elapsedMillis, elapsedMillis)
                                    )
                                }
                            } catch (_: Exception) {
                                // Partial decoding is best-effort; final decoding remains authoritative.
                            } finally {
                                partialDecodeActive.set(false)
                            }
                        }
                    } else if (current.elapsedMillis < elapsedMillis) {
                        mutableState.value = current.copy(elapsedMillis = elapsedMillis)
                    }
                }
                if (samples.isEmpty()) {
                    mutableState.value = VoiceInputState.Failed("ضبط صدا پیش از دریافت نمونه متوقف شد.")
                    return@launch
                }
                partialDecodeJob?.cancelAndJoin()
                partialDecodeJob = null
                partialDecodeActive.set(false)
                val partial = (mutableState.value as? VoiceInputState.Recording)?.partialTranscript.orEmpty()
                mutableState.value = VoiceInputState.Processing(partial)
                val transcript = withContext(Dispatchers.Default) {
                    speech.transcribe(samples, SAMPLE_RATE, ShenavaModelVariant.KOOCHIK_INT8).trim()
                }
                mutableState.value = if (transcript.isBlank()) {
                    VoiceInputState.Failed("متنی از صدای ضبط‌شده تشخیص داده نشد.")
                } else {
                    VoiceInputState.Ready(transcript)
                }
            } catch (error: CancellationException) {
                throw error
            } catch (_: Exception) {
                mutableState.value = VoiceInputState.Failed("ضبط یا تشخیص گفتار ناموفق بود.")
            } finally {
                capture.stop()
                captureJob = null
            }
        }
    }

    /** Cancels microphone/model work and discards all in-memory audio without final transcription. */
    suspend fun cancelAndDiscard() {
        capture.stop()
        speech.cancelDownload()
        val activeCapture = captureJob
        val activeDownload = downloadJob
        activeCapture?.cancel()
        activeDownload?.cancel()
        speech.cancelDownload()
        activeCapture?.cancelAndJoin()
        activeDownload?.cancelAndJoin()
        partialDecodeJob?.cancelAndJoin()
        captureJob = null
        downloadJob = null
        partialDecodeJob = null
        partialDecodeActive.set(false)
        mutableState.value = VoiceInputState.Idle
    }

    /** Ends recording; the captured audio is decoded and returned for editing, never auto-sent. */
    fun stop() {
        capture.stop()
    }

    fun permissionDenied() {
        mutableState.value = VoiceInputState.Failed("برای ورود صوتی، اجازهٔ میکروفون لازم است.")
    }

    fun clear() {
        if (mutableState.value !is VoiceInputState.Recording &&
            mutableState.value !is VoiceInputState.Processing &&
            mutableState.value !is VoiceInputState.Downloading
        ) {
            mutableState.value = VoiceInputState.Idle
        }
    }

    fun dispose() {
        if (disposed) return
        disposed = true
        capture.stop()
        scope.cancel()
        speech.cancelDownload()
        worker.close()
    }

    private companion object {
        const val SAMPLE_RATE = 16_000
    }
}
