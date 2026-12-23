import { tauriApi } from "../platform/native-platform.js";
import React, { useEffect, useState } from "react";
import { subscribeEvents } from "../bridge/call.js";
import { createIslandReply, createReplyCollector } from "./island-reply.js";

// The second window only ever shows the island reply; it stays hidden otherwise.
export default function CompanionWindow() {
  const [island, setIsland] = useState(null);

  useEffect(() => {
    const tauri = tauriApi();
    if (!tauri?.window) return undefined;
    let active = true;
    let unlisten;
    void subscribeEvents(createReplyCollector(createIslandReply(tauri, setIsland)))
      .then(stop => { if (active) unlisten = stop; else stop(); })
      .catch(() => {});
    return () => { active = false; unlisten?.(); };
  }, []);

  return <main className="kira-companion-window" data-kira-character="kira">
    {island && <div className={"kira-island" + (island.leaving ? " kira-island--leaving" : "")} role="status">
      <span className="kira-island-dot" aria-hidden="true" />
      <p dir="auto">{island.text}</p>
    </div>}
  </main>;
}
