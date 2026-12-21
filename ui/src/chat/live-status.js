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
