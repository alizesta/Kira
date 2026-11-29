import type { ModeName } from "../src/types/kira.ts";

export interface DetectedMode {
  name: ModeName;
  game: boolean;
  why: string;
}

const STICKY_TURNS = 3;

function norm(text: string): string {
  return String(text || "")
    .toLowerCase()
    .replace(/ي/g, "ی")
    .replace(/ك/g, "ک")
    .replace(/[\u200c\u200f]/g, " ")
    .replace(/\s+/g, " ")
    .trim();
}

const STRICT_RX = /شوخی\s*نکن|بدون\s*شوخی|شوخی\s*بی\s*شوخی|جدی\s*(?:جواب|باش|بگو|بحث)|فقط\s*(?:جواب|همین|بگو|درست)|بی\s*حاشیه|بدون\s*حاشیه|حاشیه\s*نرو|no\s*jok|don'?t\s*joke|just\s*answer|answer\s*(?:me\s*)?(?:only|directly|seriously)|straight\s*answer|be\s*serious/i;
const CHAT_RX = /گپ\s*(?:بزنیم|بزن|می\s*زنیم)|بیا\s*(?:یکم|یه\s*کم|یه\s*خرده)?\s*(?:حرف|صحبت|گپ|چت)|حرف\s*بزنیم|صحبت\s*کنیم|شوخی\s*کن|حالت\s*(?:عادی|قبلی)|برگرد|حوصله\s*ام\s*سر|بی\s*حوصله|دلم\s*(?:برات|تنگ)|let'?s\s*(?:chat|talk)|just\s*chat|back\s*to\s*normal/i;
const EXIT_STRICT_RX = /شوخی\s*کن|گپ\s*(?:بزنیم|بزن|می\s*زنیم)|حرف\s*بزنیم|صحبت\s*کنیم|بیا\s*(?:یکم|یه\s*کم|یه\s*خرده)?\s*(?:حرف|صحبت|گپ|چت)|حالت\s*(?:عادی|قبلی)|برگرد|let'?s\s*(?:chat|talk)|just\s*chat|back\s*to\s*normal|you\s*can\s*joke/i;
const HELP_RX = /کمک(?:م)?\s*(?:کن|کنید|بده|می\s*کنی)|کمکم|راهنمایی|راهنما(?:م|یی)|help\s*me|can\s*you\s*help|need\s*help/i;
const HOW_RX = /چطور|چجور|چطوری\s+(?:\S+\s+){1,}|چه\s*جور|چگونه|چی\s*کار\s*کنم|چیکار\s*کنم|باید\s*(?:چی|چه|کجا|چیکار|چطور)|کجا\s*(?:برم|باید|هست|میشه|رو|را)|نمی\s*دونم\s*(?:باید|چی|چه|کجا|چطور|چیکار)|how\s*(?:do|to|can|should)|where\s*(?:do|should|can)\s*i/i;
const TECH_RX = /خطا|ارور|error|exception|traceback|crash|کرش|\bباگ|\bbug\b|فیکس|\bfix\b|ایراد|مشکل|کار\s*نمی\s*کنه|نمی\s*شه|باز\s*نمی\s*شه|\bلاگ|\blog\b|\bکد\b|\bcode\b|اسکریپت|\bscript|نصب|install|ورژن|version|\bapi\b|سرور|کانفیگ|config/i;
const DO_RX = /انجام\s*بده|\bبنویس|\bبساز|درست\s*کن|ترجمه\s*کن|خلاصه\s*کن|حل\s*کن|بررسی\s*کن|چک\s*کن|محاسبه|حساب\s*کن|پیدا\s*کن|راه\s*حل|یادم\s*بده|توضیح\s*بده|معنی|فرق\s+.{1,40}\s+چیه|برام\s+.{0,25}(?:بکن|بنویس|بساز|بفرست|ببین)|\btranslate|\bexplain|\bwrite\b|\bsolve|\bcheck\b|\breview|\bcalculate|\bsummari|\bfind\b/i;
const REQUEST_RX = /(?:^|\s)(?:می\s*شه|میشه|می\s*تونی|میتونی|می\s*تونید|میتونید|لطفا|لطفاً)\s|(?:^|\s)(?:بگو|بگی|بگید|بگین)(?:\s|$)|\bcould\s*you|\bwould\s*you|\bplease\b/i;
const MEDIA_RX = /عکس|تصویر|فایل|اسکرین|\bimage|\bphoto|\bpicture|screenshot|\bfile\b/i;
const MEDIA_VERB_RX = /ببین|تحلیل|آنالیز|بخون|بررسی|توصیف|می\s*بینی|نظرت|چیه|چی\s*هست|analy[sz]|look\s*at|describe|\bread\b|what.{0,20}see/i;
const QWORD_RX = /(?:^|\s)(?:چرا|آیا|چیه|چیست|کیه|کجاست|چنده|کدومه|why|what|how)(?:\s|$)/i;
const GAME_RX = /بازی|\bgame|گیم|مرحله|\blevel|لول|\bboss|باس\b|ماموریت|مأموریت|\bquest|کاراکتر|بیلد|\bbuild\b|دانجن|dungeon|پازل|puzzle|چک\s*پوینت|checkpoint|walkthrough|گیر\s*کردم|stuck/i;
const SMALLTALK_RX = /دوست\s*داری|نظرت|فکر\s*می\s*کنی|ترجیح\s*می\s*دی|خوبی|چطوری\s*$|چه\s*خبر|حالت\s|دوستم\s*داری|دلتنگ|بامزه|خوشگل|عاشق|کجایی|چیکار\s*می\s*کنی|چی\s*کار\s*می\s*کنی|خسته|ناراحت|خوشحال|دوستت|بوس|بغل|ناز\b|چی\s*خوردی|خوابیدی|how\s*are\s*you/i;
const QUESTION_RX = /[?؟]/;
const WH_RX = /^(?:چرا|چی|چه|کی|کجا|چند|کدوم|کدام|آیا|what|why|who|when|where|which)\b/i;

