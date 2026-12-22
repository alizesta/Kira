export const MAX_SCREENSHOT_CHAT_B64_CHARS = 8 * 1024 * 1024;

/**
 * Validate a Host one-shot screenshot event and convert it into an ephemeral
 * assistant attachment. Screenshots stay out of persisted conversation history.
 */
export function screenshotMessageFromEvent(payload, context = {}) {
  const runId = String(payload?.run_id || "").trim();
  const activeRequestId = String(context.activeRequestId || "").trim();
  const toolProgressRequestId = String(context.toolProgressRequestId || "").trim();
  if (!runId || (runId !== activeRequestId && runId !== toolProgressRequestId)) return null;

  if (context.eventCharacter !== "kira" || context.activeCharacter !== "kira") return null;
  const eventSession = String(context.eventSession || "");
  const activeSession = String(context.activeSession || "");
  if (!eventSession || !activeSession || eventSession !== activeSession) return null;

  const mime = String(payload?.mime || "");
  const b64 = String(payload?.b64 || "");
  if (mime !== "image/png" || !b64 || b64.length > MAX_SCREENSHOT_CHAT_B64_CHARS
    || b64.length % 4 !== 0 || !/^[A-Za-z0-9+/]+={0,2}$/.test(b64)) {
    return null;
  }

  return {
    id: `screenshot-${runId}`,
    role: "assistant",
    character: "kira",
    text: context.locale === "fa" ? "این هم اسکرین‌شات صفحه." : "Here is the screenshot.",
    createdAt: String(context.createdAt || ""),
    // Sits where it was taken in the conversation instead of trailing below later messages.
    anchorByTime: true,
    attachments: [{
      name: "screen-capture.png",
      kind: "image",
      mime: "image/png",
      b64,
      size: Math.max(0, Math.floor((b64.length * 3) / 4) - (b64.endsWith("==") ? 2 : b64.endsWith("=") ? 1 : 0))
    }]
  };
}
