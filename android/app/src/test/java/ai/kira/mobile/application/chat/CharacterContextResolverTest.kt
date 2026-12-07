package ai.kira.mobile.application.chat

import ai.kira.mobile.domain.model.AccountId
import ai.kira.mobile.domain.model.CachedSharedDocument
import ai.kira.mobile.domain.model.CharacterId
import ai.kira.mobile.domain.model.DeviceId
import ai.kira.mobile.domain.model.SharedDocumentConflict
import ai.kira.mobile.domain.model.SharedDocumentKey
import ai.kira.mobile.domain.model.SharedDocumentType
import ai.kira.mobile.domain.repository.CharacterPreferencesRepository
import ai.kira.mobile.domain.repository.SharedDocumentCache
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class CharacterContextResolverTest {
    private val account = AccountId("account-1")
    private val device = DeviceId("device-1")

    @Test
    fun profileAndPreferencesResolveOnlyForRequestedCharacter() {
        val cache = FakeSharedCache().apply {
            write(
                SharedDocumentKey(account, device, CharacterId.KIRA, SharedDocumentType.CHARACTER_PROFILE),
                CachedSharedDocument(3, "kira-profile", false, 30)
            )
            write(
                SharedDocumentKey(account, device, CharacterId.REN, SharedDocumentType.CHARACTER_PROFILE),
                CachedSharedDocument(7, "ren-profile", false, 70)
            )
        }
        val preferences = FakeCharacterPreferences().apply {
            put(account, device, CharacterId.KIRA, "response_style", "kira-style")
            put(account, device, CharacterId.REN, "response_style", "ren-style")
        }
        val resolver = CharacterContextResolver(
            preferences,
            cache,
            SharedCharacterProfileDecoder { characterId, payload ->
                SharedCharacterProfile(
                    displayName = "${payload}-name",
                    shortDescription = null,
                    systemInstruction = "${payload}-instruction"
                )
            }
        )

        val kira = resolver.resolve(account, device, CharacterId.KIRA).systemInstruction
        val ren = resolver.resolve(account, device, CharacterId.REN).systemInstruction

        assertTrue(kira.contains("kira-profile-instruction"))
        assertTrue(kira.contains("kira-style"))
        assertFalse(kira.contains("ren-profile"))
        assertFalse(kira.contains("ren-style"))
        assertTrue(ren.contains("ren-profile-instruction"))
        assertTrue(ren.contains("ren-style"))
        assertFalse(ren.contains("kira-profile"))
        assertFalse(ren.contains("kira-style"))
    }

    @Test
    fun composedProfileContextFitsChatComposerInputContract() {
        val preferences = FakeCharacterPreferences().apply {
            put(account, device, CharacterId.MIKA, "custom_instructions", "x".repeat(10_000))
        }
        val cache = FakeSharedCache().apply {
            write(
                SharedDocumentKey(account, device, CharacterId.MIKA, SharedDocumentType.CHARACTER_PROFILE),
                CachedSharedDocument(1, "profile", false, 1)
            )
        }
        val resolver = CharacterContextResolver(
            preferences,
            cache,
            SharedCharacterProfileDecoder { _, payload ->
                SharedCharacterProfile(null, null, payload)
            }
        )

        val instruction = resolver.resolve(account, device, CharacterId.MIKA).systemInstruction

        assertTrue(instruction.length <= 8_000)
        assertTrue(instruction.contains("User preferences"))
    }

    private class FakeCharacterPreferences : CharacterPreferencesRepository {
        private val values = mutableMapOf<Triple<AccountId, DeviceId, Pair<CharacterId, String>>, String>()
        override fun get(accountId: AccountId, deviceId: DeviceId, characterId: CharacterId, key: String) =
            values[Triple(accountId, deviceId, characterId to key)]

        override fun put(accountId: AccountId, deviceId: DeviceId, characterId: CharacterId, key: String, value: String) {
            values[Triple(accountId, deviceId, characterId to key)] = value
        }
    }

    private class FakeSharedCache : SharedDocumentCache {
        private val documents = mutableMapOf<SharedDocumentKey, CachedSharedDocument>()
        private val conflicts = mutableMapOf<SharedDocumentKey, SharedDocumentConflict>()
        override fun read(key: SharedDocumentKey) = documents[key]
        override fun write(key: SharedDocumentKey, document: CachedSharedDocument): Boolean {
            val current = documents[key]
            if (current != null && document.serverRevision < current.serverRevision) return false
            documents[key] = document
            return true
        }
        override fun readConflict(key: SharedDocumentKey) = conflicts[key]
        override fun writeConflict(key: SharedDocumentKey, conflict: SharedDocumentConflict) {
            conflicts[key] = conflict
        }
        override fun clearConflict(key: SharedDocumentKey) {
            conflicts.remove(key)
        }
        override fun pruneExpired(nowMillis: Long, maxAgeMillis: Long): Int {
            require(nowMillis >= 0L && maxAgeMillis >= 0L)
            val cutoff = (nowMillis - maxAgeMillis).coerceAtLeast(0L)
            val expired = documents.filter { (key, document) ->
                !document.dirty && document.updatedAtMillis < cutoff
            }.keys.toList()
            expired.forEach(documents::remove)
            return expired.size
        }
        override fun clearCleanScope(accountId: AccountId, deviceId: DeviceId): Int {
            val cleanKeys = documents.filter { (key, document) ->
                key.accountId == accountId && key.deviceId == deviceId && !document.dirty
            }.keys.toList()
            cleanKeys.forEach(documents::remove)
            return cleanKeys.size
        }
    }
}