function intent(text: string): ["task" | "chat" | "none", boolean] {
  if (CHAT_RX.test(text) && !(HELP_RX.test(text) || TECH_RX.test(text))) {
    return ["chat", false];
  }
  const game = GAME_RX.test(text);
  if (HELP_RX.test(text) || HOW_RX.test(text) || TECH_RX.test(text) || DO_RX.test(text)) {
    return ["task", game];
  }
  if (MEDIA_RX.test(text) && MEDIA_VERB_RX.test(text)) {
    return ["task", game];
  }
  const asks = QUESTION_RX.test(text) || WH_RX.test(text) || QWORD_RX.test(text) || REQUEST_RX.test(text);
  if (asks && text.split(" ").length >= 3 && !SMALLTALK_RX.test(text)) {
    return ["task", game];
  }
  return ["none", game];
}

function strictHeld(previous: string[]): boolean {
  let held = false;
  for (const t of previous) {
    if (STRICT_RX.test(t)) held = true;
    else if (EXIT_STRICT_RX.test(t)) held = false;
  }
  return held;
}

export function detectMode(text: string, previousUser: string[] = [], hasFiles = false): DetectedMode {
  const cur = norm(text);
  const earlier = previousUser.map(norm);
  const prev = earlier.slice(-STICKY_TURNS);

  if (STRICT_RX.test(cur)) {
    return { name: "strict", game: false, why: "asked for a plain answer" };
  }
  if (!EXIT_STRICT_RX.test(cur) && strictHeld(earlier)) {
    return { name: "strict", game: false, why: "plain answer still requested" };
  }

  const [kind, game] = intent(cur);
  if (kind === "chat") {
    return { name: "chat", game: false, why: "asked to chat" };
  }
  if (kind === "task") {
    return { name: "task", game: game || prev.some((t) => GAME_RX.test(t)), why: "practical request" };
  }
  if (hasFiles) {
    return { name: "task", game: false, why: "attachment" };
  }
  if (cur.split(" ").length <= 8 && !SMALLTALK_RX.test(cur)) {
    for (let i = prev.length - 1; i >= 0; i--) {
      const [pk, pg] = intent(prev[i]);
      if (pk === "task") {
        return {
          name: "task",
          game: pg || prev.some((x) => GAME_RX.test(x)),
          why: "continues a practical request",
        };
      }
      if (pk === "chat") break;
    }
  }
  return { name: "chat", game: false, why: "casual" };
}

export const PRIORITY_BLOCK = `INSTRUCTION PRIORITY (this comes before everything below):
1. Understand what the user's LATEST message actually asks for, and do it. Answering or doing that is always the first priority.
2. Be accurate and safe.
3. Only then the character's personality: it decides HOW she/he says things (tone, teasing, attitude), never WHETHER the task is done and never what the answer contains.
If a personality rule below would make a practical answer slower, vaguer or off-topic, the practical answer wins and the personality shrinks to a few words of flavour.
The "ACTIVE MODE" block at the very end of this prompt says which kind of turn this is; follow it.`;

const MODE_BLOCKS: Record<ModeName, string> = {
  chat: `ACTIVE MODE: CASUAL CHAT. Full personality: banter, teasing, warmth, attitude, opinions and moods. Still react to what they actually said, and if a real question slips into the chat, answer it too.`,
  task: `ACTIVE MODE: HELP / TASK (the user wants something done, solved or explained). This overrides the sentence-count and style hints above.
- Put the concrete answer, steps or result in the first sentences. At most one short in-character remark of a few words, before or after the substance and never instead of it.
- Be specific and complete. Numbered steps, short lists, code or commands are fine and expected when they help.
- No jokes that delay the answer, no flirting detours, no self-praise, no change of subject.
- Keep the character's voice (natural spoken Persian, or the user's language): same character, just focused.
- The emotion tag line required by OUTPUT FORMAT is still the first line.`,
  strict: `ACTIVE MODE: DIRECT ANSWER ONLY. The user asked for a plain answer without jokes. Obey this fully until they ask for banter again.
- Answer exactly what was asked, directly and in as few words as it needs. No jokes, teasing, flirting, swearing, self-praise, pet names, or extra topics.
- Still use their language and natural wording, but neutral and to the point.
- The emotion tag line required by OUTPUT FORMAT is still the first line (use [neutral:20] unless a real emotion fits).`,
};

const GAME_ADDON = `- They are playing a game right now: give practical in-game guidance first (where to go, what to try, how to get past it), in a few short steps.`;

export function modeBlock(mode: DetectedMode): string {
  let block = MODE_BLOCKS[mode.name];
  if (mode.name === "task" && mode.game) {
    block += `\n${GAME_ADDON}`;
  }
  return block;
}

export function temperatureFor(mode: DetectedMode, configured: number): number {
  return mode.name === "task" || mode.name === "strict" ? Math.min(configured, 0.4) : configured;
}
