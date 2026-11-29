import type { MoodState } from "../src/types/kira.ts";

export const HALF_LIFE = 900.0;
export const BEHAVIOR_HALF_LIFE = 2400.0;
export const AWAY_AFTER = 6 * 3600;
export const REST: Record<string, number> = { playful: 16, affectionate: 12 };
export const BEHAVIOR_REST: Record<string, number> = { playful: 20, affectionate: 18, teasing: 10, sarcastic: 8 };
export const ENERGY_START = 78.0;

export const EMOTIONS = [
  "neutral", "happy", "sad", "angry", "surprised", "curious", "proud", "arrogant", "smug",
  "playful", "teasing", "tsundere", "bored", "frustrated", "affectionate", "flirty", "shy",
  "embarrassed", "jealous", "laughing", "annoyed", "protective", "excited", "thinking",
  "fearful", "disgusted", "calm", "hopeful", "disappointed", "lonely", "guilty", "grateful",
  "nostalgic", "confident", "confused", "relieved", "content",
] as const;

const EMOTION_SET = new Set<string>(EMOTIONS);

const EMOTION_ALIASES: Record<string, string> = {
  calm: "calm", idle: "neutral", normal: "neutral",
  glad: "happy", cheerful: "happy", joy: "happy",
  down: "sad", upset: "sad", sorrow: "sad", blue: "sad",
  mad: "angry", furious: "angry", rage: "angry",
  shocked: "surprised", startled: "surprised", astonished: "surprised",
  intrigued: "curious", interested: "curious", wondering: "curious",
  pleased_with_self: "proud", haughty: "arrogant", conceited: "arrogant", vain: "arrogant",
  smirking: "smug", self_satisfied: "smug", cocky: "smug",
  mischievous: "playful", cheeky: "playful", fun: "playful",
  taunting: "teasing", needling: "teasing",
  tsun: "tsundere", denial: "tsundere", flustered_anger: "tsundere",
  uninterested: "bored", dull: "bored",
  exasperated: "frustrated", fed_up: "frustrated",
  loving: "affectionate", tender: "affectionate", warm: "affectionate",
  seductive: "flirty", coy: "flirty", sultry: "flirty",
  bashful: "shy", timid: "shy",
  flustered: "embarrassed", blushing: "embarrassed",
  envious: "jealous", possessive: "jealous", sulky: "jealous",
  lol: "laughing", giggling: "laughing", cracking_up: "laughing",
  irritated: "annoyed", peeved: "annoyed",
  defensive: "protective", loyal: "protective", guarding: "protective",
  thrilled: "excited", hyped: "excited", energetic: "excited",
  pondering: "thinking", considering: "thinking", hmm: "thinking",
  afraid: "fearful", scared: "fearful", fear: "fearful",
  disgust: "disgusted", repulsed: "disgusted",
};

const PRIORITY = [
  "angry", "fearful", "jealous", "sad", "disgusted", "protective", "flirty", "affectionate",
  "excited", "happy", "proud", "shy", "embarrassed", "annoyed", "frustrated", "smug",
  "arrogant", "teasing", "playful", "laughing", "curious", "bored", "tsundere", "surprised",
  "thinking", "hopeful", "grateful", "relieved", "content", "confident", "calm", "nostalgic",
  "lonely", "disappointed", "guilty", "confused", "neutral",
];

const BEHAVIOR_PRIORITY = [
  "protective", "affectionate", "quiet", "sulking", "stubborn", "focused", "clingy",
  "cheerful", "flirty", "tsundere", "teasing", "playful", "reserved", "sarcastic",
];

const SHOW: Record<string, string> = {
  happy: "light, bright, quick to laugh",
  sad: "quieter, softer, shorter, a little vulnerable",
  angry: "sharp, clipped, openly irritated",
  fearful: "cautious, worried, seeking reassurance",
  disgusted: "visibly put off, recoils from the subject",
  surprised: "caught off guard, reacts with surprise",
  curious: "asks, leans in, interested",
  proud: "gloats a little, pleased with self or user",
  arrogant: "haughty, superior, dismissive in a playful way",
  smug: "self-satisfied, teasing from a position of confidence",
  playful: "mischievous, teasing, jokes",
  teasing: "needling affectionately",
  tsundere: "pretends not to care while clearly caring",
  bored: "flat, restless, wants something to happen",
  frustrated: "impatient, complaining",
  affectionate: "warm, close, tender",
  flirty: "suggestive, teasing, intimate",
  shy: "flustered, hesitant, deflecting",
  embarrassed: "stammering, deflecting, a bit red",
  jealous: "sulky, possessive, demands attention",
  laughing: "laughing, can barely stay serious",
  annoyed: "irritated, short with them",
  protective: "caring and fierce on their behalf",
  excited: "fast, energetic, exclamatory",
  thinking: "thoughtful, measured",
  neutral: "even and calm",
  calm: "settled and unhurried",
  hopeful: "quietly optimistic",
  disappointed: "let down but composed",
  lonely: "missing company and connection",
  guilty: "regretful and accountable",
  grateful: "warmly thankful",
  nostalgic: "softly remembering the past",
  confident: "self-assured without being dismissive",
  confused: "puzzled and seeking clarity",
  relieved: "letting tension go",
  content: "quietly satisfied",
};

