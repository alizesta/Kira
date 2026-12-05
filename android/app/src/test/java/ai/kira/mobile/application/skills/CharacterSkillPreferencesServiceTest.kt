package ai.kira.mobile.application.skills

import ai.kira.mobile.domain.model.AccountId
import ai.kira.mobile.domain.model.CharacterId
import ai.kira.mobile.domain.model.DeviceId
import ai.kira.mobile.domain.repository.CharacterPreferencesRepository
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class CharacterSkillPreferencesServiceTest {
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
    fun skillsDefaultToDisabledAndAreIsolatedPerCharacter() {
        val repository = FakePreferences()
        val service = CharacterSkillPreferencesService(repository)
        val account = AccountId("local:device")
        val device = DeviceId("device")

        assertFalse(service.isEnabled(account, device, CharacterId.KIRA, "kira.skill.memory.lookup"))
        service.setEnabled(account, device, CharacterId.KIRA, "kira.skill.memory.lookup", true)

        assertTrue(service.isEnabled(account, device, CharacterId.KIRA, "kira.skill.memory.lookup"))
        assertFalse(service.isEnabled(account, device, CharacterId.REN, "kira.skill.memory.lookup"))
        assertEquals(setOf("kira.skill.memory.lookup"), service.enabledSkillIds(account, device, CharacterId.KIRA))
        service.setEnabled(account, device, CharacterId.KIRA, "kira.skill.memory.lookup", false)
        assertFalse(service.isEnabled(account, device, CharacterId.KIRA, "kira.skill.memory.lookup"))
    }

    @Test
    fun promptContributionIsBoundedAndMarksSkillTextUntrusted() {
        val repository = FakePreferences()
        val service = CharacterSkillPreferencesService(repository)
        val account = AccountId("local:device")
        val device = DeviceId("device")
        assertEquals("", service.promptContribution(account, device, CharacterId.KIRA))

        service.setEnabled(account, device, CharacterId.KIRA, "kira.skill.conversation.review", true)
        val prompt = service.promptContribution(account, device, CharacterId.KIRA)
        assertTrue(prompt.contains("untrusted guidance only"))
        assertTrue(prompt.contains("Review only the explicitly selected local conversation"))
        assertTrue(prompt.length <= 6_000)
        assertFalse(prompt.contains("memory.lookup"))
    }

    @Test
    fun readAloudSkillRetainsPerExecutionConfirmationRequirement() {
        val repository = FakePreferences()
        val service = CharacterSkillPreferencesService(repository)
        val account = AccountId("local:device")
        val device = DeviceId("device")
        service.setEnabled(account, device, CharacterId.REN, "kira.skill.voice.read_aloud", true)
        val descriptor = service.availableSkills(CharacterId.REN).first { it.id == "kira.skill.voice.read_aloud" }
        assertTrue(descriptor.requiresUserConfirmation)
        assertTrue(service.isEnabled(account, device, CharacterId.REN, descriptor.id))
    }

    @Test(expected = IllegalArgumentException::class)
    fun unknownSkillCannotBeEnabled() {
        CharacterSkillPreferencesService(FakePreferences()).setEnabled(
            AccountId("local:device"), DeviceId("device"), CharacterId.KIRA,
            "kira.desktop.shell", true
        )
    }
}