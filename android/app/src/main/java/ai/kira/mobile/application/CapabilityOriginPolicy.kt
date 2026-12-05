package ai.kira.mobile.application

import ai.kira.mobile.domain.model.CapabilityOrigin

/** Credential mutations and user-mediated device launches are restricted to an explicit UI action. */
internal object CapabilityOriginPolicy {
    private val uiOnly = setOf(
        "kira.android.provider.discover.setup",
        "kira.android.provider.connect",
        "kira.android.camera.capture"
    )

    fun allows(capabilityId: String, origin: CapabilityOrigin): Boolean =
        capabilityId !in uiOnly || origin == CapabilityOrigin.USER_INTERFACE
}