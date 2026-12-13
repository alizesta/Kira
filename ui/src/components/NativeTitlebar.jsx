import React, { useEffect, useState } from "react";
import { getCurrentWindow } from "../platform/native-platform.js";

const RESIZE_HANDLES = [
  ["n", "North"], ["s", "South"], ["e", "East"], ["w", "West"],
  ["ne", "NorthEast"], ["nw", "NorthWest"], ["se", "SouthEast"], ["sw", "SouthWest"]
];

export default function NativeTitlebar({ locale = "fa" }) {
  const [maximized, setMaximized] = useState(false);
  const fa = locale === "fa";

  useEffect(() => {
    const win = getCurrentWindow();
    if (!win) return undefined;
    let active = true;
    let unlisten;
    const refresh = async () => {
      try {
        const value = await win.isMaximized();
        if (active) setMaximized(value === true);
      } catch {
        // Ignore a final resize event during window teardown.
      }
    };
    void refresh();
    Promise.resolve(win.onResized(refresh)).then(stop => {
      if (active) unlisten = stop;
      else stop();
    }).catch(() => {});
    return () => {
      active = false;
      unlisten?.();
    };
  }, []);

  const win = getCurrentWindow();
  if (!win) return null;
  const invoke = method => {
    if (typeof method === "function") void Promise.resolve(method()).catch(() => {});
  };

  return <>
    <header className="kira-titlebar" onDoubleClick={event => {
      if (/** @type {Element} */ (event.target).closest("button")) return;
      invoke(() => win?.toggleMaximize());
    }}>
      <div className="kira-titlebar-brand" data-tauri-drag-region>
        <span aria-hidden="true">◈</span> KIRA
      </div>
      <div className="kira-titlebar-drag" data-tauri-drag-region />
      <div className="kira-titlebar-actions">
        <button type="button" onClick={() => invoke(() => window.kiraShell?.minimizeToTray ? window.kiraShell.minimizeToTray() : win.minimize())}
          title={fa ? "کمینه" : "Minimize"} aria-label={fa ? "کمینه" : "Minimize"}>—</button>
        <button type="button" onClick={() => invoke(() => win?.toggleMaximize())}
          title={maximized ? (fa ? "بازگردانی" : "Restore") : (fa ? "بزرگ‌نمایی" : "Maximize")}
          aria-label={maximized ? (fa ? "بازگردانی" : "Restore") : (fa ? "بزرگ‌نمایی" : "Maximize")}>
          {maximized ? "❐" : "□"}
        </button>
        <button className="is-close" type="button" onClick={() => invoke(() => win?.close())}
          title={fa ? "بستن" : "Close"} aria-label={fa ? "بستن" : "Close"}>×</button>
      </div>
    </header>
    <div className="kira-resize-handles" aria-hidden="true">
      {RESIZE_HANDLES.map(([edge, direction]) => <div key={edge}
        className={"kira-resize-handle " + edge}
        onMouseDown={event => {
          if (event.button !== 0 || !win) return;
          event.preventDefault();
          invoke(() => win.startResizeDragging(direction));
        }} />)}
    </div>
  </>;
}
