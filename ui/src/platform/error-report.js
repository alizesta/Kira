// Every error shown on screen is also written to the Host console, which is what
// Settings → Errors lists and what Kira reads with kira_console_logs.
const SELECTOR = '[role="alert"], .kira-companion-error';
const REPEAT_MS = 30_000;

export function errorText(element) {
  const detail = element.querySelector?.("span");
  return String((detail || element).textContent || "").replace(/\s+/g, " ").trim().slice(0, 500);
}

export function createErrorReporter(send, now = () => Date.now()) {
  const seen = new Map();
  return text => {
    if (!text || now() - (seen.get(text) ?? -Infinity) < REPEAT_MS) return false;
    seen.set(text, now());
    if (seen.size > 100) seen.delete(seen.keys().next().value);
    // Reporting must never raise a second error on screen.
    Promise.resolve().then(() => send("console.report", { level: "error", message: text })).catch(() => {});
    return true;
  };
}

export function installErrorReporter(send, root = globalThis.document?.body) {
  if (!root || typeof MutationObserver === "undefined") return () => {};
  const report = createErrorReporter(send);
  const scan = () => root.querySelectorAll(SELECTOR).forEach(element => report(errorText(element)));
  const observer = new MutationObserver(scan);
  observer.observe(root, { childList: true, subtree: true, characterData: true });
  scan();
  return () => observer.disconnect();
}
