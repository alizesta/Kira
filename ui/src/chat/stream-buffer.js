/** Maximum UTF-8 bytes retained by the live Chat UI for one response. */
export const MAX_STREAM_DISPLAY_BYTES = 4 * 1024 * 1024;

/**
 * Return the longest valid UTF-8 prefix that fits in a byte budget.
 * Counting encoded bytes (rather than JavaScript UTF-16 code units) keeps the UI
 * limit aligned with the Rust IPC/response limit, including Persian and emoji text.
 */
export function takeUtf8Prefix(value, byteLimit = MAX_STREAM_DISPLAY_BYTES) {
  const text = String(value ?? "");
  const limit = Number(byteLimit);
  if (!Number.isSafeInteger(limit) || limit < 0) {
    throw new RangeError("UTF-8 byte limit must be a non-negative safe integer");
  }
  const encoded = new TextEncoder().encode(text);
  if (encoded.byteLength <= limit) {
    return { text, bytes: encoded.byteLength, truncated: false };
  }

  let end = limit;
  const decoder = new TextDecoder("utf-8", { fatal: true });
  while (end > 0) {
    try {
      const prefix = decoder.decode(encoded.subarray(0, end));
      return { text: prefix, bytes: end, truncated: true };
    } catch {
      end -= 1;
    }
  }
  return { text: "", bytes: 0, truncated: true };
}

/** Append only the portion that fits into the remaining per-response byte budget. */
export function appendUtf8WithinLimit(currentBytes, chunk, byteLimit = MAX_STREAM_DISPLAY_BYTES) {
  const current = Number(currentBytes);
  if (!Number.isSafeInteger(current) || current < 0 || current > byteLimit) {
    throw new RangeError("Current UTF-8 byte count is outside the response limit");
  }
  return takeUtf8Prefix(chunk, byteLimit - current);
}
/**
 * Commit text waiting for the next animation frame before a request terminal can
 * cancel that frame. The injected functions keep the scheduling edge testable.
 */
export function flushPendingStreamText(pendingText, frameId, cancelFrame, appendText) {
  if (frameId && typeof cancelFrame === "function") cancelFrame(frameId);
  if (typeof pendingText !== "string" || pendingText.length === 0) return false;
  if (typeof appendText !== "function") {
    throw new TypeError("A text append callback is required when pending text exists");
  }
  appendText(pendingText);
  return true;
}
