package ai.kira.mobile.application.voice

import android.content.Context
import ai.kira.mobile.domain.model.AccountId
import ai.kira.mobile.domain.model.CharacterId
import ai.kira.mobile.domain.model.DeviceId
import ai.kira.mobile.domain.repository.CharacterPreferencesRepository
import ai.kira.mobile.platform.audio.AndroidTextToSpeechPlayer
import ai.kira.mobile.platform.audio.SpeechPlaybackState
import kotlinx.coroutines.flow.StateFlow

data class CharacterVoicePreferences(
    val autoplay: Boolean = false,
    val rate: Float = 1.0f,
    val pitch: Float = 1.0f,
    val languageTag: String = DEFAULT_LANGUAGE
) {
    companion object {
        const val DEFAULT_LANGUAGE = "fa-IR"
    }
}

/** Character-scoped preference adapter and explicit speech output coordinator. */
class AndroidVoiceOutputController(
    context: Context,
    private val preferences: CharacterPreferencesRepository
) {
    private val player = AndroidTextToSpeechPlayer(context)
    val state: StateFlow<SpeechPlaybackState> = player.state

    fun preferences(accountId: AccountId, deviceId: DeviceId, characterId: CharacterId): CharacterVoicePreferences {
        fun read(key: String): String? = preferences.get(accountId, deviceId, characterId, key)
        return CharacterVoicePreferences(
            autoplay = read(AUTOPLAY_KEY)?.toBooleanStrictOrNull() ?: false,
            rate = read(RATE_KEY)?.toFloatOrNull()?.coerceIn(MIN_RATE, MAX_RATE) ?: 1.0f,
            pitch = read(PITCH_KEY)?.toFloatOrNull()?.coerceIn(MIN_PITCH, MAX_PITCH) ?: 1.0f,
            languageTag = read(LANGUAGE_KEY)?.takeIf { it in SUPPORTED_LANGUAGES }
                ?: CharacterVoicePreferences.DEFAULT_LANGUAGE
        )
    }

    fun updatePreferences(
        accountId: AccountId,
        deviceId: DeviceId,
        characterId: CharacterId,
        value: CharacterVoicePreferences
    ) {
        require(value.rate in MIN_RATE..MAX_RATE && value.pitch in MIN_PITCH..MAX_PITCH)
        require(value.languageTag in SUPPORTED_LANGUAGES)
        preferences.put(accountId, deviceId, characterId, AUTOPLAY_KEY, value.autoplay.toString())
        preferences.put(accountId, deviceId, characterId, RATE_KEY, value.rate.toString())
        preferences.put(accountId, deviceId, characterId, PITCH_KEY, value.pitch.toString())
        preferences.put(accountId, deviceId, characterId, LANGUAGE_KEY, value.languageTag)
    }

    fun speak(
        accountId: AccountId,
        deviceId: DeviceId,
        characterId: CharacterId,
        text: String
    ) {
        val setting = preferences(accountId, deviceId, characterId)
        player.speak(text, setting.languageTag, setting.rate, setting.pitch)
    }

    fun stop() = player.stop()

    fun shutdown() = player.shutdown()

    private companion object {
        const val AUTOPLAY_KEY = "voice.autoplay"
        const val RATE_KEY = "voice.rate"
        const val PITCH_KEY = "voice.pitch"
        const val LANGUAGE_KEY = "voice.language"
        const val MIN_RATE = 0.5f
        const val MAX_RATE = 2.0f
        const val MIN_PITCH = 0.5f
        const val MAX_PITCH = 2.0f
        val SUPPORTED_LANGUAGES = setOf("fa-IR", "en-US")
    }
}
