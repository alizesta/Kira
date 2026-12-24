// Live vision badge for the island. The state comes from the Host runtime, never from the Eye toggle.
import { isGeminiLiveReady } from "../chat/live-status.js";

const CHANNEL = "kira.vision";
const SILENCE_MS = 8000;

export function visionState(vision, voice, now = Date.now()) {
  if (!vision?.running) return "disabled";
  if (vision.last_error) return "error";
  const sent = Number(vision.last_frame_sent_unix_ms || 0);
  if (!isGeminiLiveReady(voice)) {
    if (voice?.opening === true) return sent ? "reconnecting" : "starting";
    return "stalled";
  }
  if (!sent) return "starting";
  const limit = Math.max(3 * Number(vision.expected_frame_interval_ms || 0), 5000);
  return now - sent <= limit ? "active" : "stalled";
}

export function forwardVisionState(call, channel = new BroadcastChannel(CHANNEL)) {
  let busy = false;
  return setInterval(async () => {
    if (busy) return;
    busy = true;
    try {
      const vision = await call("vision.live_status", {});
      channel.postMessage(visionState(vision, vision?.running ? await call("voice.status", {}) : null));
    } catch { /* silence makes the island drop the badge */ }
    busy = false;
  }, 1000);
}

export function listenVisionState(show) {
  const channel = new BroadcastChannel(CHANNEL);
  let timer = 0;
  channel.onmessage = ({ data }) => {
    clearTimeout(timer);
    show(data);
    timer = setTimeout(() => show("disabled"), SILENCE_MS);
  };
  return () => { clearTimeout(timer); channel.close(); };
}
