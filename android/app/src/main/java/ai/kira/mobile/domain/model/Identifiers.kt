package ai.kira.mobile.domain.model

private fun validateIdentifier(value: String) {
    require(value.isNotBlank() && value == value.trim() && value.length <= 128)
    require(value.all { it in 'a'..'z' || it in 'A'..'Z' || it in '0'..'9' || it in "._:-" })
}

@JvmInline value class AccountId(val value: String) { init { validateIdentifier(value) } }
@JvmInline value class DeviceId(val value: String) { init { validateIdentifier(value) } }
@JvmInline value class ConversationId(val value: String) { init { validateIdentifier(value) } }
@JvmInline value class SessionId(val value: String) { init { validateIdentifier(value) } }
@JvmInline value class MessageId(val value: String) { init { validateIdentifier(value) } }

enum class CharacterId(val value: String) {
    KIRA("kira"), REN("ren"), MIKA("mika");
    companion object {
        fun fromValue(value: String): CharacterId? = entries.firstOrNull { it.value == value }
    }
}

enum class MessageRole(val storageValue: String) {
    USER("user"), ASSISTANT("assistant"), SYSTEM("system");
    companion object {
        fun fromStorage(value: String): MessageRole =
            entries.firstOrNull { it.storageValue == value }
                ?: throw IllegalStateException("Unknown persisted message role.")
    }
}

data class LocalIdentity(val accountId: AccountId, val deviceId: DeviceId)
