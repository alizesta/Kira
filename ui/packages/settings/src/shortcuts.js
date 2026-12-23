// Keyboard shortcuts: one list drives both the Settings tab and the global key handler.
// Keys are matched by physical key (event.code), so they also work on a Persian layout.

/** @typedef {{id: string, group: "nav"|"chat"|"fixed", keys: string[], code?: string, shift?: boolean, fa: string, en: string}} Shortcut */

/** @type {Shortcut[]} */
export const SHORTCUTS = [
  { id: "page:home", group: "nav", keys: ["Ctrl", "1"], code: "Digit1", fa: "رفتن به خانه", en: "Go to Home" },
  { id: "page:chat", group: "nav", keys: ["Ctrl", "2"], code: "Digit2", fa: "رفتن به گفت‌وگو", en: "Go to Chat" },
  { id: "page:gallery", group: "nav", keys: ["Ctrl", "3"], code: "Digit3", fa: "رفتن به کتابخانه", en: "Go to Library" },
  { id: "page:voice", group: "nav", keys: ["Ctrl", "4"], code: "Digit4", fa: "رفتن به صدا", en: "Go to Voice" },
  { id: "page:settings", group: "nav", keys: ["Ctrl", ","], code: "Comma", fa: "باز کردن تنظیمات", en: "Open Settings" },
  { id: "new-chat", group: "chat", keys: ["Ctrl", "N"], code: "KeyN", fa: "گفتگوی تازه", en: "New chat" },
  { id: "search-chats", group: "chat", keys: ["Ctrl", "K"], code: "KeyK", fa: "جستجوی گفتگوها", en: "Search conversations" },
  { id: "focus-composer", group: "chat", keys: ["Ctrl", "L"], code: "KeyL", fa: "رفتن به کادر پیام", en: "Focus the message box" },
  { id: "stop", group: "chat", keys: ["Ctrl", "."], code: "Period", fa: "توقف پاسخ", en: "Stop the response" },
  { id: "edit-last", group: "chat", keys: ["Ctrl", "Shift", "E"], code: "KeyE", shift: true, fa: "ویرایش آخرین پیام من", en: "Edit my last message" },
  { id: "regenerate", group: "chat", keys: ["Ctrl", "Shift", "R"], code: "KeyR", shift: true, fa: "تولید دوباره آخرین پاسخ", en: "Regenerate the last reply" },
  { id: "copy-last", group: "chat", keys: ["Ctrl", "Shift", "C"], code: "KeyC", shift: true, fa: "کپی آخرین پاسخ", en: "Copy the last reply" },
  { id: "find", group: "fixed", keys: ["Ctrl", "F"], fa: "جستجو در پیام‌ها", en: "Search messages" },
  { id: "send", group: "fixed", keys: ["Enter"], fa: "ارسال پیام", en: "Send message" },
  { id: "newline", group: "fixed", keys: ["Shift", "Enter"], fa: "خط جدید", en: "New line" },
  { id: "close", group: "fixed", keys: ["Esc"], fa: "بستن جستجو و پنل‌ها", en: "Close search and panels" },
  { id: "kill", group: "fixed", keys: ["Ctrl", "Alt", "Pause"], fa: "توقف اضطراری کنترل دسکتاپ", en: "Emergency stop for desktop control" }
];

/** @param {{code: string, ctrlKey?: boolean, metaKey?: boolean, shiftKey?: boolean, altKey?: boolean, repeat?: boolean}} event */
export function matchShortcut(event) {
  // Alt is excluded so AltGr typing never triggers a shortcut.
  if (!(event.ctrlKey || event.metaKey) || event.altKey || event.repeat) return null;
  return SHORTCUTS.find(item => item.code === event.code && Boolean(item.shift) === Boolean(event.shiftKey)) || null;
}

/** @type {Record<string, {selector: string, focus?: boolean}>} */
const CHAT_TARGETS = {
  "new-chat": { selector: ".kira-rail-heading .kira-icon-button" },
  "search-chats": { selector: ".kira-conversation-rail .kira-search input", focus: true },
  "focus-composer": { selector: ".kira-composer textarea", focus: true },
  "stop": { selector: ".kira-send-button.is-stop" },
  "edit-last": { selector: ".kira-message--user button[aria-label='ویرایش نوبت'], .kira-message--user button[aria-label='Edit turn']" },
  "regenerate": { selector: ".kira-message--assistant button[aria-label='تولید دوباره'], .kira-message--assistant button[aria-label='Regenerate']" },
  "copy-last": { selector: ".kira-message--assistant button[aria-label='کپی'], .kira-message--assistant button[aria-label='Copy']" }
};

/** @param {string} id @param {number} [attempt] */
function runChatAction(id, attempt = 0) {
  const target = CHAT_TARGETS[id];
  const found = document.querySelectorAll(target.selector);
  const element = /** @type {HTMLButtonElement | undefined} */ (found[found.length - 1]);
  if (element) {
    if (element.disabled) return;
    if (target.focus) element.focus();
    else element.click();
    return;
  }
  // The chat page may still be mounting after navigation.
  if (attempt < 10) window.setTimeout(() => runChatAction(id, attempt + 1), 60);
}

/** @param {string} pageId */
function openPage(pageId) {
  window.dispatchEvent(new CustomEvent("kira-shell-navigate", { detail: { pageId } }));
}

export function installShortcuts() {
  window.addEventListener("keydown", event => {
    const shortcut = matchShortcut(event);
    if (!shortcut) return;
    event.preventDefault();
    // An open dialog keeps the keyboard.
    if (document.querySelector("[role='dialog']")) return;
    if (shortcut.id.startsWith("page:")) return openPage(shortcut.id.slice(5));
    if (shortcut.id !== "stop") openPage("chat");
    runChatAction(shortcut.id);
  });
}
