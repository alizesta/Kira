package ai.kira.mobile.application.sync

import ai.kira.mobile.domain.model.AccountId
import ai.kira.mobile.domain.model.CharacterId
import ai.kira.mobile.domain.model.DeviceId
import ai.kira.mobile.domain.model.RevisionedPayload
import ai.kira.mobile.domain.model.SharedDocumentKey
import ai.kira.mobile.domain.model.SharedDocumentType
import org.junit.Assert.assertEquals
import org.junit.Test

class CoreRevisionedDataSourceAdapterTest {
    @Test
    fun routesMemoryAndProfileDocumentsToTheirMatchingCoreEndpoints() {
        val api = FakeApi()
        val adapter = CoreRevisionedDataSourceAdapter(api)
        val memoryKey = key(SharedDocumentType.MEMORY)
        val profileKey = key(SharedDocumentType.CHARACTER_PROFILE)

        assertEquals("memory", adapter.fetch(memoryKey).payload)
        assertEquals("profile", adapter.fetch(profileKey).payload)
        adapter.update(memoryKey, 3, "memory-update")
        adapter.update(profileKey, 7, "profile-update")

        assertEquals(listOf("GET_MEMORY:mika", "GET_PROFILE:mika", "PUT_MEMORY:mika:3", "PUT_PROFILE:mika:7"), api.calls)
    }

    private fun key(type: SharedDocumentType) = SharedDocumentKey(
        AccountId("account-1"), DeviceId("device-1"), CharacterId.MIKA, type
    )

    private class FakeApi : CoreRevisionedApi {
        override fun authenticatedAccountId() = "account-1"
        val calls = mutableListOf<String>()
        override fun getMemory(characterId: String): RevisionedPayload {
            calls += "GET_MEMORY:$characterId"
            return RevisionedPayload(1, "memory", 1)
        }
        override fun putMemory(characterId: String, expectedRevision: Long, payload: String): RevisionedPayload {
            calls += "PUT_MEMORY:$characterId:$expectedRevision"
            return RevisionedPayload(expectedRevision + 1, payload, 2)
        }
        override fun getCharacterProfile(characterId: String): RevisionedPayload {
            calls += "GET_PROFILE:$characterId"
            return RevisionedPayload(1, "profile", 1)
        }
        override fun putCharacterProfile(characterId: String, expectedRevision: Long, payload: String): RevisionedPayload {
            calls += "PUT_PROFILE:$characterId:$expectedRevision"
            return RevisionedPayload(expectedRevision + 1, payload, 2)
        }
    }
}
