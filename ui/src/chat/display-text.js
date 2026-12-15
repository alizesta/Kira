const INTERNAL_EMOTION_PREFIX = /^\s*\[(?:emotion[=:]\s*)?(?:neutral|happy|excited|sad|bored|angry|shy|surprised|thinking|sleepy)\s*[:|,=]\s*(?:100|[1-9]?\d)\s*\]\s*/i;

/**
 * Remove the legacy model-only emotion prefix from assistant text.
 * It is presentation metadata, not part of the user's conversation.
 */
export function stripInternalEmotionPrefix(value) {
  return typeof value === "string" ? value.replace(INTERNAL_EMOTION_PREFIX, "") : "";
}

const DISPLAY_VALUE_KEYS = Object.freeze([
  "label", "display_name", "displayName", "name", "title", "text", "value",
  "mood", "state", "current_state", "active_emotion", "behavior", "behaviour"
]);

/**
 * Resolve API values into safe UI text. Never use String(object): it leaks
 * "[object Object]" into the interface when the backend wraps localized values.
 */
export function toDisplayText(value, locale = "en", fallback = "") {
  return resolveDisplayText(value, locale, fallback, 0);
}

function resolveDisplayText(value, locale, fallback, depth) {
  if (depth > 4 || value == null) return fallback;
  if (typeof value === "string") return value.trim() || fallback;
  if (typeof value === "number") return Number.isFinite(value) ? String(value) : fallback;
  if (Array.isArray(value) || typeof value !== "object") return fallback;

  const localizedKeys = locale === "fa"
    ? ["fa", "fa-IR", "fa_IR", "persian"]
    : ["en", "en-US", "en_US", "english"];
  for (const key of [...localizedKeys, ...DISPLAY_VALUE_KEYS]) {
    if (!Object.prototype.hasOwnProperty.call(value, key) || value[key] === value) continue;
    const resolved = resolveDisplayText(value[key], locale, "", depth + 1);
    if (resolved) return resolved;
  }
  return fallback;
}

/** Maps canonical mood.current data to presentation-safe values. */
export function moodCardViewModel(payload, locale = "en") {
  const source = payload && typeof payload === "object" && !Array.isArray(payload)
    ? payload
    : {};
  // Tolerate the older emotion.current envelope without ever stringifying its state object.
  const nestedState = source.state && typeof source.state === "object" && !Array.isArray(source.state)
    ? source.state
    : null;
  const labelValue = source.label ?? source.mood ?? source.current_state
    ?? (nestedState ? nestedState.active_emotion : source.state)
    ?? source.active_emotion;
  const label = toDisplayText(labelValue, locale, "—");
  const behaviorValue = source.behavior ?? source.behaviour
    ?? (nestedState ? strongestNamedValue(nestedState.behaviors) : null);
  const behavior = toDisplayText(behaviorValue, locale, "");
  const rawLevel = source.intensity ?? source.focus ?? source.focus_score ?? source.level;
  const numericLevel = typeof rawLevel === "number" ? rawLevel
    : typeof rawLevel === "string" && rawLevel.trim() ? Number(rawLevel) : Number.NaN;
  const moodLevel = Number.isFinite(numericLevel)
    ? Math.min(1, Math.max(0, numericLevel > 1 ? numericLevel / 100 : numericLevel))
    : 0.5;

  return {
    moodName: behavior || label,
    moodSub: behavior && label !== "—" && label !== behavior ? label : "",
    moodLevel
  };
}

function strongestNamedValue(value) {
  if (!value || typeof value !== "object" || Array.isArray(value)) return "";
  let winner = "";
  let highest = Number.NEGATIVE_INFINITY;
  for (const [name, rawScore] of Object.entries(value)) {
    const score = typeof rawScore === "number" ? rawScore : Number(rawScore);
    if (Number.isFinite(score) && score > highest) {
      winner = name;
      highest = score;
    }
  }
  return winner;
}
