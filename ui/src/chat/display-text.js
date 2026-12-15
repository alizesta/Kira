const INTERNAL_EMOTION_PREFIX = /^\\s*\\[(?:emotion[=:]\\s*)?(?:neutral|happy|excited|sad|bored|angry|shy|surprised|thinking|sleepy)\\s*[:|,=]\\s*(?:100|[1-9]?\\d)\\s*\\]\\s*/i;

/**
 * Remove the legacy model-only emotion prefix from assistant text.
 * It is presentation metadata, not part of the user's conversation.
 */
export function stripInternalEmotionPrefix(value) {
  return typeof value === "string" ? value.replace(INTERNAL_EMOTION_PREFIX, "") : "";
}
