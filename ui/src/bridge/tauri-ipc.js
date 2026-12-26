const EVENT_NAME = "aone-ipc-event";
let fallbackRequestSequence = 0;

function tauriApi() {
  return typeof window === "undefined" ? undefined : /** @type {any} */ (window).__TAURI__;
}

export function isTauriAvailable() {
  const api = tauriApi();
  return typeof api?.core?.invoke === "function" && typeof api?.event?.listen === "function";
}

function newRequestId() {
  try {
    const random = globalThis.crypto?.randomUUID?.();
    if (typeof random === "string" && random.length > 0) return "ui-" + random;
  } catch {
    // Some embedded WebViews expose crypto but do not implement randomUUID.
  }

  // Keep fallback IDs unique within this module instance even when Date.now() and
  // Math.random() are stubbed or have low entropy in an embedded runtime.
  fallbackRequestSequence = fallbackRequestSequence >= Number.MAX_SAFE_INTEGER
    ? 1
    : fallbackRequestSequence + 1;
  let entropy = "";
  try {
    const cryptoApi = globalThis.crypto;
    if (typeof cryptoApi?.getRandomValues === "function") {
      const bytes = new Uint8Array(8);
      cryptoApi.getRandomValues(bytes);
      entropy = Array.from(bytes, byte => byte.toString(16).padStart(2, "0")).join("");
    }
  } catch {
    // The monotonic sequence below remains collision-free within this runtime.
  }
  if (!entropy) entropy = Math.random().toString(36).slice(2);
  return "ui-" + Date.now().toString(36) + "-" +
    fallbackRequestSequence.toString(36) + "-" + entropy;
}

export class BridgeCallError extends Error {
  constructor(error) {
    super(error?.message || error?.code || "Core request failed.");
    this.name = "BridgeCallError";
    this.code = error?.code || "internal_error";
    this.recoverable = error?.recoverable === true;
    // Timeout/dedupe metadata from the desktop dispatch pool (BUG-062).
    if (typeof error?.still_running === "boolean") this.stillRunning = error.still_running;
    if (typeof error?.request_handle === "string" && error.request_handle.length > 0) {
      this.requestHandle = error.request_handle;
    }
  }
}

function parseResponse(raw, requestId) {
  let response = raw;
  if (typeof response === "string") {
    try { response = JSON.parse(response); }
    catch { throw new BridgeCallError({ code: "invalid_response", message: "Core returned invalid JSON.", recoverable: true }); }
  }
  if (!response || typeof response !== "object" || Array.isArray(response)) {
    throw new BridgeCallError({ code: "invalid_response", message: "Core returned an invalid response envelope.", recoverable: true });
  }
  if (response.protocol_version !== 1 || response.request_id !== requestId || typeof response.ok !== "boolean") {
    throw new BridgeCallError({ code: "invalid_response", message: "Core response version or request correlation did not match.", recoverable: true });
  }
  if (response.ok === false) {
    throw new BridgeCallError(response.error || { code: "request_failed", message: "Core request failed.", recoverable: true });
  }
  if (!response.payload || typeof response.payload !== "object" || Array.isArray(response.payload)) {
    throw new BridgeCallError({ code: "invalid_response", message: "Core response payload is invalid.", recoverable: true });
  }
  return response;
}

/** @param {string} command @param {Record<string, unknown>} [payload] @param {string} [characterId] */
export async function call(command, payload = {}, characterId) {
  const invoke = tauriApi()?.core?.invoke;
  if (typeof invoke !== "function") {
    throw new BridgeCallError({ code: "bridge_unavailable", message: "AOne Core is not connected.", recoverable: true });
  }
  const requestId = newRequestId();
  const scope = characterId ?? (payload && typeof payload === "object" ? payload.character_id : undefined);
  const request = {
    protocol_version: 1,
    request_id: requestId,
    command,
    ...(typeof scope === "string" && scope ? { character_id: scope } : {}),
    payload: payload ?? {}
  };
  let raw;
  try {
    raw = await invoke("aone_host_dispatch", { rawJson: JSON.stringify(request) });
  } catch {
    throw new BridgeCallError({ code: "bridge_unavailable", message: "AOne Core could not be reached.", recoverable: true });
  }
  const response = parseResponse(raw, requestId);
  return Object.prototype.hasOwnProperty.call(response.payload, "result")
    ? response.payload.result
    : response.payload;
}

export function normalizeEvent(rawValue) {
  let envelope = rawValue;
  if (typeof envelope === "string") {
    try { envelope = JSON.parse(envelope); }
    catch { return rawValue; }
  }
  if (!envelope || typeof envelope !== "object" || Array.isArray(envelope)) {
    return typeof rawValue === "string" ? rawValue : "{}";
  }
  if (typeof envelope.event_type !== "string" || !envelope.payload || typeof envelope.payload !== "object") {
    return JSON.stringify(envelope);
  }
  const payload = envelope.payload;
  if (envelope.event_type === "stream_chunk_received") {
    const sequenceMatch = String(envelope.event_id || "").match(/(\d+)$/);
    return JSON.stringify({
      kind: "stream",
      stream: {
        request_id: typeof payload.request_id === "string" ? payload.request_id : undefined,
        character_id: typeof envelope.character_id === "string" ? envelope.character_id : undefined,
        session_id: typeof envelope.session_id === "string" ? envelope.session_id : undefined,
        sequence: sequenceMatch ? Number(sequenceMatch[1]) : 0,
        chunk: typeof payload.chunk === "string" ? payload.chunk : "",
        truncated: payload.truncated === true,
        done: false
      }
    });
  }
  return JSON.stringify({
    kind: "event",
    event: {
      ...envelope,
      request_id: typeof payload.request_id === "string" ? payload.request_id : envelope.request_id,
      payload
    }
  });
}

/** @param {(normalizedEnvelope: string) => void} handler */
export async function subscribeEvents(handler) {
  const listen = tauriApi()?.event?.listen;
  if (typeof listen !== "function") {
    throw new BridgeCallError({ code: "bridge_unavailable", message: "AOne event transport is unavailable.", recoverable: true });
  }
  return listen(EVENT_NAME, event => handler(normalizeEvent(event?.payload)));
}
