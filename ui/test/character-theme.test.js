import test from "node:test";
import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { fileURLToPath } from "node:url";
import path from "node:path";

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
const read = relative => readFile(path.join(root, relative), "utf8");

test("Web Shell loads the canonical Kira tokens before dependent styles", async () => {
  const entry = await read("src/main.jsx");
  assert.match(entry, /import\s+["']@kira\/tokens\/styles\.css["'];/);
  assert.match(entry, /import\s+["']\.\/character-theme\.css["'];/);
  assert.ok(entry.indexOf("@kira/tokens/styles.css") < entry.indexOf("@kira/glass/styles.css"));
});

test("the app shell has one fixed Kira identity and no character selector", async () => {
  const app = await read("src/App.jsx");
  const chat = await read("src/chat/ChatWorkspace.jsx");
  const companion = await read("src/components/CompanionWindow.jsx");
  const registry = await read("src/navigation/pageRegistry.js");
  assert.match(app, /className="app kira-app"[^>]*data-kira-character="kira"/);
  assert.doesNotMatch(app, /activeCharacterId|kira-side-people|HomePage|ProjectsPage/);
  assert.match(chat, /const characterId = "kira";/);
  assert.doesNotMatch(chat, /character\.list|kira-select-character|kira-character-picker|changeCharacter/);
  assert.match(companion, /className="kira-companion-window"[^>]*data-kira-character="kira"/);
  assert.doesNotMatch(companion, /character\.list|emotion\.current/);
  assert.doesNotMatch(registry, /home:|projects:/);
});

test("character artwork and animated emotion presentation are absent from the UI", async () => {
  const theme = await read("src/character-theme.css");
  const avatar = await read("src/components/AvatarSlot.jsx");
  const chat = await read("src/chat/ChatWorkspace.jsx");
  assert.doesNotMatch(theme, /data-kira-character="(?:ren|mika)"|kira-character-tabs|kira-side-people|kira-mood-card/);
  assert.doesNotMatch(avatar, /portraitFor|avatars\/|\.jpg|\.png/);
  assert.doesNotMatch(chat, /MoodCard|MoodString|mood\.current|emotionKeyOf/);
  assert.match(avatar, /aria-label="Kira"/);
});

test("the shared Kira accent theme still reaches the desktop shell and chat", async () => {
  const theme = await read("src/character-theme.css");
  for (const selector of [
    ".kira-app .kira-side-brand strong",
    ".kira-app .kira-conversation-row.is-active",
    ".kira-app .kira-chat-card.glass-surface",
    ".kira-companion-window[data-kira-character]"
  ]) assert.ok(theme.includes(selector), `missing Kira theme selector: ${selector}`);
  assert.match(theme, /--kira-character-accent:\s*var\(--kira-accent\)/);
});
