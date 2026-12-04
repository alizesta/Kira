package ai.kira.mobile.platform.audio

import android.content.Context
import android.media.AudioAttributes
import android.media.AudioFocusRequest
import android.media.AudioFormat
import android.media.AudioManager
import android.media.AudioRecord
import android.media.MediaRecorder
import java.io.IOException
import java.util.concurrent.atomic.AtomicBoolean

/**
 * Explicit, foreground-owned microphone capture. No files are written and no network
 * client is involved. The caller owns the recording UI and must call stop() on exit.
 */
class AndroidAudioCapture(context: Context) {
    private val appContext = context.applicationContext
    private val audioManager = appContext.getSystemService(Context.AUDIO_SERVICE) as AudioManager
    private val stopRequested = AtomicBoolean(false)

    @Volatile
    private var activeRecorder: AudioRecord? = null

    @Volatile
    private var activeFocusRequest: AudioFocusRequest? = null

    fun prepare() {
        stopRequested.set(false)
    }

    fun capture(onPartialAudio: (samples: FloatArray, elapsedMillis: Long) -> Unit): FloatArray {
        val minBufferBytes = AudioRecord.getMinBufferSize(
            SAMPLE_RATE,
            AudioFormat.CHANNEL_IN_MONO,
            AudioFormat.ENCODING_PCM_16BIT
        )
        if (minBufferBytes <= 0) throw IOException("Android could not configure microphone capture.")

        val focusRequest = AudioFocusRequest.Builder(AudioManager.AUDIOFOCUS_GAIN_TRANSIENT)
            .setAudioAttributes(
                AudioAttributes.Builder()
                    .setUsage(AudioAttributes.USAGE_VOICE_COMMUNICATION)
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

        if (audioManager.requestAudioFocus(focusRequest) != AudioManager.AUDIOFOCUS_REQUEST_GRANTED) {
            throw IOException("Microphone audio focus is unavailable.")
        }
        activeFocusRequest = focusRequest

        val recorder = try {
            AudioRecord(
                MediaRecorder.AudioSource.VOICE_RECOGNITION,
                SAMPLE_RATE,
                AudioFormat.CHANNEL_IN_MONO,
                AudioFormat.ENCODING_PCM_16BIT,
                maxOf(minBufferBytes * 2, READ_BUFFER_SAMPLES * 2)
            )
        } catch (error: Exception) {
            audioManager.abandonAudioFocusRequest(focusRequest)
            activeFocusRequest = null
            throw error
        }
        activeRecorder = recorder
        try {
            if (recorder.state != AudioRecord.STATE_INITIALIZED) {
                throw IOException("Android microphone initialization failed.")
            }
            if (stopRequested.get()) return FloatArray(0)
            recorder.startRecording()
            if (stopRequested.get()) return FloatArray(0)
            val output = FloatArray(MAX_SAMPLES)
            val buffer = ShortArray(READ_BUFFER_SAMPLES)
            var written = 0
            var nextPartialAt = PARTIAL_INTERVAL_SAMPLES

            while (!stopRequested.get() && written < MAX_SAMPLES) {
                val count = recorder.read(buffer, 0, buffer.size, AudioRecord.READ_BLOCKING)
                if (count > 0) {
                    val accepted = minOf(count, MAX_SAMPLES - written)
                    for (index in 0 until accepted) {
                        output[written + index] = buffer[index] / PCM_SCALE
                    }
                    written += accepted
                    if (written >= nextPartialAt) {
                        onPartialAudio(output.copyOf(written), written * 1_000L / SAMPLE_RATE)
                        nextPartialAt += PARTIAL_INTERVAL_SAMPLES
                    }
                } else if (count == AudioRecord.ERROR_DEAD_OBJECT) {
                    if (stopRequested.get()) break
                    throw IOException("Microphone capture was interrupted by Android.")
                } else if (count < 0) {
                    if (stopRequested.get()) break
                    throw IOException("Microphone read failed (code $count).")
                }
            }
            return output.copyOf(written)
        } finally {
            stopRequested.set(true)
            runCatching {
                if (recorder.recordingState == AudioRecord.RECORDSTATE_RECORDING) recorder.stop()
            }
            recorder.release()
            if (activeRecorder === recorder) activeRecorder = null
            audioManager.abandonAudioFocusRequest(focusRequest)
            if (activeFocusRequest === focusRequest) activeFocusRequest = null
        }
    }

    /** Safe from the UI thread; stopping the recorder unblocks a pending blocking read. */
    fun stop() {
        stopRequested.set(true)
        val recorder = activeRecorder
        runCatching {
            if (recorder?.recordingState == AudioRecord.RECORDSTATE_RECORDING) recorder.stop()
        }
    }

    private companion object {
        const val SAMPLE_RATE = 16_000
        const val READ_BUFFER_SAMPLES = 2_048
        const val PARTIAL_INTERVAL_SAMPLES = SAMPLE_RATE * 4
        const val MAX_SAMPLES = SAMPLE_RATE * 120
        const val PCM_SCALE = 32_768.0f
    }
}
