const DEFAULT_TIMEOUT_MS = 90_000;
const DEFAULT_POLL_INTERVAL_MS = 200;

const record = value => value && typeof value === "object" && !Array.isArray(value) ? value : {};
const pause = ms => new Promise(resolve => setTimeout(resolve, ms));

function startupError(status, fallback) {
  const detail = String(status.last_error_detail || status.last_error_message || status.last_error_code || "").trim();
  return new Error(detail || fallback);
}

export function isGeminiLiveReady(value) {
  const status = record(value);
  return status.phase === "ready"
    && status.active_route === "gemini_live"
    && status.opening !== true;
}

export async function waitForGeminiLiveReady(call, options = {}) {
  const timeoutMs = Number.isFinite(options.timeoutMs) ? Math.max(0, options.timeoutMs) : DEFAULT_TIMEOUT_MS;
  const pollIntervalMs = Number.isFinite(options.pollIntervalMs)
    ? Math.max(1, options.pollIntervalMs)
    : DEFAULT_POLL_INTERVAL_MS;
  const now = typeof options.now === "function" ? options.now : Date.now;
  const sleep = typeof options.sleep === "function" ? options.sleep : pause;
  const deadline = now() + timeoutMs;
  let latest = {};

  while (now() < deadline) {
    latest = record(await call("voice.status"));
    if (isGeminiLiveReady(latest)) return latest;

    if (latest.active_route && latest.active_route !== "gemini_live") {
      throw new Error("A Local Voice session is active. Stop it before starting Gemini Live.");
    }
    if (latest.phase === "ready" && latest.opening !== true && !latest.active_route) {
      throw startupError(latest, "Gemini Live did not become ready.");
    }
    if (latest.phase === "stopping" || latest.phase === "stopped") {
      throw startupError(latest, "The Voice service stopped during Gemini Live startup.");
    }
    await sleep(Math.min(pollIntervalMs, Math.max(0, deadline - now())));
  }

  const seconds = Math.max(1, Math.ceil(timeoutMs / 1000));
  const unit = seconds === 1 ? "second" : "seconds";
  throw startupError(latest, `Gemini Live did not become ready within ${seconds} ${unit}.`);
}

/**
 * Reuse an existing ready Live session or start one through the same Host Voice
 * lifecycle used by the main chat. The caller must obtain owner consent before
 * invoking this when it will also start microphone capture.
 */
export async function ensureGeminiLiveSession(call, options = {}) {
  let status = record(await call("voice.status"));
  if (isGeminiLiveReady(status)) return { status, started: false };

  if (status.active_route && status.active_route !== "gemini_live") {
    throw new Error("A Local Voice session is active. Stop it before starting Gemini Live.");
  }

  let started = false;
  if (status.opening !== true) {
    if (status.phase !== "ready") {
      throw startupError(status, "The Voice service is not ready.");
    }
    await call("voice.update_settings", { values: { voice_engine: "gemini_live" } });
    const accepted = record(await call("voice.command", {
      operation: "start",
      route: "gemini_live"
    }));
    if (accepted.accepted !== true || accepted.opening !== true) {
      throw startupError(accepted, "The Host did not accept the Gemini Live startup request.");
    }
    started = true;
  }

  status = await waitForGeminiLiveReady(call, options);
  return { status, started };
}
