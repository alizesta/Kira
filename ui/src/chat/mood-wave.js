// Pure model of the mood "string": a string pinned at both ends that vibrates differently for each
// emotion. No DOM here, so the shapes are unit-testable. The canvas renderer is MoodString.jsx.
//
// One strand is a standing wave. The extra strands are the same wave a few milliseconds earlier
// (a multiple exposure), which is what makes the line look like a vibrating string.

export const BASE_PROFILE = Object.freeze({
  n: 2,            // number of lobes along the string
  amp: 0.3,        // vibration height, 0..1
  speed: 0.7,      // vibration speed (1 is about 0.4 Hz)
  sharp: 0,        // 0 = round sine, 1 = sharp triangle
  tremor: 0,       // small fast shake riding on the string
  tremorFreq: 20,  // rad/s
  strands: 3,      // how many exposures are drawn (1..7)
  spread: 0.6,     // time gap between strands, how far they fan out
  sag: 0,          // the string hangs down (sadness)
  pulse: 0,        // heartbeat-like swelling of the height
  pulseFreq: 1.2,  // Hz
  jitter: 0        // each strand shakes slightly out of step
});

const NUMERIC_KEYS = Object.keys(BASE_PROFILE);

const FAMILIES = {
  calm: {},
  soft: { n: 2, amp: 0.35, speed: 0.7, strands: 3, spread: 0.5 },
  joy: { n: 3, amp: 0.55, speed: 1.4, tremor: 0.06, tremorFreq: 18, strands: 4, spread: 0.5 },
  playful: { n: 4, amp: 0.6, speed: 2, tremor: 0.05, tremorFreq: 16, strands: 4, spread: 0.6, pulse: 0.2, pulseFreq: 2.4 },
  laughing: { n: 4, amp: 0.65, speed: 2.2, tremor: 0.08, tremorFreq: 22, strands: 5, spread: 0.6, pulse: 0.35, pulseFreq: 3.6 },
  love: { n: 2, amp: 0.45, speed: 0.9, tremor: 0.03, tremorFreq: 14, strands: 4, spread: 0.5, pulse: 0.35, pulseFreq: 1.2 },
  fear: { n: 5, amp: 0.5, speed: 2.2, sharp: 1, tremor: 0.16, tremorFreq: 32, strands: 7, spread: 1.2, jitter: 0.6 },
  sad: { n: 1, amp: 0.22, speed: 0.35, sag: 0.42, strands: 3, spread: 0.4 },
  anger: { n: 3, amp: 0.8, speed: 1.9, sharp: 0.85, tremor: 0.04, tremorFreq: 40, strands: 5, spread: 0.35 },
  tense: { n: 4, amp: 0.4, speed: 1.4, sharp: 0.6, tremor: 0.06, tremorFreq: 28, strands: 4, spread: 0.5 },
  disgust: { n: 2, amp: 0.35, speed: 0.6, sharp: 0.6, sag: 0.12, strands: 3, spread: 0.4 },
  surprise: { n: 1, amp: 0.8, speed: 2.4, sharp: 0.3, strands: 6, spread: 1, pulse: 0.35, pulseFreq: 2.2 },
  shy: { n: 4, amp: 0.26, speed: 1.6, tremor: 0.1, tremorFreq: 26, strands: 3, spread: 0.5, jitter: 0.2 },
  tired: { n: 1, amp: 0.12, speed: 0.25, sag: 0.15, strands: 2, spread: 0.3 },
  think: { n: 3, amp: 0.4, speed: 1, sharp: 0.2, strands: 3, spread: 0.7, jitter: 0.15 },
  confused: { n: 4, amp: 0.36, speed: 1.2, sharp: 0.5, tremor: 0.08, tremorFreq: 22, strands: 5, spread: 0.9, jitter: 0.5 },
  proud: { n: 2, amp: 0.5, speed: 0.8, sharp: 0.15, strands: 3, spread: 0.3 }
};

// Canonical emotion ids from emotion_library/emotions.json -> [family, optional overrides].
const EMOTIONS = {
  neutral: ["calm"], calm: ["calm"],
  happy: ["joy"], excited: ["playful"], playful: ["playful"], teasing: ["playful"], laughing: ["laughing"],
  affectionate: ["love"], flirty: ["love"], grateful: ["love", { amp: 0.4, pulse: 0.2 }],
  hopeful: ["soft"], content: ["soft"], relieved: ["soft", { speed: 0.5 }], nostalgic: ["soft", { sag: 0.1, speed: 0.5 }],
  fearful: ["fear"],
  sad: ["sad"], lonely: ["sad", { amp: 0.16, speed: 0.28 }], guilty: ["sad", { n: 2, tremor: 0.05, tremorFreq: 16 }],
  disappointed: ["sad", { sharp: 0.3, amp: 0.3 }],
  angry: ["anger"], frustrated: ["tense", { amp: 0.5, speed: 1.6 }], annoyed: ["tense"], jealous: ["tense", { sag: 0.05 }],
  tsundere: ["tense", { amp: 0.45 }], disgusted: ["disgust"],
  surprised: ["surprise"],
  shy: ["shy"], embarrassed: ["shy", { amp: 0.32, tremor: 0.13 }],
  bored: ["tired"],
  curious: ["think"], thinking: ["think", { speed: 0.8 }], confused: ["confused"],
  proud: ["proud"], arrogant: ["proud", { amp: 0.42, speed: 0.6 }], smug: ["proud", { sharp: 0.3 }],
  confident: ["proud"], protective: ["proud", { amp: 0.55, sharp: 0.3 }]
};

