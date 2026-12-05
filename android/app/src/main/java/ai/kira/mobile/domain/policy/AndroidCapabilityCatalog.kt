package ai.kira.mobile.domain.policy

import ai.kira.mobile.domain.model.AndroidCapabilityDescriptor
import ai.kira.mobile.domain.model.CapabilityAvailability
import ai.kira.mobile.domain.model.CapabilityEffect
import ai.kira.mobile.domain.model.CapabilityInputField
import ai.kira.mobile.domain.model.CapabilityInputType
import ai.kira.mobile.domain.model.CapabilityPermission

/** Versioned inventory only. The dispatcher and Android OS independently authorize each invocation. */
object AndroidCapabilityCatalog {
    private val descriptors = listOf(
        AndroidCapabilityDescriptor(
            "kira.android.chat.history", 1,
            listOf(
                CapabilityInputField("conversation_id", CapabilityInputType.STRING, maxLength = 128),
                CapabilityInputField("limit", CapabilityInputType.INTEGER, minimum = 1, maximum = 200)
            ),
            CapabilityPermission.NONE, CapabilityEffect.READ_ONLY,
            CapabilityAvailability.IMPLEMENTED, false, 4_096, 10_000, 2, 26
        ),
        AndroidCapabilityDescriptor(
            "kira.android.memory.read", 1,
            listOf(
                CapabilityInputField("session_id", CapabilityInputType.STRING, maxLength = 128),
                CapabilityInputField("limit", CapabilityInputType.INTEGER, minimum = 1, maximum = 40)
            ),
            CapabilityPermission.NONE, CapabilityEffect.READ_ONLY,
            CapabilityAvailability.IMPLEMENTED, false, 4_096, 5_000, 2, 26
        ),
        AndroidCapabilityDescriptor(
            "kira.android.memory.write", 1,
            listOf(
                CapabilityInputField("content", CapabilityInputType.STRING, maxLength = 8_000),
                CapabilityInputField("kind", CapabilityInputType.STRING, maxLength = 16),
                CapabilityInputField("session_id", CapabilityInputType.STRING, required = false, maxLength = 128),
                CapabilityInputField("ttl_millis", CapabilityInputType.INTEGER, required = false, minimum = 60_000, maximum = 604_800_000)
            ),
            CapabilityPermission.NONE, CapabilityEffect.LOCAL_WRITE,
            CapabilityAvailability.IMPLEMENTED, true, 12_000, 10_000, 1, 26
        ),
        AndroidCapabilityDescriptor(
            "kira.android.provider.discover", 1,
            listOf(CapabilityInputField("provider_id", CapabilityInputType.STRING, maxLength = 64)),
            CapabilityPermission.NONE, CapabilityEffect.EXTERNAL_COMMUNICATION,
            CapabilityAvailability.IMPLEMENTED, true, 1_024, 30_000, 1, 26
        ),
        AndroidCapabilityDescriptor(
            "kira.android.provider.discover.setup", 1,
            listOf(
                CapabilityInputField("provider_id", CapabilityInputType.STRING, maxLength = 64),
                CapabilityInputField("api_key", CapabilityInputType.STRING, maxLength = 512)
            ),
            CapabilityPermission.NONE, CapabilityEffect.EXTERNAL_COMMUNICATION,
            CapabilityAvailability.IMPLEMENTED, true, 2_048, 30_000, 1, 26
        ),
        AndroidCapabilityDescriptor(
            "kira.android.provider.connect", 1,
            listOf(
                CapabilityInputField("provider_id", CapabilityInputType.STRING, maxLength = 64),
                CapabilityInputField("model_id", CapabilityInputType.STRING, maxLength = 128),
                CapabilityInputField("api_key", CapabilityInputType.STRING, maxLength = 512)
            ),
            CapabilityPermission.NONE, CapabilityEffect.SYSTEM_CONFIGURATION,
            CapabilityAvailability.IMPLEMENTED, true, 2_048, 10_000, 1, 26
        ),
        AndroidCapabilityDescriptor(
            "kira.android.provider.route.enabled", 1,
            listOf(
                CapabilityInputField("provider_id", CapabilityInputType.STRING, maxLength = 64),
                CapabilityInputField("enabled", CapabilityInputType.BOOLEAN)
            ),
            CapabilityPermission.NONE, CapabilityEffect.SYSTEM_CONFIGURATION,
            CapabilityAvailability.IMPLEMENTED, true, 1_024, 10_000, 1, 26
        ),
        AndroidCapabilityDescriptor(
            "kira.android.provider.route.move", 1,
            listOf(
                CapabilityInputField("provider_id", CapabilityInputType.STRING, maxLength = 64),
                CapabilityInputField("delta", CapabilityInputType.INTEGER, minimum = -1, maximum = 1)
            ),
            CapabilityPermission.NONE, CapabilityEffect.SYSTEM_CONFIGURATION,
            CapabilityAvailability.IMPLEMENTED, true, 1_024, 10_000, 1, 26
        ),
        AndroidCapabilityDescriptor(
            "kira.android.voice.capture.start", 1, emptyList(),
            CapabilityPermission.RECORD_AUDIO, CapabilityEffect.DEVICE_CAPTURE,
            CapabilityAvailability.IMPLEMENTED, true, 128, 30_000, 1, 26
        ),
        AndroidCapabilityDescriptor(
            "kira.android.voice.capture.stop", 1, emptyList(),
            CapabilityPermission.NONE, CapabilityEffect.DEVICE_CAPTURE,
            CapabilityAvailability.IMPLEMENTED, false, 128, 10_000, 1, 26
        ),
        AndroidCapabilityDescriptor(
            "kira.android.voice.speak.stop", 1, emptyList(),
            CapabilityPermission.NONE, CapabilityEffect.DEVICE_CAPTURE,
            CapabilityAvailability.IMPLEMENTED, false, 128, 10_000, 1, 26
        ),
        AndroidCapabilityDescriptor(
            "kira.android.voice.speak", 1,
            listOf(CapabilityInputField("text", CapabilityInputType.STRING, maxLength = 20_000)),
            CapabilityPermission.NONE, CapabilityEffect.DEVICE_CAPTURE,
            CapabilityAvailability.IMPLEMENTED, true, 128_000, 30_000, 1, 26
        ),
        AndroidCapabilityDescriptor(
            "kira.android.document.read", 1,
            listOf(CapabilityInputField("uri", CapabilityInputType.STRING, maxLength = 2_048)),
            CapabilityPermission.USER_SELECTED_DOCUMENT, CapabilityEffect.READ_ONLY,
            CapabilityAvailability.IMPLEMENTED, false, 4_096, 15_000, 2, 26
        ),
        AndroidCapabilityDescriptor(
            "kira.android.screen.capture.start", 1,
            listOf(CapabilityInputField("consent_token", CapabilityInputType.STRING, maxLength = 36)),
            CapabilityPermission.MEDIA_PROJECTION, CapabilityEffect.DEVICE_CAPTURE,
            CapabilityAvailability.IMPLEMENTED, true, 256, 15_000, 1, 26
        ),
        AndroidCapabilityDescriptor(
            "kira.android.screen.capture.stop", 1, emptyList(),
            CapabilityPermission.NONE, CapabilityEffect.DEVICE_CAPTURE,
            CapabilityAvailability.IMPLEMENTED, false, 128, 10_000, 1, 26
        ),
        AndroidCapabilityDescriptor(
            "kira.android.notifications.read", 1, emptyList(),
            CapabilityPermission.NOTIFICATION_LISTENER, CapabilityEffect.READ_ONLY,
            CapabilityAvailability.UNSUPPORTED, false, 128, 5_000, 1, 26
        ),
        AndroidCapabilityDescriptor(
            "kira.android.camera.capture", 1, emptyList(),
            CapabilityPermission.CAMERA, CapabilityEffect.DEVICE_CAPTURE,
            CapabilityAvailability.UNSUPPORTED, true, 128, 15_000, 1, 26
        )
    ).associateBy { it.id }

    val all: List<AndroidCapabilityDescriptor> = descriptors.values.sortedBy { it.id }

    fun get(id: String): AndroidCapabilityDescriptor? = descriptors[id]
}
