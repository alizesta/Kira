import test from "node:test";
import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { fileURLToPath } from "node:url";
import path from "node:path";

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
const read = relative => readFile(path.join(root, relative), "utf8");

test("Web Shell loads the canonical AOne tokens before dependent styles", async () => {
  const entry = await read("src/main.jsx");
  assert.match(entry, /import\s+["']@aone\/tokens\/styles\.css["'];/);
  assert.match(entry, /import\s+["']\.\/character-theme\.css["'];/);
  assert.ok(entry.indexOf("@aone/tokens/styles.css") < entry.indexOf("@aone/glass/styles.css"));
});

test("the app shell has one fixed AOne identity and no character selector", async () => {
  const app = await read("src/App.jsx");
  const chat = await read("src/chat/ChatWorkspace.jsx");
  const companion = await read("src/components/CompanionWindow.jsx");
  const registry = await read("src/navigation/pageRegistry.js");
  assert.match(app, /className="app aone-app"[^>]*data-aone-character="kira"/);
  assert.doesNotMatch(app, /activeCharacterId|aone-side-people|HomePage|ProjectsPage/);
  assert.match(chat, /const characterId = "kira";/);
  assert.doesNotMatch(chat, /character\.list|aone-select-character|aone-character-picker|changeCharacter/);
  assert.match(companion, /className="aone-companion-window"[^>]*data-aone-character="kira"/);
  assert.doesNotMatch(companion, /character\.list|emotion\.current/);
  assert.doesNotMatch(registry, /home:|projects:/);
});

test("AOne product mark and animated emotion presentation are absent from the UI", async () => {
  const theme = await read("src/character-theme.css");
  const mark = await read("src/components/AOneMark.jsx");
  const chat = await read("src/chat/ChatWorkspace.jsx");
  assert.doesNotMatch(theme, /data-aone-character="(?:ren|mika)"|aone-character-tabs|aone-side-people|aone-mood-card/);
  assert.doesNotMatch(mark, /portraitFor|avatars\/|\.jpg|\.png/);
  assert.doesNotMatch(chat, /MoodCard|MoodString|mood\.current|emotionKeyOf/);
  assert.match(mark, /aria-label="AOne"/);
});

test("the shared AOne accent theme still reaches the desktop shell and chat", async () => {
  const theme = await read("src/character-theme.css");
  for (const selector of [
    ".aone-app .aone-side-brand strong",
    ".aone-app .aone-conversation-row.is-active",
    ".aone-app .aone-chat-card.glass-surface",
    ".aone-companion-window[data-aone-character]"
  ]) assert.ok(theme.includes(selector), `missing AOne theme selector: ${selector}`);
  assert.match(theme, /--aone-character-accent:\s*var\(--aone-accent\)/);
});
