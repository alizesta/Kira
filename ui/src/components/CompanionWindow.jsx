import { tauriApi } from "../platform/native-platform.js";
import React, { useEffect, useState } from "react";
import { subscribeEvents } from "../bridge/call.js";
import { createIslandReply, createReplyCollector, toastText } from "./island-reply.js";
import { listenLiveReplies } from "./live-island.js";
import { listenVisionState } from "./vision-indicator.js";

// The second window shows the island reply and the vision cat; it stays hidden otherwise.
const Cat = ({ eyes }) => <svg className={"kira-cat is-" + eyes} viewBox="0 0 32 22" role="img" aria-label={"Kira vision: " + eyes}>
  <path className="kira-cat-head" d="M4 1 11 5.5Q16 4 21 5.5L28 1 29 11Q29 21 16 21T3 11Z" />
  {eyes === "closed"
    ? <path className="kira-cat-lids" d="M8 12.5h6M18 12.5h6" />
    : <g className="kira-cat-eyes">
        <ellipse cx="11" cy="12" rx="3" ry="3.4" /><ellipse cx="21" cy="12" rx="3" ry="3.4" />
        <circle className="kira-cat-glint" cx="12.2" cy="10.6" r="1.1" /><circle className="kira-cat-glint" cx="22.2" cy="10.6" r="1.1" />
      </g>}
</svg>;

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
    {island?.bar && !island.error && <div className="kira-cat-bar"><Cat eyes={island.eyes} /></div>}
    {island && (!island.bar || island.error) && <div className={"kira-island" + (island.leaving ? " kira-island--leaving" : "") + (island.error ? " is-error" : "")} role="status">
      {island.eyes ? <Cat eyes={island.eyes} /> : <span className="kira-island-dot" aria-hidden="true" />}
      <p dir="auto">{island.error || island.text}</p>
    </div>}
  </main>;
}
