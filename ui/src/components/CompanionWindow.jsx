import { tauriApi } from "../platform/native-platform.js";
import React, { useEffect, useState } from "react";
import { subscribeEvents } from "../bridge/call.js";
import { createIslandReply, createReplyCollector, toastText } from "./island-reply.js";
import { listenLiveReplies } from "./live-island.js";
import { listenVisionState } from "./vision-indicator.js";

// The second window shows the island reply and the live vision badge; it stays hidden otherwise.
const eye = state => state && state !== "disabled" &&
  <span className={"kira-vision-eye is-" + state} role="img" aria-label={"Real-time Vision: " + state} />;
export default function CompanionWindow() {
  const [island, setIsland] = useState(null);

  useEffect(() => {
    const tauri = tauriApi();
    if (!tauri?.window) return undefined;
    let active = true;
    let unlisten;
    const show = createIslandReply(tauri, setIsland);
    const stopLive = listenLiveReplies(text => show(toastText(text)));
    const stopVision = listenVisionState(state => show.setVision(state));
    void subscribeEvents(createReplyCollector(show))
      .then(stop => { if (active) unlisten = stop; else stop(); })
      .catch(() => {});
    return () => { active = false; unlisten?.(); stopLive(); stopVision(); };
  }, []);

  return <main className="kira-companion-window" data-kira-character="kira">
    {island?.badge && eye(island.vision)}
    {island && !island.badge && <div className={"kira-island" + (island.leaving ? " kira-island--leaving" : "")} role="status">
      <span className="kira-island-dot" aria-hidden="true" />
      <p dir="auto">{island.text}</p>
      {eye(island.vision)}
    </div>}
  </main>;
}
