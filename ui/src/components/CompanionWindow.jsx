import { tauriApi } from "../platform/native-platform.js";
import React, { useEffect, useState } from "react";
import { subscribeEvents } from "../bridge/call.js";
import { createIslandReply, createReplyCollector, screenPoint, toastText } from "./island-reply.js";
import { listenLiveReplies } from "./live-island.js";
import { listenVisionState } from "./vision-indicator.js";

// The second window shows the island reply and the vision cat; it stays hidden otherwise.
// Same cat as the chat's typing indicator.
const Cat = ({ eyes }) => <svg className={"aone-cat is-" + eyes} viewBox="0 0 24 24" role="img" aria-label={"AOne vision: " + eyes}>
  <path d="M3 11V3.6c0-.8.9-1.1 1.4-.6L8.6 6.3c2.1-.6 4.7-.6 6.8 0L19.6 3c.5-.5 1.4-.2 1.4.6V11c0 5.5-3.8 9.6-9 9.6S3 16.5 3 11z" />
  <path className="aone-cat-fill" d="M11.2 15.6h1.6l-.8.9z" />
  <path className="aone-cat-mouth" d="M10.2 17.8c.7.5 1.3.4 1.8-.2.5.6 1.1.7 1.8.2" />
  {eyes === "closed"
    ? <path d="M6.7 11.6h3.4M13.9 11.6h3.4" />
    : <g className="aone-cat-eyes">
        <ellipse className="aone-cat-fill" cx="8.4" cy="11.6" rx="1.7" ry="2.2" /><ellipse className="aone-cat-fill" cx="15.6" cy="11.6" rx="1.7" ry="2.2" />
        <circle className="aone-cat-glint" cx="9" cy="10.7" r=".7" /><circle className="aone-cat-glint" cx="16.2" cy="10.7" r=".7" />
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
    const stopLive = listenLiveReplies(text => show(toastText(text.replace(/\[\[(?:at|box|px):[^\]]*\]\]/g, "")), screenPoint(text)));
    const stopVision = listenVisionState(state => show.setVision(state));
    void subscribeEvents(createReplyCollector(show))
      .then(stop => { if (active) unlisten = stop; else stop(); })
      .catch(() => {});
    return () => { active = false; unlisten?.(); stopLive(); stopVision(); };
  }, []);

  return <main className="aone-companion-window" data-aone-character="kira">
    {island?.bar && !island.error && <div className="aone-cat-bar"><Cat eyes={island.eyes} /></div>}
    {island?.point && !island.leaving && <span className={"aone-mark" + (island.point.w ? " is-box" : "")} aria-hidden="true" style={{
      left: island.point.x / 10 + "%", top: island.point.y / 10 + "%",
      ...(island.point.w && { width: island.point.w / 10 + "%", height: island.point.h / 10 + "%" })
    }} />}
    {island && (!island.bar || island.error) && <div className={"aone-island" + (island.leaving ? " aone-island--leaving" : "") + (island.error ? " is-error" : "") + (island.bubble ? " is-bubble " + (island.bubble.below ? "is-below" : "is-above") : "")} role="status"
      style={island.bubble && { left: island.bubble.left, top: island.bubble.top, "--arrow": island.bubble.arrow + "px" }}>
      {island.eyes ? <Cat eyes={island.eyes} /> : <span className="aone-island-dot" aria-hidden="true" />}
      <p dir="auto">{island.error || island.text}</p>
    </div>}
  </main>;
}
