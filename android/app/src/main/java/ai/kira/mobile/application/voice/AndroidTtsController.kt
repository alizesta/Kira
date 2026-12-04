package ai.kira.mobile.application.voice

import ai.kira.mobile.domain.model.AccountId
import ai.kira.mobile.domain.model.CharacterId
import ai.kira.mobile.domain.model.DeviceId
import ai.kira.mobile.domain.repository.CharacterPreferencesRepository
import ai.kira.mobile.platform.audio.AndroidTextToSpeechPlayer
import ai.kira.mobile.platform.audio.TtsPlaybackState
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import kotlinx.coroutines.flow.StateFlow

data class TtsVoicePreferences(
    val speechRate: Float = DEFAULT_SPEECH_RATE,
    val pitch: Float = DEFAULT_PITCH
) {
    companion object {
        const val DEFAULT_SPEECH_RATE = 1.0f
        const val DEFAULT_PITCH = 1.0f
    }
}

/** Application-facing TTS use case; preferences are isolated by account/device/character. */
class AndroidTtsController(
    private val player: AndroidTextToSpeechPlayer,
    private val preferences: CharacterPreferencesRepository
) {
    val state: StateFlow<TtsPlaybackState> = player.state

    suspend fun loadPreferences(
        accountId: AccountId,
        deviceId: DeviceId,
        characterId: CharacterId
    ): TtsVoicePreferences = withContext(Dispatchers.IO) {
        val rate = preferences.get(accountId, deviceId, characterId, SPEECH_RATE_KEY)
            ?.toFloatOrNull()?.takeIf { it.isFinite() }
            ?.coerceIn(MIN_SPEECH_RATE, MAX_SPEECH_RATE)
            ?: TtsVoicePreferences.DEFAULT_SPEECH_RATE
        val pitch = preferences.get(accountId, deviceId, characterId, PITCH_KEY)
            ?.toFloatOrNull()?.takeIf { it.isFinite() }
            ?.coerceIn(MIN_PITCH, MAX_PITCH)
            ?: TtsVoicePreferences.DEFAULT_PITCH
        TtsVoicePreferences(rate, pitch)
    }

    suspend fun savePreferences(
        accountId: AccountId,
        deviceId: DeviceId,
        characterId: CharacterId,
        value: TtsVoicePreferences
    ) = withContext(Dispatchers.IO) {
        val rate = value.speechRate.takeIf { it.isFinite() }
            ?.coerceIn(MIN_SPEECH_RATE, MAX_SPEECH_RATE)
            ?: TtsVoicePreferences.DEFAULT_SPEECH_RATE
        val pitch = value.pitch.takeIf { it.isFinite() }
            ?.coerceIn(MIN_PITCH, MAX_PITCH)
            ?: TtsVoicePreferences.DEFAULT_PITCH
        preferences.put(accountId, deviceId, characterId, SPEECH_RATE_KEY, rate.toString())
        preferences.put(accountId, deviceId, characterId, PITCH_KEY, pitch.toString())
    }

    suspend fun speak(
        text: String,
        accountId: AccountId,
        deviceId: DeviceId,
        characterId: CharacterId
    ) {
        val voice = loadPreferences(accountId, deviceId, characterId)
        player.speak(text, voice.speechRate, voice.pitch)
    }

    fun stop() = player.stop()

    fun close() = player.close()

    private companion object {
        const val SPEECH_RATE_KEY = "tts.speech_rate"
        const val PITCH_KEY = "tts.pitch"
        const val MIN_SPEECH_RATE = 0.75f
        const val MAX_SPEECH_RATE = 1.5f
        const val MIN_PITCH = 0.8f
        const val MAX_PITCH = 1.2f
    }
}
