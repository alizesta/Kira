/**
 * Host voice.status reports phase/opening/active_route. A started command is only
 * accepted work; Live is ready for Vision only after the route handshake completes.
 */
export function isGeminiLiveReady(status) {
  return Boolean(status && typeof status === "object"
    && status.phase === "ready"
    && status.active_route === "gemini_live"
    && status.opening !== true);
}

/**
 * A failed Live startup must not wait for the full UI timeout. This also rejects a
 * successful Local fallback: it is a valid voice route, but it cannot carry Eye frames.
 */
export function geminiLiveStartupFailure(status) {
  if (!status || typeof status !== "object" || status.opening === true) return "";
  const route = typeof status.active_route === "string" ? status.active_route : "";
  if (route && route !== "gemini_live") {
    return `Gemini Live was requested, but the ${route} voice route became active instead.`;
  }
  const message = typeof status.last_error_message === "string" ? status.last_error_message.trim() : "";
  const code = typeof status.last_error_code === "string" ? status.last_error_code.trim() : "";
  if (!route && (message || code)) {
    const detail = status.last_error_detail;
    return [message, code && code !== message ? `(${code})` : "", detail ? `— ${detail}` : ""].filter(Boolean).join(" ");
  }
  if (!route && status.phase === "stopped") {
    return "Voice stopped before Gemini Live became ready.";
  }
  return "";
}
