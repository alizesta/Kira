package ai.kira.mobile.platform.audio

import android.content.Context
import android.media.AudioAttributes
import android.media.AudioFocusRequest
import android.media.AudioManager
import android.os.Bundle
import android.speech.tts.TextToSpeech
import android.speech.tts.UtteranceProgressListener
import ai.kira.mobile.platform.rust.RustEngineBridge
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.cancel
import kotlinx.coroutines.currentCoroutineContext
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import java.util.Locale
import java.util.UUID

sealed interface SpeechPlaybackState {
    data object Initializing : SpeechPlaybackState
    data object Idle : SpeechPlaybackState
    data object Playing : SpeechPlaybackState
    data class Failed(val message: String) : SpeechPlaybackState
}

/** Android system TTS output. Playback is local to the device and never auto-starts. */
class AndroidTextToSpeechPlayer(context: Context) {
    private val appContext = context.applicationContext
    private val audioManager = appContext.getSystemService(Context.AUDIO_SERVICE) as AudioManager
    private val mutableState = MutableStateFlow<SpeechPlaybackState>(SpeechPlaybackState.Initializing)
    val state: StateFlow<SpeechPlaybackState> = mutableState.asStateFlow()

    @Volatile private var initialized = false
    @Volatile private var disposed = false
    @Volatile private var activeUtteranceId: String? = null
    private var focusRequest: AudioFocusRequest? = null
    private val normalizationScope = CoroutineScope(SupervisorJob() + Dispatchers.Main.immediate)
    private var normalizationJob: Job? = null

    private val engine = TextToSpeech(appContext) { status ->
        initialized = status == TextToSpeech.SUCCESS && !disposed
        mutableState.value = if (initialized) SpeechPlaybackState.Idle
        else SpeechPlaybackState.Failed("موتور تبدیل متن به گفتار دستگاه آماده نیست.")
    }

    init {
        engine.setOnUtteranceProgressListener(object : UtteranceProgressListener() {
            override fun onStart(utteranceId: String) {
                if (activeUtteranceId == utteranceId && !disposed) {
                    mutableState.value = SpeechPlaybackState.Playing
                }
            }

            override fun onDone(utteranceId: String) {
                finishUtterance(utteranceId, null)
            }

            @Deprecated("Deprecated by Android; retained for older engine callbacks.")
            override fun onError(utteranceId: String) {
                finishUtterance(utteranceId, "پخش گفتار با خطا متوقف شد.")
            }

            override fun onError(utteranceId: String, errorCode: Int) {
                finishUtterance(utteranceId, "پخش گفتار با خطا متوقف شد (کد $errorCode).")
            }
        })
    }

    @Synchronized
    fun speak(text: String, languageTag: String, rate: Float, pitch: Float) {
        if (disposed) return
        if (text.isBlank() || text.length > MAX_TEXT_LENGTH ||
            rate !in MIN_RATE..MAX_RATE || pitch !in MIN_PITCH..MAX_PITCH
        ) {
            mutableState.value = SpeechPlaybackState.Failed("متن یا تنظیمات گفتار معتبر نیست.")
            return
        }
        if (!initialized) {
            mutableState.value = SpeechPlaybackState.Failed("موتور گفتار هنوز آماده نشده است.")
            return
        }
        normalizationJob?.cancel()
        stopInternal()
        normalizationJob = normalizationScope.launch {
            val currentJob = currentCoroutineContext()[Job]
            try {
                val normalized = withContext(Dispatchers.IO) {
                    RustEngineBridge.normalizeTtsText(text)
                }
                if (normalized.isBlank() || normalized.length > MAX_TEXT_LENGTH) {
                    throw IllegalStateException("Rust TTS normalization returned an invalid result.")
                }
                synchronized(this@AndroidTextToSpeechPlayer) {
                    if (disposed || normalizationJob !== currentJob) return@synchronized
                    normalizationJob = null
                    speakNormalized(normalized, languageTag, rate, pitch)
                }
            } catch (error: CancellationException) {
                throw error
            } catch (_: LinkageError) {
                synchronized(this@AndroidTextToSpeechPlayer) {
                    if (!disposed && normalizationJob === currentJob) {
                        normalizationJob = null
                        mutableState.value = SpeechPlaybackState.Failed("موتور بومی پردازش گفتار در دسترس نیست.")
                    }
                }
            } catch (_: Exception) {
                synchronized(this@AndroidTextToSpeechPlayer) {
                    if (!disposed && normalizationJob === currentJob) {
                        normalizationJob = null
                        mutableState.value = SpeechPlaybackState.Failed("آماده‌سازی متن گفتار ناموفق بود.")
                    }
                }
            }
        }
    }

