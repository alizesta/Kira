package ai.kira.mobile.application.skills

import ai.kira.mobile.domain.model.AccountId
import ai.kira.mobile.domain.model.CapabilityExecutionResult
import ai.kira.mobile.domain.model.CharacterId
import ai.kira.mobile.domain.model.DeviceId
import ai.kira.mobile.domain.repository.CharacterPreferencesRepository
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class SkillExecutionServiceTest {
    private class FakePreferences : CharacterPreferencesRepository {
        private val values = mutableMapOf<String, String>()
        private fun key(a: AccountId, d: DeviceId, c: CharacterId, k: String) =
            listOf(a.value, d.value, c.value, k).joinToString("|")
        override fun get(accountId: AccountId, deviceId: DeviceId, characterId: CharacterId, key: String) =
            values[key(accountId, deviceId, characterId, key)]
        override fun put(accountId: AccountId, deviceId: DeviceId, characterId: CharacterId, key: String, value: String) {
            values[key(accountId, deviceId, characterId, key)] = value
        }
    }

    @Test
    fun disabledSkillNeverReachesCapabilityGateway() = kotlinx.coroutines.runBlocking {
        val preferences = CharacterSkillPreferencesService(FakePreferences())
        var dispatched = false
        val service = SkillExecutionService(preferences) { _, _, _, _, _, _ ->
            dispatched = true
            CapabilityExecutionResult("kira.android.chat.history", true, """{"messages":[]}""")
        }

        val result = service.execute(
            "kira.skill.conversation.review",
            AccountId("local:device"), DeviceId("device"), CharacterId.KIRA,
            """{"conversation_id":"conversation-1","limit":10}"""
        )

        assertFalse(result.success)
        assertEquals("SKILL_DISABLED", result.safeErrorCode)
        assertFalse(dispatched)
    }

    @Test
    fun explicitDeviceOutputSkillIsNotInstalledInInitialReadOnlySubset() = kotlinx.coroutines.runBlocking {
        val preferences = CharacterSkillPreferencesService(FakePreferences())
        var dispatched = false
        val service = SkillExecutionService(preferences) { _, _, _, _, _, _ ->
            dispatched = true
            CapabilityExecutionResult("kira.android.voice.speak", true)
        }

        val result = service.execute(
            "kira.skill.voice.read_aloud",
            AccountId("local:device"), DeviceId("device"), CharacterId.KIRA,
            """{"text":"Hello"}"""
        )

        assertFalse(result.success)
        assertEquals("UNKNOWN_SKILL", result.safeErrorCode)
        assertFalse(dispatched)
    }

    @Test
    fun desktopSkillIsRejectedBeforeDispatch() = kotlinx.coroutines.runBlocking {
        val preferences = CharacterSkillPreferencesService(FakePreferences())
        var dispatched = false
        val service = SkillExecutionService(preferences) { _, _, _, _, _, _ ->
            dispatched = true
            CapabilityExecutionResult("kira.android.chat.history", true)
        }

        val result = service.execute(
            "kira.desktop.shell",
            AccountId("local:device"), DeviceId("device"), CharacterId.KIRA, "{}"
        )

        assertFalse(result.success)
        assertEquals("UNSUPPORTED_DESKTOP_SKILL", result.safeErrorCode)
        assertFalse(dispatched)
    }

    @Test
    fun characterEnablementDoesNotLeakAcrossCharacters() = kotlinx.coroutines.runBlocking {
        val repository = FakePreferences()
        val preferences = CharacterSkillPreferencesService(repository)
        val account = AccountId("local:device")
        val device = DeviceId("device")
        preferences.setEnabled(account, device, CharacterId.KIRA, "kira.skill.memory.lookup", true)
        val service = SkillExecutionService(preferences) { id, _, _, _, _, _ ->
            CapabilityExecutionResult(id, true, """{"memories":[]}""")
        }

        val kira = service.execute(
            "kira.skill.memory.lookup", account, device, CharacterId.KIRA,
            """{"session_id":"session-1","limit":10}"""
        )
        val ren = service.execute(
            "kira.skill.memory.lookup", account, device, CharacterId.REN,
            """{"session_id":"session-1","limit":10}"""
        )

        assertTrue(kira.success)
        assertEquals("SKILL_DISABLED", ren.safeErrorCode)
    }
}