// State of the island cat: Gemini Live plus real frame delivery, read from the Host runtime.
import { isGeminiLiveReady } from "../chat/live-status.js";

const CHANNEL = "aone.vision";
const SILENCE_MS = 8000;
const OFF = { on: false, eyes: "closed", error: "" };
const ERRORS = {
  "vision.capture_unavailable": "Screen capture is unavailable.",
  "vision.capture_busy": "Screen capture is busy.",
  "vision.capture_timeout": "Screen capture timed out.",
  "vision.privacy_denied": "Screen capture is blocked by privacy settings.",
  "vision.foreground_window_blocked": "This window is not allowed to be captured.",
  "vision.capture_monitor_mismatch": "The selected monitor was not found."
};

export function visionState(vision, voice, now = Date.now()) {
  const opening = voice?.opening === true;
  const ready = isGeminiLiveReady(voice);
  const running = vision?.running === true;
  const on = running || ready || opening;
  const failure = !opening && !ready && !voice?.active_route
    ? String(voice?.last_error_message || "").trim() : "";
  const code = String(vision?.last_error || "");
  const error = failure || (code && (ERRORS[code] || code));
  if (error) return { on, eyes: "error", error };
  if (opening) return { on, eyes: "connecting", error: "" };
  if (!running) return { on, eyes: "closed", error: "" };
  const sent = Number(vision.last_frame_sent_unix_ms || 0);
  const limit = Math.max(3 * Number(vision.expected_frame_interval_ms || 0), 5000);
  return { on, eyes: ready && sent && now - sent <= limit ? "seeing" : "connecting", error: "" };
}

export function forwardVisionState(call, channel = new BroadcastChannel(CHANNEL)) {
  let busy = false;
  return setInterval(async () => {
    if (busy) return;
    busy = true;
    try {
      const [vision, voice] = await Promise.all([call("vision.live_status", {}), call("voice.status", {})]);
      channel.postMessage(visionState(vision, voice));
    } catch { /* silence makes the island drop the cat */ }
    busy = false;
  }, 500);
}

export function listenVisionState(show) {
  const channel = new BroadcastChannel(CHANNEL);
  let timer = 0;
  channel.onmessage = ({ data }) => {
    clearTimeout(timer);
    show(data);
    timer = setTimeout(() => show(OFF), SILENCE_MS);
  };
  return () => { clearTimeout(timer); channel.close(); };
}
