package ai.kira.mobile.domain.repository

import ai.kira.mobile.domain.model.LocalIdentity

interface LocalIdentityRepository {
    fun getOrCreate(): LocalIdentity
}
