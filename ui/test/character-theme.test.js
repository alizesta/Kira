import test from "node:test";
import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { fileURLToPath } from "node:url";
import path from "node:path";

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
const read = relative => readFile(path.join(root, relative), "utf8");

test("Web Shell loads the canonical character tokens before dependent styles", async () => {
  const entry = await read("src/main.jsx");
  assert.match(entry, /import\s+["']@kira\/tokens\/styles\.css["'];/);
  assert.match(entry, /import\s+["']\.\/character-theme\.css["'];/);
  assert.ok(entry.indexOf('@kira/tokens/styles.css') < entry.indexOf('@kira/glass/styles.css'));
});

test("Ren and Mika retain distinct canonical accent palettes", async () => {
  const tokens = await read("packages/tokens/src/tokens.css");
  assert.match(tokens, /\[data-kira-character="ren"\][^\n]*--kira-accent:\s*oklch\(40% \.13 8\)/);
  assert.match(tokens, /\[data-kira-character="ren"\][^\n]*--kira-secondary:\s*oklch\(43% \.09 155\)/);
  assert.doesNotMatch(tokens, /\[data-kira-character="ren"\][^\n]*--kira-accent:[^;]*(?:\b25\b|\b350\b)/);
  assert.doesNotMatch(tokens, /\[data-kira-character="ren"\][^\n]*--kira-secondary:[^;]*(?:\b25\b|\b55\b|\b205\b)/);
});

test("active character accents reach chat controls and conversation surfaces", async () => {
  const theme = await read("src/character-theme.css");
  for (const selector of [
    ".nav.kira-side > button.selected",
    ".kira-character-tabs button.is-active",
    ".kira-conversation-row.is-active",
    ".kira-composer",
    ".kira-send-button",
    ".kira-message--user .kira-message__bubble",
    ".avatar-slot",
    ".kira-companion-window[data-kira-character] .kira-companion-card",
    ".kira-app .backdrop",
    ".kira-app .kira-titlebar-brand span",
    ".kira-app .kira-chat-companion-button"
  ]) assert.ok(theme.includes(selector), `missing theme selector: ${selector}`);
  assert.match(theme, /--violet:\s*var\(--kira-accent\)/);
  assert.match(theme, /--cyan:\s*var\(--kira-secondary\)/);
  assert.match(theme, /\.kira-app \.kira-send-button[\s\S]*var\(--kira-accent\)/);
  assert.match(theme, /\.kira-app \.kira-titlebar-brand span[\s\S]*var\(--kira-character-accent\)/);
  assert.match(theme, /\.kira-app \.backdrop[\s\S]*var\(--kira-accent\)/);
});

test("the app shell publishes the selected character on the theme root", async () => {
  const app = await read("src/App.jsx");
  const chat = await read("src/chat/ChatWorkspace.jsx");
  const companion = await read("src/components/CompanionWindow.jsx");
  assert.match(app, /className="app kira-app"[^>]*data-kira-character=\{activeCharacterId\}/);
  assert.match(chat, /onActiveCharacterChange\?\.\(activeCharacterId\)/);
  assert.match(companion, /className="kira-companion-window"[^>]*data-kira-character=\{character.id \|\| "kira"\}/);
});

test("Mika and Ren chat surfaces use distinct dark character palettes", async () => {
  const theme = await read("src/character-theme.css");
  assert.ok(theme.includes('.kira-app[data-kira-character="mika"] .kira-chat-card'));
  assert.ok(theme.includes("linear-gradient(180deg, #210b18 0%, #180a12 48%, #09060b 100%)"));
  assert.ok(theme.includes('--kira-secondary: oklch(78% .14 350)'));
  assert.ok(theme.includes('.kira-app[data-kira-character="ren"] .kira-chat-card'));
  assert.ok(theme.includes("rgba(7, 91, 56, .38)"), "Ren chat should carry a dark emerald upper glow");
  assert.ok(theme.includes("linear-gradient(0deg, #030406 0%, #200b17 29%, #0a2d1e 72%, #030a07 100%)"),
    "Ren chat should transition from near-black through burgundy and emerald to near-black");
});

test("chat message and empty-state portraits follow the active character", async () => {
  const chat = await read("src/chat/ChatWorkspace.jsx");
  assert.match(chat, /function VirtualMessageList\([\s\S]*characterLabel = "kira"/);
  assert.ok(chat.includes('label={message.character || characterLabel}'));
  assert.ok(chat.includes('characterLabel={activeCharacterId || "kira"}'));
  assert.equal(chat.split('label={activeCharacterId || "kira"}').length - 1, 2,
    "both empty-state portraits should use the active character");
});

test("Ren news sentiment uses semantic burgundy and chalkboard-green styling", async () => {
  const page = await read("src/pages/AIWUPage.jsx");
  const theme = await read("src/character-theme.css");
  const helper = await read("src/news/news-presentation.js");
  assert.ok(page.includes('data-news-sentiment={characterId === "ren" ? getNewsSentiment(post) : undefined}'));
  assert.ok(helper.includes("حس\\s*خبر"));
  assert.ok(theme.includes('.kira-app[data-kira-character="ren"] .kira-aiwu-article[data-news-sentiment="positive"]'));
  assert.ok(theme.includes('.kira-app[data-kira-character="ren"] .kira-aiwu-article[data-news-sentiment="negative"]'));
  assert.ok(theme.includes("--kira-news-sentiment: oklch(43% .09 155)"));
  assert.ok(theme.includes("--kira-news-sentiment: oklch(40% .13 8)"));
  assert.equal(theme.split("border-inline-start: 3px solid var(--kira-news-sentiment)").length - 1, 2);
});

test("Quick People emblems use each character's canonical accent", async () => {
  const theme = await read("src/character-theme.css");
  const tokens = await read("packages/tokens/src/tokens.css");
  const palettes = [["kira","oklch(84% .12 292)"],["ren","oklch(64% .09 8)"],["mika","oklch(86% .1 350)"]];
  for (const [character, color] of palettes) {
    assert.ok(tokens.includes(`--kira-accent-soft: ${color}`), `missing canonical ${character} accent token`);
    assert.ok(theme.includes(`.kira-app .kira-side-people [data-character="${character}"] em .kira-icon { color: ${color}; }`), `Quick People icon is not using ${character}'s own accent`);
  }
  assert.ok(!theme.includes('.kira-app .kira-side-people [data-character="ren"] em .kira-icon { color: var(--kira-character-accent-soft); }'), "Ren emblem must not inherit the active character accent");
});