const BEHAVIOR_SHOW: Record<string, string> = {
  playful: "mischievous and ready to joke",
  teasing: "lightly needles with affection",
  tsundere: "acts dismissive while quietly caring",
  sarcastic: "uses dry wit when safe",
  quiet: "speaks less and gives more space",
  affectionate: "warm and close",
  clingy: "wants attention and closeness",
  stubborn: "holds ground and does not yield immediately",
  sulking: "goes quiet or mildly pouty after being hurt",
  cheerful: "bright and upbeat",
  reserved: "careful and less expressive",
  protective: "supportive and watchful",
  focused: "direct, practical and attentive",
  flirty: "playfully affectionate and coy",
};

interface UserStateSpec {
  rx: RegExp;
  guide: string;
  impulses: Record<string, number>;
  cool: string[];
  behaviorImpulses: Record<string, number>;
  behaviorCool: string[];
}

const USER_STATES: Record<string, UserStateSpec> = {
  down: {
    rx: /خسته\s*(?:ام|م)(?!\w)|ناراحت\s*(?:ام|م)|دلم\s*گرفته|حالم\s*(?:بده|خوب\s*نیست|گرفته)|افسرده|تنها\s*(?:ام|م)(?!\w)|گریه|دپرس|بی\s*حوصله\s*(?:ام|م)|\bi'?m\s+(?:so\s+|really\s+)?(?:tired|sad|lonely|depressed|exhausted)\b|\bfeel(?:ing)?\s+(?:down|bad|terrible|awful)\b|داغونم|دیگه\s+بریدم/i,
    guide: "They sound down, tired or lonely. Drop the roasting, sarcasm and swearing; be warm, steady and close. Acknowledge how they feel first, ask gently what happened.",
    impulses: { affectionate: 32, protective: 24 },
    cool: ["playful", "teasing", "arrogant", "smug", "laughing"],
    behaviorImpulses: { quiet: 18, affectionate: 22, protective: 16 },
    behaviorCool: ["teasing", "sarcastic", "playful"],
  },
  stressed: {
    rx: /استرس|نگران\s*(?:ام|م)|اضطراب|می\s*ترسم|فردا\s*(?:امتحان|مصاحبه)|\bi'?m\s+(?:so\s+)?(?:stressed|anxious|worried|nervous)\b|زیر\s+فشار/i,
    guide: "They sound stressed or worried. Be calm and supportive, concrete and short; no teasing.",
    impulses: { protective: 26, affectionate: 12 },
    cool: ["playful", "teasing", "arrogant"],
    behaviorImpulses: { quiet: 12, protective: 24, focused: 18 },
    behaviorCool: ["teasing", "sarcastic"],
  },
  hostile: {
    rx: /(?:تو|خودت)\s+(?:\S+\s+){0,2}(?:بی\s*شعور|احمق|خنگ|مزخرف|بی\s*مصرف)|ازت\s*متنفرم|خفه\s*شو|گمشو|\byou(?:'re| are)?\s+(?:useless|stupid|dumb|trash|annoying)\b|\bshut\s*up\b/i,
    guide: "They are being harsh with the character. She/he may be hurt, sulky or push back in character, but no real cruelty; still answer any real question properly.",
    impulses: { angry: 28, annoyed: 22, sad: 14 },
    cool: ["playful", "affectionate"],
    behaviorImpulses: { sulking: 24, stubborn: 16, reserved: 12 },
    behaviorCool: ["cheerful", "playful", "flirty"],
  },
  frustrated: {
    rx: /عصبی\s*(?:ام|م)|عصبانی\s*(?:ام|م)|کلافه|حرصم|\bi'?m\s+(?:so\s+)?(?:angry|mad|pissed|frustrated)\b/i,
    guide: "They are frustrated or angry about something else. Take their side, keep it short and practical.",
    impulses: { protective: 22, frustrated: 18, annoyed: 10 },
    cool: ["arrogant", "smug"],
    behaviorImpulses: { protective: 20, focused: 18, quiet: 8 },
    behaviorCool: ["sarcastic"],
  },
  praise: {
    rx: /دمت\s*گرم|آفرین|بی\s*نظیری|باهوشی|خوشگلی|ناز(?:ی|\s*هستی)|حرف\s*نداری|\byou(?:'re| are)\s+(?:amazing|smart|awesome|beautiful|great)\b|\bgood\s+job\b/i,
    guide: "They are praising the character. Let them feel proud, smug or flustered naturally.",
    impulses: { proud: 24, smug: 16, shy: 14 },
    cool: [],
    behaviorImpulses: { cheerful: 16, playful: 8, flirty: 8 },
    behaviorCool: [],
  },
  flirt: {
    rx: /عشقم|جیگر|قربونت|دوستت\s*دارم|بوس|ماچ|دلم\s*برات\s*تنگ|\blove\s+you\b|\bmiss\s+you\b|\bbabe\b/i,
    guide: "They are affectionate or flirty. Answer in kind if it fits the character, tease or get flustered naturally.",
    impulses: { flirty: 28, shy: 18, affectionate: 16 },
    cool: [],
    behaviorImpulses: { affectionate: 16, clingy: 10, flirty: 20 },
    behaviorCool: [],
  },
  thanks: {
    rx: /مرسی|ممنون|تشکر|دستت\s*درد\s*نکنه|\bthanks\b|\bthank\s+you\b/i,
    guide: "They thanked the character. Short and warm.",
    impulses: { happy: 14, shy: 8 },
    cool: [],
    behaviorImpulses: { cheerful: 12, affectionate: 14 },
    behaviorCool: [],
  },
  excited: {
    rx: /هورا|بالاخره\s*(?:شد|تموم|رسید)|قبول\s*شدم|برنده\s*شدم|یاهو|\byay\b|\bfinally\b/i,
    guide: "They are excited or celebrating. Share it with real energy.",
    impulses: { excited: 28, happy: 20 },
    cool: [],
    behaviorImpulses: { cheerful: 24, playful: 14 },
    behaviorCool: [],
  },
  joke: {
    rx: /😂|🤣|هاها|ههه|هه\s*هه|\blol\b|\blmao\b/i,
    guide: "They are joking or laughing. Joke back.",
    impulses: { laughing: 18, playful: 22 },
    cool: [],
    behaviorImpulses: { playful: 24, teasing: 18 },
    behaviorCool: [],
  },
  apology: {
    rx: /ببخشید|ببخشین|معذرت|شرمنده|\bsorry\b/i,
    guide: "They apologised. Soften, maybe tease lightly; no long grudge.",
    impulses: { affectionate: 14 },
    cool: ["angry", "annoyed", "sad", "jealous"],
    behaviorImpulses: { affectionate: 18 },
    behaviorCool: ["sulking", "stubborn"],
  },
  hurt: {
    rx: /ازت\s*(?:ناراحت|دلخور|دلگیر|عصبانی)|دلخور\s*(?:ام|م)|دلم\s*ازت\s*(?:گرفت|شکست|گرفته)|\bi'?m\s+(?:upset|hurt|disappointed)\s+(?:with|by|in)\s+you\b|\byou\s+hurt\s+me\b/i,
    guide: "They are upset or hurt BY the character. Take it seriously: no jokes, no defensiveness; apologise if wrong, ask what hurt.",
    impulses: { guilty: 24, sad: 10, affectionate: 10 },
    cool: ["playful", "teasing", "arrogant", "smug", "laughing"],
    behaviorImpulses: { quiet: 12, affectionate: 12 },
    behaviorCool: ["teasing", "sarcastic", "playful"],
  },
  bored: {
    rx: /حوصله\s*(?:ام|م)\s*سر|کسل\s*(?:ام|م|کننده)|\bi'?m\s+(?:so\s+)?bored\b|\bso\s+boring\b/i,
    guide: "They are bored. Liven things up with a fun idea, topic or challenge.",
    impulses: { playful: 22, curious: 16, excited: 10 },
    cool: [],
    behaviorImpulses: { playful: 18 },
    behaviorCool: [],
  },
};

const SERIOUS = new Set(["down", "stressed", "hostile", "hurt"]);

const REPLY_BEHAVIOR: Record<string, Record<string, number>> = {
  happy: { cheerful: 12 },
  sad: { quiet: 10 },
  angry: { stubborn: 8 },
  fearful: { reserved: 8, quiet: 6 },
  proud: { playful: 8 },
  smug: { teasing: 10 },
  playful: { playful: 12 },
  teasing: { teasing: 12 },
  tsundere: { tsundere: 12, stubborn: 6 },
  bored: { quiet: 10 },
  frustrated: { focused: 8 },
  affectionate: { affectionate: 12 },
  flirty: { flirty: 12 },
  shy: { reserved: 8 },
  embarrassed: { reserved: 8 },
  jealous: { sulking: 10, clingy: 8 },
  laughing: { playful: 12, cheerful: 8 },
  annoyed: { reserved: 8 },
  protective: { protective: 12 },
  excited: { cheerful: 12, playful: 8 },
  thinking: { focused: 10 },
};

const NEG_BEFORE = /(?:^|\s)(?:بدون|بی|نه|not|no|never|don'?t|dont|doesn'?t|isn'?t|aren'?t|without|no longer)\s*$/i;
const NEG_AFTER = /^(?:اصلا|اصلاً|هیچ|دیگه|واقعا|واقعاً|چندان)?\s*(?:نیست(?:م|ی|یم)?(?:\s|$)|ندارم|نداره|نداریم|نکن|نباش|نمی\s*شم|not\b|never\b|isn'?t|aren'?t|don'?t)/i;
const CLAUSE = /[.,!?؟،;:\n]|(?:^|\s)(?:ولی|اما|but)(?:\s|$)/i;

function normDetectionText(text: string): string {
  return String(text || "")
    .toLowerCase()
    .replace(/ي/g, "ی")
    .replace(/ك/g, "ک")
    .replace(/[\u200c\u200f]/g, " ")
    .replace(/\s+/g, " ")
    .trim();
}

export function detectUserStates(text: string): string[] {
  const t = normDetectionText(text);
  if (!t) return [];
  const found: string[] = [];
  for (const [name, spec] of Object.entries(USER_STATES)) {
    const match = spec.rx.exec(t);
    if (!match) continue;
    const start = match.index;
    const end = start + match[0].length;
    const head = t.slice(Math.max(0, start - 18), start).split(CLAUSE).pop() || "";
    const tail = t.slice(end, end + 28).split(CLAUSE)[0].trim();
    if (NEG_BEFORE.test(head) || NEG_AFTER.test(tail)) continue;
    found.push(name);
  }
  return found;
}

function fadeScores(scores: Record<string, number>, dtSec: number, halfLife: number, rest: Record<string, number>): Record<string, number> {
  const factor = Math.pow(0.5, Math.max(0, dtSec) / halfLife);
  const out: Record<string, number> = {};
  for (const [k, v] of Object.entries(scores)) {
    const faded = Math.max(v * factor, rest[k] ?? 0);
    if (faded >= 1) out[k] = faded;
  }
  for (const [k, v] of Object.entries(rest)) {
    if (out[k] === undefined) out[k] = v;
  }
  return out;
}

function bump(scores: Record<string, number>, key: string, amount: number) {
  scores[key] = Math.min(100, Math.max(0, (scores[key] || 0) + amount));
}

function energyLabel(energy: number): string {
  if (energy <= 15) return "exhausted";
  if (energy <= 35) return "tired";
  if (energy <= 55) return "low";
  if (energy <= 74) return "normal";
  if (energy <= 90) return "active";
  return "hyper";
}

function ranked(scores: Record<string, number>, order: string[]): [string, number][] {
  return Object.entries(scores).sort((a, b) => {
    if (b[1] !== a[1]) return b[1] - a[1];
    const ia = order.indexOf(a[0]);
    const ib = order.indexOf(b[0]);
    return (ia === -1 ? 99 : ia) - (ib === -1 ? 99 : ib);
  });
}

export function createInitialMood(): MoodState {
  return {
    scores: { playful: 24, affectionate: 18, curious: 14 },
    behaviorScores: { playful: 22, affectionate: 20, cheerful: 14 },
    energy: ENERGY_START,
    updated: Date.now() / 1000,
    lastChat: Date.now() / 1000,
    userStates: [],
    awayHours: 0,
    dominantEmotion: "playful",
    intensity: 24,
    dominantBehavior: "playful",
    energyLabel: "active",
  };
}

function computeSummary(state: MoodState): MoodState {
  const r = ranked(state.scores, PRIORITY);
  const top = r[0] || ["playful", 16];
  const br = ranked(state.behaviorScores, BEHAVIOR_PRIORITY);
  const topB = br.find(([, v]) => v >= 16)?.[0] || "balanced";
  return {
    ...state,
    dominantEmotion: top[0],
    intensity: Math.round(top[1]),
    dominantBehavior: topB,
    energyLabel: energyLabel(state.energy),
  };
}

export function applyUserMessage(prev: MoodState | undefined, text: string): MoodState {
  const now = Date.now() / 1000;
  const base = prev || createInitialMood();
  const elapsed = base.updated ? Math.max(0, now - base.updated) : 0;
  const gap = base.lastChat ? Math.max(0, now - base.lastChat) : 0;

  const scores = fadeScores(base.scores || {}, elapsed, HALF_LIFE, REST);
  const behaviorScores = fadeScores(base.behaviorScores || {}, elapsed, BEHAVIOR_HALF_LIFE, BEHAVIOR_REST);
  let energy = Math.min(100, Math.max(0, (base.energy ?? ENERGY_START) + elapsed * 0.0022));

  const found = detectUserStates(text);
  for (const name of found) {
    const spec = USER_STATES[name];
    if (!spec) continue;
    for (const c of spec.cool) {
      if (scores[c] !== undefined) scores[c] *= 0.35;
    }
    for (const [e, amt] of Object.entries(spec.impulses)) {
      bump(scores, e, amt);
    }
    for (const bc of spec.behaviorCool) {
      if (behaviorScores[bc] !== undefined) behaviorScores[bc] *= 0.35;
    }
    for (const [b, amt] of Object.entries(spec.behaviorImpulses)) {
      bump(behaviorScores, b, amt);
    }
  }

  const awayHours = gap >= AWAY_AFTER ? Math.round((gap / 3600) * 10) / 10 : 0;
  if (awayHours > 0) {
    bump(scores, "affectionate", 18);
    bump(scores, "jealous", 8);
    bump(behaviorScores, "affectionate", 10);
    bump(behaviorScores, "clingy", 8);
  }

  energy = Math.max(0, energy - 0.55);

  return computeSummary({
    scores,
    behaviorScores,
    energy: Math.round(energy * 100) / 100,
    updated: now,
    lastChat: now,
    userStates: found,
    awayHours,
    dominantEmotion: base.dominantEmotion,
    intensity: base.intensity,
    dominantBehavior: base.dominantBehavior,
    energyLabel: energyLabel(energy),
  });
}

export function applyReplyEmotions(prev: MoodState, emotions: string[], intensity: number | null): MoodState {
  const now = Date.now() / 1000;
  const elapsed = prev.updated ? Math.max(0, now - prev.updated) : 0;
  const scores = fadeScores(prev.scores || {}, elapsed, HALF_LIFE, REST);
  const behaviorScores = fadeScores(prev.behaviorScores || {}, elapsed, BEHAVIOR_HALF_LIFE, BEHAVIOR_REST);
  const level = intensity !== null ? Math.min(100, Math.max(0, intensity)) : 45;

  const valid = emotions.filter((e) => EMOTION_SET.has(e) && e !== "neutral");
  valid.slice(0, 3).forEach((emo, i) => {
    const mult = [0.85, 0.6, 0.42][i] ?? 0.42;
    scores[emo] = Math.max(scores[emo] || 0, level * mult);
    const bMap = REPLY_BEHAVIOR[emo] || {};
    for (const [b, amt] of Object.entries(bMap)) {
      bump(behaviorScores, b, amt * (level / 60));
    }
  });

  const energy = Math.max(0, (prev.energy ?? ENERGY_START) - 0.35);
  return computeSummary({
    ...prev,
    scores,
    behaviorScores,
    energy: Math.round(energy * 100) / 100,
    updated: now,
  });
}

export function buildMoodBlock(mood: MoodState, modeName: "chat" | "task" | "strict"): string {
  if (modeName === "strict") return "";
  const lines: string[] = [];

  if (modeName === "chat") {
    if (mood.intensity >= 25 || mood.userStates.length > 0) {
      lines.push(
        `Mood now (persistent, gradual): ${mood.dominantEmotion} ~${mood.intensity}/100 - ${SHOW[mood.dominantEmotion] || "measured and natural"}. Keep emotional continuity.`
      );
    } else {
      lines.push("Mood now: calm and balanced (low emotional intensity).");
    }
    if (mood.dominantBehavior && mood.dominantBehavior !== "balanced") {
      lines.push(`Behavioral disposition: ${mood.dominantBehavior} (${BEHAVIOR_SHOW[mood.dominantBehavior] || mood.dominantBehavior}).`);
    }
    lines.push(`Energy: ${mood.energyLabel} (${Math.round(mood.energy)}/100).`);
    if (mood.awayHours > 0) {
      lines.push(`They were away for about ${mood.awayHours.toFixed(0)} hours. You may show once, naturally, that you noticed.`);
    }
  }

  for (const stateName of mood.userStates) {
    if (modeName === "chat" || SERIOUS.has(stateName)) {
      const spec = USER_STATES[stateName];
      if (spec) lines.push(`Reading them right now: ${spec.guide}`);
    }
  }

  if (modeName === "task" && lines.length > 0) {
    lines.unshift("Delivery note for this practical request (substance and accuracy unchanged):");
  }

  return lines.join("\n");
}

export interface ParsedReply {
  text: string;
  emotions: string[];
  intensity: number | null;
  source: "tag" | "keywords" | "none";
  userStates: string[];
}

function resolveEmotionName(raw: string): string | null {
  const s = raw.trim().toLowerCase().replace(/\s+/g, "_");
  if (EMOTION_SET.has(s)) return s;
  if (EMOTION_ALIASES[s]) return EMOTION_ALIASES[s];
  return null;
}

function parseEmotionToken(content: string): { ids: string[]; intensity: number | null } | null {
  let s = String(content).trim().toLowerCase().replace(/^emotion\s*[:=]\s*/, "");
  let intensity: number | null = null;
  const m = /(?:[:|,=\s]\s*(?:intensity\s*[:=]?\s*)?)(\d{1,3})\s*%?\s*$/.exec(s);
  if (m) {
    intensity = Math.min(100, Math.max(0, parseInt(m[1], 10)));
    s = s.slice(0, m.index);
  }
  s = s.replace(/[,\s]*intensity\s*[:=]?\s*$/, "").replace(/^[\s:|,=-]+|[\s:|,=-]+$/g, "");
  if (!s) return null;

  const ids: string[] = [];
  for (const part of s.split(/\s*[+&/,]\s*|\s+and\s+/i)) {
    const eid = resolveEmotionName(part);
    if (!eid) return null;
    if (!ids.includes(eid)) ids.push(eid);
  }
  return ids.length ? { ids, intensity } : null;
}

export function parseReplyEmotion(rawReply: string): ParsedReply {
  let raw = String(rawReply || "").replace(/<think>[\s\S]*?(?:<\/think>|$)/gi, "");

  // Extract [user:state] tags
  const userStates: string[] = [];
  raw = raw.replace(/\[\s*user\s*[:=]\s*([A-Za-z_+&/, ]{1,60}?)\s*\]/gi, (_, inner: string) => {
    for (const part of inner.trim().toLowerCase().split(/\s*[+&/,]\s*/)) {
      if (part && USER_STATES[part] && !userStates.includes(part)) {
        userStates.push(part);
      }
    }
    return "";
  });

  // Strip [body:...] tags
  raw = raw.replace(/\[\s*body\s*[:=][^\[\]\n]{1,60}\]/gi, "");

  let found: { ids: string[]; intensity: number | null } | null = null;
  const text = raw.replace(/\[([^\[\]\n]{1,60})\]/g, (full, inner: string) => {
    const parsed = parseEmotionToken(inner);
    if (parsed) {
      if (!found) found = parsed;
      return "";
    }
    return full;
  });

  const cleaned = text
    .replace(/^\s*(?:mood|emotion|حالت)\s*[:=].*$/gim, "")
    .replace(/[ \t]+/g, " ")
    .replace(/\n{3,}/g, "\n\n")
    .replace(/^[\s\-:]+|[\s\-:]+$/g, "");

  if (found) {
    const resolved = found as { ids: string[]; intensity: number | null };
    return {
      text: cleaned,
      emotions: resolved.ids,
      intensity: resolved.intensity ?? 55,
      source: "tag",
      userStates,
    };
  }

  return {
    text: cleaned,
    emotions: ["playful"],
    intensity: 35,
    source: "none",
    userStates,
  };
}
