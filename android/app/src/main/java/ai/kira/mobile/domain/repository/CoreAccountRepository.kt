package ai.kira.mobile.domain.repository

import ai.kira.mobile.domain.model.CoreAccountSession
import ai.kira.mobile.domain.model.CoreLogoutResult

interface CoreAccountRepository {
    suspend fun register(email: String, password: String, displayName: String = ""): CoreAccountSession
    suspend fun login(email: String, password: String): CoreAccountSession
    suspend fun refresh(): CoreAccountSession
    suspend fun logout(): CoreLogoutResult
    suspend fun currentSession(): CoreAccountSession?
}
