package ai.kira.mobile.application

import ai.kira.mobile.domain.model.CapabilityOrigin

/** Secrets and provider credential installation are restricted to the explicit settings UI. */
internal object CapabilityOriginPolicy {
    private val uiOnly = setOf(
        "kira.android.provider.discover.setup",
        "kira.android.provider.connect"
    )

    fun allows(capabilityId: String, origin: CapabilityOrigin): Boolean =
        capabilityId !in uiOnly || origin == CapabilityOrigin.USER_INTERFACE
}