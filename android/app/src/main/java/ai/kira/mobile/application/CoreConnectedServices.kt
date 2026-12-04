package ai.kira.mobile.application

import android.content.Context
import ai.kira.mobile.application.chat.ConnectedCoreChatInteractor
import ai.kira.mobile.data.local.AndroidKeyStoreCoreSessionStore
import ai.kira.mobile.data.remote.HttpCoreChatRepository
import ai.kira.mobile.data.remote.HttpCoreProviderConfigurationRepository
import ai.kira.mobile.data.remote.OkHttpCoreJsonTransport
import ai.kira.mobile.domain.repository.CoreChatRepository
import ai.kira.mobile.domain.repository.CoreProviderConfigurationRepository
import ai.kira.mobile.domain.repository.LocalIdentityRepository

/** Single reusable connected-mode service bundle. Core URL is injected by trusted app configuration. */
class CoreConnectedServices(
    context: Context,
    baseUrl: String,
    identity: LocalIdentityRepository
) {
    private val sessionStore = AndroidKeyStoreCoreSessionStore(context.applicationContext)
    private val transport = OkHttpCoreJsonTransport(baseUrl, sessionStore::accessToken)

    val chatRepository: CoreChatRepository = HttpCoreChatRepository(transport)
    val chat: ConnectedCoreChatInteractor = ConnectedCoreChatInteractor(chatRepository, identity)
    val providerConfiguration: CoreProviderConfigurationRepository =
        HttpCoreProviderConfigurationRepository(transport)
}
