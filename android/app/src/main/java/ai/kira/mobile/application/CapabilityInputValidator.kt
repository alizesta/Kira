package ai.kira.mobile.application

import ai.kira.mobile.domain.model.AndroidCapabilityDescriptor
import ai.kira.mobile.domain.model.CapabilityInputType
import org.json.JSONObject
import java.security.MessageDigest

/** Strict bounded schema validation shared by all capability invocation origins. */
internal object CapabilityInputValidator {
    fun validate(descriptor: AndroidCapabilityDescriptor, raw: String): JSONObject? {
        if (raw.toByteArray(Charsets.UTF_8).size > descriptor.maxInputBytes) return null
        val input = runCatching { JSONObject(raw) }.getOrNull() ?: return null
        val allowed = descriptor.inputs.associateBy { it.name }
        val keys = input.keys().asSequence().toSet()
        if (keys.any { it !in allowed }) return null
        for (field in descriptor.inputs) {
            if (!input.has(field.name)) {
                if (field.required) return null
                continue
            }
            val value = input.opt(field.name)
            when (field.type) {
                CapabilityInputType.STRING -> {
                    if (value !is String) return null
                    if (field.required && value.isBlank()) return null
                    if (field.maxLength > 0 && value.length > field.maxLength) return null
                }
                CapabilityInputType.BOOLEAN -> if (value !is Boolean) return null
                CapabilityInputType.INTEGER -> {
                    if (value !is Number) return null
                    val number = value.toLong()
                    if (number.toDouble() != value.toDouble()) return null
                    if (field.minimum != null && number < field.minimum) return null
                    if (field.maximum != null && number > field.maximum) return null
                }
            }
        }
        return input
    }

    fun digest(raw: String): String {
        val bytes = MessageDigest.getInstance("SHA-256").digest(raw.toByteArray(Charsets.UTF_8))
        val hex = "0123456789abcdef"
        return buildString(bytes.size * 2) {
            bytes.forEach { byte ->
                val value = byte.toInt() and 0xff
                append(hex[value ushr 4])
                append(hex[value and 0x0f])
            }
        }
    }
}