    private fun speakNormalized(text: String, languageTag: String, rate: Float, pitch: Float) {
        try {
            val locale = Locale.forLanguageTag(languageTag)
            val availability = engine.isLanguageAvailable(locale)
            if (availability < TextToSpeech.LANG_AVAILABLE) {
                mutableState.value = SpeechPlaybackState.Failed("صدای زبان انتخاب‌شده روی این دستگاه نصب نیست.")
                return
            }
            if (engine.setLanguage(locale) < TextToSpeech.LANG_AVAILABLE) {
                mutableState.value = SpeechPlaybackState.Failed("تنظیم زبان گفتار روی این دستگاه ممکن نشد.")
                return
            }

            engine.setSpeechRate(rate)
            engine.setPitch(pitch)
            val request = AudioFocusRequest.Builder(AudioManager.AUDIOFOCUS_GAIN_TRANSIENT_MAY_DUCK)
                .setAudioAttributes(
                    AudioAttributes.Builder()
                        .setUsage(AudioAttributes.USAGE_ASSISTANCE_ACCESSIBILITY)
                        .setContentType(AudioAttributes.CONTENT_TYPE_SPEECH)
                        .build()
                )
                .setOnAudioFocusChangeListener { change ->
                    if (change == AudioManager.AUDIOFOCUS_LOSS ||
                        change == AudioManager.AUDIOFOCUS_LOSS_TRANSIENT ||
                        change == AudioManager.AUDIOFOCUS_LOSS_TRANSIENT_CAN_DUCK
                    ) {
                        stop()
                    }
                }
                .build()
            if (audioManager.requestAudioFocus(request) != AudioManager.AUDIOFOCUS_REQUEST_GRANTED) {
                mutableState.value = SpeechPlaybackState.Failed("خروجی صوتی در حال حاضر در دسترس نیست.")
                return
            }
            focusRequest = request
            val utteranceId = UUID.randomUUID().toString()
            activeUtteranceId = utteranceId
            val result = engine.speak(text, TextToSpeech.QUEUE_FLUSH, Bundle(), utteranceId)
            if (result == TextToSpeech.ERROR) {
                finishUtterance(utteranceId, "شروع پخش گفتار ناموفق بود.")
            }
        } catch (_: Exception) {
            stopInternal()
            mutableState.value = SpeechPlaybackState.Failed("موتور گفتار نتوانست این متن را پخش کند.")
        }
    }

    @Synchronized
    fun stop() {
        if (disposed) return
        normalizationJob?.cancel()
        normalizationJob = null
        stopInternal()
    }

    @Synchronized
    fun shutdown() {
        if (disposed) return
        normalizationJob?.cancel()
        normalizationJob = null
        normalizationScope.cancel()
        stopInternal()
        disposed = true
        initialized = false
        engine.shutdown()
        mutableState.value = SpeechPlaybackState.Idle
    }

    @Synchronized
    private fun stopInternal() {
        activeUtteranceId = null
        runCatching { engine.stop() }
        releaseAudioFocus()
        if (!disposed) mutableState.value = SpeechPlaybackState.Idle
    }

    @Synchronized
    private fun finishUtterance(utteranceId: String, failure: String?) {
        if (activeUtteranceId != utteranceId) return
        activeUtteranceId = null
        releaseAudioFocus()
        if (!disposed) {
            mutableState.value = failure?.let { SpeechPlaybackState.Failed(it) } ?: SpeechPlaybackState.Idle
        }
    }

    private fun releaseAudioFocus() {
        focusRequest?.let { request -> runCatching { audioManager.abandonAudioFocusRequest(request) } }
        focusRequest = null
    }

    private companion object {
        const val MAX_TEXT_LENGTH = 20_000
        const val MIN_RATE = 0.5f
        const val MAX_RATE = 2.0f
        const val MIN_PITCH = 0.5f
        const val MAX_PITCH = 2.0f
    }
}
