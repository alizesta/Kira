package ai.kira.mobile.domain.repository

import ai.kira.mobile.domain.model.ModelEvent
import ai.kira.mobile.domain.model.ModelRequest
import ai.kira.mobile.domain.model.ProviderRoute
import kotlinx.coroutines.flow.Flow

interface ProviderTransport {
    fun stream(route: ProviderRoute, apiKey: String, request: ModelRequest): Flow<ModelEvent>
}
