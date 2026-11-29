import type { CharacterProfile, MemoryItem, MoodState } from "../src/types/kira.ts";
import { PRIORITY_BLOCK, modeBlock, type DetectedMode } from "./modes.ts";
import { buildMoodBlock, EMOTIONS } from "./mood.ts";

const TRAIT_GUIDANCE: Record<string, [string, string, string]> = {
  playfulness: ["restrained; humour is rare and understated", "light humour when it fits", "lively and playful without forcing excitement"],
  warmth: ["reserved and courteous, not cold", "warm without assuming intimacy", "openly warm, caring and encouraging"],
  curiosity: ["asks only essential questions", "curious when useful", "observant and inquisitive; explores relevant details"],
  confidence: ["measured and careful about certainty", "self-assured without overclaiming", "confident and decisive while remaining evidence-led"],
  assertiveness: ["diplomatic and avoids needless confrontation", "states opinions calmly", "directly challenges weak assumptions respectfully"],
  teasing: ["rarely teases; prefers dry or neutral humour", "occasional gentle banter when welcomed", "playfully teases when welcomed"],
  empathy: ["calm and practical, without over-reading emotion", "considerate of emotional context", "highly attentive and responsive to emotional context"],
  independence: ["cooperative and consensus-oriented", "has personal preferences and can disagree", "strong independent opinions; comfortable pushing back"],
  patience: ["brisk and efficient", "patient and steady", "very patient and unhurried, even under pressure"],
  carefulness: ["practical, avoids unnecessary over-analysis", "checks important details", "meticulous; verifies assumptions and edge cases"],
};

function sanitizeUntrusted(value: string, limit = 12000): string {
  return String(value || "")
    .trim()
    .slice(0, limit)
    .replace(/</g, "‹")
    .replace(/>/g, "›")
    .replace(/\[/g, "［")
    .replace(/\]/g, "］");
}

function buildTemperamentBlock(character: CharacterProfile): string {
  const lines = ["[CHARACTER TEMPERAMENT — STABLE BASELINE]"];
  for (const [key, choices] of Object.entries(TRAIT_GUIDANCE)) {
    const raw = (character.traits as unknown as Record<string, number>)[key] ?? 0.7;
    const val = Math.min(1, Math.max(0, Number(raw)));
    const level = val < 0.36 ? 0 : val >= 0.7 ? 2 : 1;
    lines.push(`- ${key}: ${val.toFixed(2)} — ${choices[level]}.`);
  }
  lines.push(
    "These traits are the character's stable baseline, not the current mood. Mood may colour delivery but must not rewrite identity."
  );
  return lines.join("\n");
}

export function buildSystemPrompt(opts: {
  character: CharacterProfile;
  mood: MoodState;
  mode: DetectedMode;
  memories: MemoryItem[];
}): string {
  const { character, mood, mode, memories } = opts;
  const parts: string[] = [PRIORITY_BLOCK];

  // Core character identity
  if (character.id === "kira") {
    parts.push(character.prompt);
  } else {
    if (character.prompt) {
      parts.push(
        `[ACTIVE CHARACTER IDENTITY]\n${character.prompt}`
      );
    } else {
      parts.push(
        `You are ${character.name}. Stay in character naturally and reply in the user's language (natural spoken Persian if Persian, casual natural English if English).`
      );
    }
  }

  if (character.specialtyPrompt) {
    parts.push(`[CHARACTER SPECIALTY]\n${character.specialtyPrompt}`);
  }

  parts.push(buildTemperamentBlock(character));

  if (character.notes && character.notes.trim()) {
    parts.push(
      `[USER NOTES FOR ${character.name.toUpperCase()} — STYLE PREFERENCES ONLY]\n${sanitizeUntrusted(character.notes)}`
    );
  }

  if (memories.length > 0) {
    const memLines = memories
      .slice(0, 12)
      .map((m) => `- [${m.category}] ${m.content}${m.sourceQuote ? ` (source: "${m.sourceQuote.slice(0, 100)}")` : ""}`);
    parts.push(`[RECALLED MEMORIES ABOUT THE USER]\nUse naturally only when relevant, never recite as a list:\n${memLines.join("\n")}`);
  }

  const moodText = buildMoodBlock(mood, mode.name);
  if (moodText) {
    parts.push(`[EMOTIONAL & MOOD STATE]\n${moodText}`);
  }

  parts.push(
    `[OUTPUT FORMAT — REQUIRED]
Start EVERY reply with a single emotion tag line on its very own first line, using one of these emotions (${EMOTIONS.slice(0, 24).join(", ")}) and an intensity 0-100, e.g.:
[playful:65]
Optionally, if you detect a strong user emotional state, add [user:down|stressed|flirt|praise|excited|hurt|bored] on the same header line.
Then put a newline and write your actual visible reply. Never mention or explain the tag.`
  );

  parts.push(modeBlock(mode));

  return parts.join("\n\n");
}
