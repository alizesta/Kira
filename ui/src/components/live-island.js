// Gemini Live transcripts for the island. The main window owns the voice bridge, so it reads them
// and hands each finished answer to the island window.
import { isGeminiLiveReady } from "../chat/live-status.js";

const CHANNEL = "kira.island";

export function liveReplies(result) {
  return (result?.events ?? []).flatMap(event => {
    if (event?.kind !== "live") return [];
    try {
      const { type, details } = JSON.parse(event.message);
      const text = type === "transcript" && details?.role === "assistant" ? String(details.text || "").trim() : "";
      return text ? [text] : [];
    } catch { return []; }
  });
}

export function forwardLiveReplies(call, channel = new BroadcastChannel(CHANNEL)) {
  let live = false;
  let ticks = 0;
  let busy = false;
  return setInterval(async () => {
    if (busy) return;
    busy = true;
    try {
      // Reading events empties the queue, so leave it alone unless Live is running.
      if (ticks++ % 4 === 0) live = isGeminiLiveReady(await call("voice.status", {}));
      if (live) liveReplies(await call("voice.events", { limit: 64 })).forEach(text => channel.postMessage(text));
    } catch { /* the core is not ready; the next tick retries */ }
    busy = false;
  }, 500);
}

export function listenLiveReplies(show) {
  const channel = new BroadcastChannel(CHANNEL);
  channel.onmessage = ({ data }) => show(data);
  return () => channel.close();
}
