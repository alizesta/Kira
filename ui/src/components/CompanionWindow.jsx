import React, { useCallback, useEffect, useRef, useState } from "react";
import { KiraMark } from "./KiraMark.jsx";
import { Icon } from "./Icon.jsx";
import { getCurrentWindow } from "../platform/native-platform.js";
import { call as callCore, subscribeEvents } from "../bridge/call.js";
import { createIslandReply, createReplyCollector } from "./island-reply.js";

async function callHost(command, payload = {}) {
  return callCore(command, payload);
}

export default function CompanionWindow() {
  const fa = document.documentElement.lang !== "en";
  const [voice, setVoice] = useState(null);
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState("");
  const [island, setIsland] = useState(null);
  const refreshInFlight = useRef(false);
  const mountedRef = useRef(false);

  const refresh = useCallback(async () => {
    if (refreshInFlight.current) return;
    refreshInFlight.current = true;
    try {
      const voiceResult = await callHost("voice.status", {});
      if (!mountedRef.current) return;
      setVoice(voiceResult);
      setError("");
    } catch (cause) {
      if (mountedRef.current) setError(cause instanceof Error ? cause.message : String(cause));
    } finally {
      refreshInFlight.current = false;
      if (mountedRef.current) setLoading(false);
    }
  }, []);
  useEffect(() => {
    const tauri = window.__TAURI__;
    if (!tauri?.window) return undefined;
    let active = true;
    let unlisten;
    void subscribeEvents(createReplyCollector(createIslandReply(tauri, setIsland)))
      .then(stop => { if (active) unlisten = stop; else stop(); })
      .catch(() => {});
    return () => { active = false; unlisten?.(); };
  }, []);

  useEffect(() => {
    mountedRef.current = true;
    return () => { mountedRef.current = false; };
  }, []);

  useEffect(() => {
    void refresh();
    const interval = window.setInterval(() => {
      if (document.visibilityState === "visible") void refresh();
    }, 30000);
    const onFocus = () => { void refresh(); };
    window.addEventListener("focus", onFocus);
    document.addEventListener("visibilitychange", onFocus);
    return () => {
      window.clearInterval(interval);
      window.removeEventListener("focus", onFocus);
      document.removeEventListener("visibilitychange", onFocus);
    };
  }, [refresh]);

  const beginDrag = event => {
    if (event.button !== 0 || event.target.closest("button,select")) return;
    const action = getCurrentWindow()?.startDragging?.();
    if (action && typeof action.catch === "function") {
      void action.catch(cause => setError(cause instanceof Error ? cause.message : String(cause)));
    }
  };

  const focusMain = () => {
    const action = window.kiraShell?.focusMainWindow?.();
    if (action && typeof action.catch === "function") {
      void action.catch(cause => setError(cause instanceof Error ? cause.message : String(cause)));
    }
  };

  const hideCompanion = () => {
    const action = window.kiraShell?.hideCompanion?.();
    if (action && typeof action.catch === "function") {
      void action.catch(cause => setError(cause instanceof Error ? cause.message : String(cause)));
    }
  };

  const voiceLabel = voice?.phase === "ready"
    ? (fa ? "مکالمه صوتی متصل" : "Voice connected")
    : voice?.phase === "opening"
      ? (fa ? "در حال اتصال صوت…" : "Connecting voice…")
      : (fa ? "آماده گفتگو" : "Ready to chat");

  if (island) {
    return <main className="kira-companion-window kira-companion-window--island" data-kira-character="kira">
      <div className={"kira-island" + (island.leaving ? " kira-island--leaving" : "")} role="status">
        <span className="kira-island-dot" aria-hidden="true" />
        <p dir="auto">{island.text}</p>
      </div>
    </main>;
  }

  return <main className="kira-companion-window" dir={fa ? "rtl" : "ltr"} data-kira-character="kira" data-phase={voice?.phase ?? "idle"}>
    <section className="kira-companion-card">
      <header className="kira-companion-header" onMouseDown={beginDrag}>
        <div className="kira-companion-brand"><span>Kira</span></div>
        <div className="kira-companion-window-actions">
          <button type="button" onClick={() => void refresh()} aria-label={fa ? "به‌روزرسانی" : "Refresh"} title={fa ? "به‌روزرسانی" : "Refresh"}><Icon name="refresh" /></button>
          <button type="button" onClick={hideCompanion} aria-label={fa ? "پنهان کردن همراه" : "Hide companion"} title={fa ? "پنهان کردن" : "Hide"}><Icon name="close" /></button>
        </div>
      </header>
      <div className="kira-companion-content">
        <KiraMark size="large" />
        <div className="kira-companion-presence"><span className="kira-companion-presence-dot" /><span>{voiceLabel}</span></div>
        {error && <p className="kira-companion-error" role="status">{error}</p>}
      </div>
      <footer className="kira-companion-footer">
        <button type="button" className="kira-companion-open" onClick={focusMain}>
          <Icon name="chat" /> {fa ? "باز کردن گفتگو" : "Open chat"}
        </button>
      </footer>
    </section>
  </main>;
}
