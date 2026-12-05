package ai.kira.mobile.application.voice

import android.content.Context
import androidx.annotation.WorkerThread
import ai.kira.mobile.domain.model.AccountId
import ai.kira.mobile.domain.model.CharacterId
import ai.kira.mobile.domain.model.DeviceId
import ai.kira.mobile.domain.repository.CharacterPreferencesRepository
import ai.kira.mobile.platform.audio.AndroidTextToSpeechPlayer
import ai.kira.mobile.platform.audio.SpeechPlaybackState
import ai.kira.mobile.platform.rust.RustEngineBridge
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
        val stored = preferences.get(accountId, deviceId, characterId, SETTINGS_KEY)
            ?.split('|')
        if (stored == null || stored.size != 4 || stored[0] !in setOf("0", "1")) {
            return CharacterVoicePreferences()
        }
        return CharacterVoicePreferences(
            autoplay = stored[0] == "1",
            rate = stored[1].toFloatOrNull()?.takeIf { it in MIN_RATE..MAX_RATE } ?: 1.0f,
            pitch = stored[2].toFloatOrNull()?.takeIf { it in MIN_PITCH..MAX_PITCH } ?: 1.0f,
            languageTag = stored[3].takeIf { it in SUPPORTED_LANGUAGES }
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
        val encoded = listOf(
            if (value.autoplay) "1" else "0",
            value.rate.toString(),
            value.pitch.toString(),
            value.languageTag
        ).joinToString("|")
        preferences.put(accountId, deviceId, characterId, SETTINGS_KEY, encoded)
    }

    @WorkerThread
    fun speak(
        accountId: AccountId,
        deviceId: DeviceId,
        characterId: CharacterId,
        text: String
    ) {
        val setting = preferences(accountId, deviceId, characterId)
        val normalized = RustEngineBridge.normalizeTtsText(text)
        player.speak(normalized, setting.languageTag, setting.rate, setting.pitch)
    }

    fun stop() = player.stop()

    fun shutdown() = player.shutdown()

    private companion object {
        const val SETTINGS_KEY = "voice.settings"
        const val MIN_RATE = 0.5f
        const val MAX_RATE = 2.0f
        const val MIN_PITCH = 0.5f
        const val MAX_PITCH = 2.0f
        val SUPPORTED_LANGUAGES = setOf("fa-IR", "en-US")
    }
}
