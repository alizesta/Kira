package ai.kira.mobile.application.routing

import ai.kira.mobile.domain.model.AccountId
import ai.kira.mobile.domain.model.CharacterId
import ai.kira.mobile.domain.model.ConversationId
import ai.kira.mobile.domain.model.DeviceId
import ai.kira.mobile.domain.model.ModelEvent
import ai.kira.mobile.domain.model.ModelMessage
import ai.kira.mobile.domain.model.ModelMessageRole
import ai.kira.mobile.domain.model.ModelRequest
import ai.kira.mobile.domain.model.ProviderCatalog
import ai.kira.mobile.domain.model.ProviderRoute
import ai.kira.mobile.domain.model.SessionId
import ai.kira.mobile.domain.repository.ProviderRepository
import ai.kira.mobile.domain.repository.ProviderTransport
import kotlinx.coroutines.flow.collect
import kotlinx.coroutines.flow.flow
import kotlinx.coroutines.runBlocking
import org.junit.Assert.assertEquals
import org.junit.Assert.assertThrows
import org.junit.Test

class RoutedModelGatewayBoundaryTest {
    @Test
    fun rejectsCoreAccountScopeBeforeProviderRouteLookup() = runBlocking {
        val device = DeviceId("install-1")
        val repository = FakeProviderRepository(emptyList())
        val transport = CountingTransport()
        val gateway = RoutedModelGateway(repository, transport)

        assertThrows(SecurityException::class.java) {
            runBlocking {
                gateway.stream(request(AccountId("remote-account-1"), device)).collect { }
            }
        }

        assertEquals(0, repository.routeReads)
        assertEquals(0, repository.keyReads)
        assertEquals(0, transport.calls)
    }

    @Test
    fun rejectsAnotherInstallRouteBeforeKeyReadOrNetworkCall() = runBlocking {
        val currentDevice = DeviceId("install-1")
        val currentAccount = AccountId("local:install-1")
        val otherDevice = DeviceId("install-2")
        val otherAccount = AccountId("local:install-2")
        val provider = ProviderCatalog.get("gemini")
        val foreignRoute = ProviderRoute(
            otherAccount,
            otherDevice,
            provider.id,
            "gemini-2.5-flash",
            provider.baseUrl,
            enabled = true,
            priority = 0,
            hasKey = true,
            supportsChat = true,
            verifiedFree = true
        )
        val repository = FakeProviderRepository(listOf(foreignRoute))
        val transport = CountingTransport()
        val gateway = RoutedModelGateway(repository, transport)

        assertThrows(SecurityException::class.java) {
            runBlocking {
                gateway.stream(request(currentAccount, currentDevice)).collect { }
            }
        }

        assertEquals(1, repository.routeReads)
        assertEquals(0, repository.keyReads)
        assertEquals(0, transport.calls)
    }

    private fun request(accountId: AccountId, deviceId: DeviceId) = ModelRequest(
        requestId = "boundary-test",
        accountId = accountId,
        deviceId = deviceId,
        characterId = CharacterId.KIRA,
        conversationId = ConversationId("conversation-1"),
        sessionId = SessionId("session-1"),
        systemInstruction = "You are Kira.",
        history = listOf(ModelMessage(ModelMessageRole.USER, "Hello"))
    )

    private class FakeProviderRepository(
        private val configuredRoutes: List<ProviderRoute>
    ) : ProviderRepository {
        var routeReads = 0
        var keyReads = 0

        override fun routes(accountId: AccountId, deviceId: DeviceId): List<ProviderRoute> {
            routeReads++
            return configuredRoutes
        }

        override fun apiKey(accountId: AccountId, deviceId: DeviceId, providerId: String): String {
            keyReads++
            return "should-not-be-read"
        }

        override fun cachedModels(accountId: AccountId, deviceId: DeviceId, providerId: String) = emptyList<String>()
        override fun cacheModels(accountId: AccountId, deviceId: DeviceId, providerId: String, modelIds: List<String>) = Unit
        override fun saveRoute(accountId: AccountId, deviceId: DeviceId, providerId: String, modelId: String, apiKey: String?) = Unit
        override fun setEnabled(accountId: AccountId, deviceId: DeviceId, providerId: String, enabled: Boolean) = Unit
        override fun move(accountId: AccountId, deviceId: DeviceId, providerId: String, delta: Int) = Unit
    }

    private class CountingTransport : ProviderTransport {
        var calls = 0
        override fun stream(route: ProviderRoute, apiKey: String, request: ModelRequest) = flow {
            calls++
            emit(ModelEvent.Completed(route.providerId, route.modelId))
        }
    }
}
