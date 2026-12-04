package ai.kira.mobile.platform.audio

import android.content.Context
import android.media.AudioAttributes
import android.media.AudioFocusRequest
import android.media.AudioManager
import android.speech.tts.TextToSpeech
import android.speech.tts.UtteranceProgressListener
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import java.util.Locale
import java.util.concurrent.atomic.AtomicLong

sealed interface TtsPlaybackState {
    data object Initializing : TtsPlaybackState
    data object Idle : TtsPlaybackState
    data class Speaking(val utteranceId: String) : TtsPlaybackState
    data class Unavailable(val message: String) : TtsPlaybackState
    data class Failed(val message: String) : TtsPlaybackState
}

/** Android TTS adapter. Playback is always explicitly requested by the user. */
class AndroidTextToSpeechPlayer(context: Context) {
    private val appContext = context.applicationContext
    private val audioManager = appContext.getSystemService(Context.AUDIO_SERVICE) as AudioManager
    private val mutableState = MutableStateFlow<TtsPlaybackState>(TtsPlaybackState.Initializing)
    val state: StateFlow<TtsPlaybackState> = mutableState.asStateFlow()
    private val sequence = AtomicLong()
    private val lock = Any()

    @Volatile private var engine: TextToSpeech? = null
    @Volatile private var initialized = false
    @Volatile private var closed = false
    @Volatile private var activeFocus: AudioFocusRequest? = null

    private val focusListener = AudioManager.OnAudioFocusChangeListener { change ->
        if (change <= AudioManager.AUDIOFOCUS_LOSS_TRANSIENT_CAN_DUCK) stop()
    }

    init {
        try {
            engine = TextToSpeech(appContext) { status -> onInitialized(status) }
        } catch (_: Exception) {
            mutableState.value = TtsPlaybackState.Unavailable("موتور تبدیل متن به گفتار در دسترس نیست.")
        }
    }

    private fun onInitialized(status: Int) {
        if (closed) {
            engine?.shutdown()
            return
        }
        if (status != TextToSpeech.SUCCESS) {
            mutableState.value = TtsPlaybackState.Unavailable("راه‌اندازی موتور گفتار ناموفق بود.")
            return
        }
        val tts = engine ?: return
        val languageStatus = tts.setLanguage(Locale.forLanguageTag(PERSIAN_LOCALE))
        if (languageStatus == TextToSpeech.LANG_MISSING_DATA ||
            languageStatus == TextToSpeech.LANG_NOT_SUPPORTED
        ) {
            mutableState.value = TtsPlaybackState.Unavailable("صدای فارسی روی موتور گفتار دستگاه نصب یا پشتیبانی نمی‌شود.")
            return
        }
        tts.setAudioAttributes(
            AudioAttributes.Builder()
                .setUsage(AudioAttributes.USAGE_MEDIA)
                .setContentType(AudioAttributes.CONTENT_TYPE_SPEECH)
                .build()
        )
        tts.setOnUtteranceProgressListener(object : UtteranceProgressListener() {
            override fun onStart(utteranceId: String) {
                if (!closed) mutableState.value = TtsPlaybackState.Speaking(utteranceId)
            }

            override fun onDone(utteranceId: String) {
                finishUtterance(utteranceId)
            }

            @Deprecated("Deprecated in Android API")
            override fun onError(utteranceId: String) {
                failUtterance(utteranceId)
            }

            override fun onError(utteranceId: String, errorCode: Int) {
                failUtterance(utteranceId)
            }
        })
        initialized = true
        mutableState.value = TtsPlaybackState.Idle
    }

    fun speak(text: String, speechRate: Float, pitch: Float) {
        val normalized = text.trim()
        if (normalized.isEmpty()) return
        if (normalized.length > MAX_TEXT_LENGTH) {
            mutableState.value = TtsPlaybackState.Failed("متن برای خواندن بیش از حد طولانی است.")
            return
        }
        if (closed) return
        val tts = engine
        if (!initialized || tts == null) {
            mutableState.value = TtsPlaybackState.Unavailable("موتور گفتار هنوز آماده نیست.")
            return
        }
        synchronized(lock) {
            stopLocked(tts)
            val focus = AudioFocusRequest.Builder(AudioManager.AUDIOFOCUS_GAIN_TRANSIENT)
                .setAudioAttributes(
                    AudioAttributes.Builder()
                        .setUsage(AudioAttributes.USAGE_MEDIA)
                        .setContentType(AudioAttributes.CONTENT_TYPE_SPEECH)
                        .build()
                )
                .setOnAudioFocusChangeListener(focusListener)
                .build()
            if (audioManager.requestAudioFocus(focus) != AudioManager.AUDIOFOCUS_REQUEST_GRANTED) {
                mutableState.value = TtsPlaybackState.Failed("تمرکز صوتی دستگاه در دسترس نیست.")
                return
            }
            activeFocus = focus
            tts.setSpeechRate(speechRate.coerceIn(MIN_SPEECH_RATE, MAX_SPEECH_RATE))
            tts.setPitch(pitch.coerceIn(MIN_PITCH, MAX_PITCH))
            val utteranceId = "kira-tts-${sequence.incrementAndGet()}"
            val result = tts.speak(normalized, TextToSpeech.QUEUE_FLUSH, null, utteranceId)
            if (result == TextToSpeech.ERROR) {
                releaseFocusLocked()
                mutableState.value = TtsPlaybackState.Failed("پخش گفتار آغاز نشد.")
            } else {
                mutableState.value = TtsPlaybackState.Speaking(utteranceId)
            }
        }
    }

    fun stop() {
        synchronized(lock) {
            engine?.let(::stopLocked) ?: releaseFocusLocked()
        }
        if (!closed && initialized) mutableState.value = TtsPlaybackState.Idle
    }

    private fun stopLocked(tts: TextToSpeech) {
        tts.stop()
        releaseFocusLocked()
    }

    private fun finishUtterance(utteranceId: String) {
        synchronized(lock) {
            val current = mutableState.value as? TtsPlaybackState.Speaking
            if (current?.utteranceId == utteranceId) {
                releaseFocusLocked()
                if (!closed) mutableState.value = TtsPlaybackState.Idle
            }
        }
    }

    private fun failUtterance(utteranceId: String) {
        synchronized(lock) {
            val current = mutableState.value as? TtsPlaybackState.Speaking
            if (current?.utteranceId == utteranceId) {
                releaseFocusLocked()
                if (!closed) mutableState.value = TtsPlaybackState.Failed("پخش گفتار با خطا متوقف شد.")
            }
        }
    }

    private fun releaseFocusLocked() {
        val request = activeFocus ?: return
        activeFocus = null
        runCatching { audioManager.abandonAudioFocusRequest(request) }
    }

    fun close() {
        synchronized(lock) {
            if (closed) return
            closed = true
            engine?.let(::stopLocked)
            engine?.shutdown()
            engine = null
            initialized = false
        }
    }

    private companion object {
        const val PERSIAN_LOCALE = "fa-IR"
        const val MAX_TEXT_LENGTH = 8_000
        const val MIN_SPEECH_RATE = 0.75f
        const val MAX_SPEECH_RATE = 1.5f
        const val MIN_PITCH = 0.8f
        const val MAX_PITCH = 1.2f
    }
}
