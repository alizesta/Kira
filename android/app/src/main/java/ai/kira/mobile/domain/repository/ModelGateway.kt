package ai.kira.mobile.domain.repository

import ai.kira.mobile.domain.model.ModelEvent
import ai.kira.mobile.domain.model.ModelRequest
import kotlinx.coroutines.flow.Flow

/** One provider-neutral streaming/cancellation contract for Device and future Core adapters. */
interface ModelGateway {
    fun stream(request: ModelRequest): Flow<ModelEvent>
}
