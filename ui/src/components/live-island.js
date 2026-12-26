import { onVoiceEvents, pullVoiceEvents } from "../bridge/voice-events.js";
// Gemini Live transcripts for the island. The main window owns the voice bridge, so it reads them
// and hands each finished answer to the island window.
import { isGeminiLiveReady } from "../chat/live-status.js";

const CHANNEL = "kira.island";

const MARK_MS = 10000;

// The marker text the island understands, from a desktop_mark_screen call.
function markOf(args) {
  const { x1, y1, x2, y2, cx, cy, width, height } = args ?? {};
  if (cx !== undefined && cy !== undefined) return `[[px:${cx},${cy},${width ?? 0},${height ?? 0}]]`;
  if (x2 === undefined || y2 === undefined) return `[[at:${x1},${y1}]]`;
  return `[[box:${x1},${y1},${x2},${y2}]]`;
}

// `state` keeps the last mark so the spoken answer that follows it stays beside the same spot.
export function liveReplies(result, state = {}, now = Date.now()) {
  return (result?.events ?? []).flatMap(event => {
    if (event?.kind !== "live") return [];
    try {
      const { type, details } = JSON.parse(event.message);
      const show = (label, mark) => {
        state.mark = mark;
        state.at = now;
        return `${String(label || "").trim() || "👇"} ${mark}`;
      };
      // A named target is resolved by the host, which then sends its own "mark" event.
      if (type === "sources") {
        state.sources = [...new Set([...(state.sources ?? []), ...(details?.items ?? []).map(item => item.title)])].slice(0, 3);
        return [];
      }
      if (type === "mark") return details?.mark ? [show(details.label, details.mark)] : [];
      if (type === "tool_call") {
        return (details?.functionCalls ?? [])
          .filter(call => call?.name === "desktop_mark_screen" && !call.args?.target)
          .map(call => show(call.args?.label, markOf(call.args)));
      }
      const text = type === "transcript" && details?.role === "assistant" ? String(details.text || "").trim() : "";
      if (!text) return [];
      const mark = state.mark && now - state.at < MARK_MS ? " " + state.mark : "";
      state.mark = null;
      const sources = state.sources?.length ? `\n🔗 ${state.sources.join(" · ")}` : "";
      state.sources = [];
      return [text + sources + mark];
    } catch { return []; }
  });
}

export function forwardLiveReplies(call, channel = new BroadcastChannel(CHANNEL)) {
  let live = false;
  let ticks = 0;
  let busy = false;
  const state = {};
  onVoiceEvents(result => liveReplies(result, state).forEach(text => channel.postMessage(text)));
  return setInterval(async () => {
    if (busy) return;
    busy = true;
    try {
      // Reading events empties the queue, so leave it alone unless Live is running.
      if (ticks++ % 4 === 0) live = isGeminiLiveReady(await call("voice.status", {}));
      if (live) await pullVoiceEvents(call, 64);
    } catch { /* the core is not ready; the next tick retries */ }
    busy = false;
  }, 500);
}

export function listenLiveReplies(show) {
  const channel = new BroadcastChannel(CHANNEL);
  channel.onmessage = ({ data }) => show(data);
  return () => channel.close();
}
