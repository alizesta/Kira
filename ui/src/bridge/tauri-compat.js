const EVENT_NAME = "kira-ipc-event";

function requestIdOf(rawRequest) {
  try {
    const parsed = JSON.parse(rawRequest);
    return typeof parsed?.request_id === "string" ? parsed.request_id : "tauri-bridge";
  } catch {
    return "tauri-bridge";
  }
}

function unavailableResponse(rawRequest) {
  return JSON.stringify({
    protocol_version: 1,
    request_id: requestIdOf(rawRequest),
    ok: false,
    payload: {},
    error: {
      code: "bridge_unavailable",
      message: "Kira Core is unavailable.",
      recoverable: true
    }
  });
}

function responseText(value) {
  return typeof value === "string" ? value : JSON.stringify(value);
}

export function normalizeEvent(rawValue) {
  let envelope = rawValue;
  if (typeof envelope === "string") {
    try {
      envelope = JSON.parse(envelope);
    } catch {
      return rawValue;
    }
  }
  if (!envelope || typeof envelope !== "object" || typeof envelope.event_type !== "string") {
    return rawValue;
  }

  const payload = envelope.payload && typeof envelope.payload === "object"
    ? envelope.payload
    : {};

  if (envelope.event_type === "stream_chunk_received") {
    const sequenceMatch = String(envelope.event_id || "").match(/(\d+)$/);
    const sequence = sequenceMatch ? Number(sequenceMatch[1]) : 0;
    return JSON.stringify({
      kind: "stream",
      stream: {
        request_id: typeof payload.request_id === "string" ? payload.request_id : undefined,
        character_id: typeof envelope.character_id === "string" ? envelope.character_id : undefined,
        session_id: typeof envelope.session_id === "string" ? envelope.session_id : undefined,
        sequence,
        chunk: typeof payload.chunk === "string" ? payload.chunk : "",
        done: false
      }
    });
  }

  return JSON.stringify({
    kind: "event",
    event: {
      ...envelope,
      request_id: typeof payload.request_id === "string"
        ? payload.request_id
        : envelope.request_id,
      payload
    }
  });
}

function createEventSignal(eventApi) {
  const subscriptions = new Map();

  return {
    connect(handler) {
      if (typeof handler !== "function" || subscriptions.has(handler)) return;

      const entry = { cancelled: false, unlisten: null };
      subscriptions.set(handler, entry);

      Promise.resolve(eventApi.listen(EVENT_NAME, event => {
        if (!entry.cancelled) {
          handler(normalizeEvent(event?.payload));
        }
      })).then(unlisten => {
        if (entry.cancelled) {
          unlisten();
        } else {
          entry.unlisten = unlisten;
        }
      }).catch(() => {
        subscriptions.delete(handler);
      });
    },

    disconnect(handler) {
      const entry = subscriptions.get(handler);
      if (!entry) return;
      entry.cancelled = true;
      entry.unlisten?.();
      subscriptions.delete(handler);
    }
  };
}

/**
 * Installs a temporary QWebChannel-shaped facade over the narrow Tauri IPC command
 * and EventHub event. Existing Qt-provided bridges always retain precedence.
 */
export function installTauriCompatibilityBridge() {
  if (typeof window === "undefined" || window.kiraBridge?.dispatch) return false;

  const tauri = window.__TAURI__;
  const invoke = tauri?.core?.invoke;
  const eventApi = tauri?.event;
  if (typeof invoke !== "function" || typeof eventApi?.listen !== "function") return false;

  const dispatch = (rawRequest, callback) => {
    const pending = Promise.resolve().then(() =>
      invoke("kira_host_dispatch", { rawJson: rawRequest })
    );

    if (typeof callback !== "function") return pending;

    return pending.then(
      value => {
        const rawResponse = responseText(value);
        try { callback(rawResponse); } catch { /* Preserve the IPC result. */ }
        return rawResponse;
      },
      () => {
        const rawResponse = unavailableResponse(rawRequest);
        try { callback(rawResponse); } catch { /* Preserve the transport failure. */ }
        return rawResponse;
      }
    );
  };

  window.kiraBridge = {
    dispatch,
    eventReceived: createEventSignal(eventApi)
  };

  window.dispatchEvent(new Event("kira-qt-bridge-ready"));
  return true;
}