// Last resort for ids the library does not know (including Persian words), checked in order.
/** @type {ReadonlyArray<readonly [RegExp, string]>} */
const KEYWORDS = [
  [/fear|scar|afraid|panic|anxi|nervous|ترس|وحشت|اضطراب/, "fearful"],
  [/sad|cry|grie|sorrow|depress|غم|ناراحت|گریه/, "sad"],
  [/angr|rage|furi|خشم|عصبان/, "angry"],
  [/joy|happ|glad|cheer|delight|شاد|خوشحال/, "happy"],
  [/love|affect|عشق|محبت/, "affectionate"],
  [/shy|خجال/, "shy"],
  [/tired|sleep|bored|خسته|خواب/, "bored"],
  [/surpris|shock|شگفت|تعجب/, "surprised"]
];

function familyProfile(name, overrides) {
  return { ...BASE_PROFILE, ...(FAMILIES[name] || {}), ...(overrides || {}) };
}

function resolveId(id) {
  const key = String(id || "").trim().toLowerCase();
  if (EMOTIONS[key]) return key;
  for (const [pattern, mapped] of KEYWORDS) if (pattern.test(key)) return mapped;
  return "neutral";
}

/** Wave parameters for one emotion id. "a+b" (a blended emotion) averages both. Unknown ids are calm. */
export function profileForEmotion(id) {
  const parts = String(id || "").split("+").map(part => part.trim()).filter(Boolean).slice(0, 3);
  if (parts.length === 0) parts.push("neutral");
  const profiles = parts.map(part => {
    const [family, overrides] = EMOTIONS[resolveId(part)];
    return familyProfile(family, overrides);
  });
  const out = {};
  for (const key of NUMERIC_KEYS) {
    out[key] = profiles.reduce((sum, profile) => sum + profile[key], 0) / profiles.length;
  }
  return out;
}

/** The profile for an emotion at an intensity 0..1: a stronger feeling is taller and faster. */
export function targetProfile(emotion, level = 0.5) {
  const intensity = Number.isFinite(level) ? Math.min(1, Math.max(0, level)) : 0.5;
  const profile = profileForEmotion(emotion);
  profile.amp = Math.min(1, profile.amp * 1.35 * (0.6 + 0.4 * intensity));
  profile.speed *= 0.75 + 0.5 * intensity;
  return profile;
}

/** Move `current` toward `target` by an exponential step, so a change of emotion morphs smoothly. */
export function blendProfile(current, target, dt, tau = 0.5) {
  const k = 1 - Math.exp(-Math.max(0, dt) / tau);
  const out = {};
  for (const key of NUMERIC_KEYS) out[key] = current[key] + (target[key] - current[key]) * k;
  return out;
}

function pickLabel(value) {
  if (typeof value === "string") return value;
  if (value && typeof value === "object" && !Array.isArray(value)) {
    const text = value.en ?? Object.values(value).find(item => typeof item === "string");
    return typeof text === "string" ? text : "";
  }
  return "";
}

/** The canonical emotion id inside a `mood.current` payload (or the older emotion.current envelope). */
export function emotionKeyOf(payload) {
  const source = payload && typeof payload === "object" && !Array.isArray(payload) ? payload : {};
  const nested = source.state && typeof source.state === "object" && !Array.isArray(source.state) ? source.state : null;
  const label = pickLabel(source.label) || pickLabel(source.mood) || pickLabel(source.current_state)
    || pickLabel(nested?.active_emotion) || pickLabel(source.state) || pickLabel(source.active_emotion);
  return label.trim().toLowerCase();
}

function shape(u, sharp) {
  const sine = Math.sin(u);
  if (sharp <= 0) return sine;
  const triangle = (2 / Math.PI) * Math.asin(sine);
  return sine + (triangle - sine) * Math.min(1, sharp);
}

/**
 * Height of strand `k` at position x (0..1) and time (seconds), in -1..1, up is positive.
 * Both ends are pinned at 0.
 */
export function stringStrandY(params, x, time, k = 0) {
  const lag = k * params.spread * 0.09;
  const swing = params.jitter > 0 ? params.jitter * 0.6 * Math.sin(time * 7.3 + k * 3.1) : 0;
  const phase = params.speed * 2.4 * (time - lag) + swing;
  const beat = params.pulse > 0
    ? 1 + params.pulse * Math.pow(Math.max(0, Math.sin(2 * Math.PI * params.pulseFreq * time)), 3)
    : 1;
  const envelope = Math.pow(Math.max(0, Math.sin(Math.PI * x)), 0.6);
  const wave = shape(params.n * Math.PI * x, params.sharp) * Math.cos(phase) * params.amp * beat;
  const shake = params.tremor > 0
    ? params.tremor * Math.sin(x * 22 + time * params.tremorFreq + k * 2.1)
    : 0;
  const hang = params.sag * Math.sin(Math.PI * x);
  return Math.max(-1, Math.min(1, (wave + shake) * envelope - hang));
}
