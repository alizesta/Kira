import React, { useCallback, useEffect, useRef, useState } from "react";
import { AvatarSlot } from "./AvatarSlot.jsx";
import { Icon } from "./Icon.jsx";
import { getCurrentWindow } from "../platform/native-platform.js";
import { call as callCore } from "../bridge/call.js";

async function callHost(command, payload = {}, characterId) {
  return callCore(command, payload, characterId);
}

function listOf(value) {
  if (Array.isArray(value)) return value;
  if (!value || typeof value !== "object") return [];
  for (const key of ["items", "characters", "results"]) {
    if (Array.isArray(value[key])) return value[key];
  }
  return [];
}

function idOf(character) {
  return String(character?.id || character?.character_id || character?.slug || "").trim().toLowerCase();
}

export default function CompanionWindow() {
  const fa = document.documentElement.lang !== "en";
  const [character, setCharacter] = useState({ id: "kira", name: "Kira" });
  const [mood, setMood] = useState(null);
  const [voice, setVoice] = useState(null);
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState("");
  const refreshInFlight = useRef(false);
  const mountedRef = useRef(false);

  const refresh = useCallback(async () => {
    if (refreshInFlight.current) return;
    refreshInFlight.current = true;
    try {
      const [settingsResult, charactersResult, voiceResult] = await Promise.all([
        callHost("settings.get", { keys: ["active_character_id"] }),
        callHost("character.list", {}),
        callHost("voice.status", {})
      ]);
      if (!mountedRef.current) return;
      const settings = /** @type {any} */ (settingsResult)?.values || settingsResult || {};
      const characters = listOf(charactersResult);
      const activeId = String(settings.active_character_id || "kira").toLowerCase();
      const active = characters.find(item => idOf(item) === activeId);
      const selected = active
        ? { id: activeId, name: String(active.name || active.display_name || activeId) }
        : { id: activeId, name: activeId.charAt(0).toUpperCase() + activeId.slice(1) };
      const currentMood = await callHost("emotion.current", { character_id: activeId }, activeId).catch(() => null);
      if (!mountedRef.current) return;
      setCharacter(selected);
      setMood(currentMood);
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
    mountedRef.current = true;
    return () => { mountedRef.current = false; };
  }, []);

  useEffect(() => {
    void refresh();
    const interval = window.setInterval(() => {
      if (document.visibilityState === "visible") void refresh();
    }, 4000);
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

  const moodLabel = String(mood?.behavior || mood?.label || mood?.mood || mood?.state || (loading ? (fa ? "در حال بارگذاری…" : "Loading…") : (fa ? "آماده‌ام" : "Ready")));
  const voiceLabel = voice?.phase === "ready"
    ? (fa ? "مکالمه صوتی متصل" : "Voice connected")
    : voice?.phase === "opening"
      ? (fa ? "در حال اتصال صوت…" : "Connecting voice…")
      : (fa ? "آماده گفتگو" : "Ready to chat");

  return <main className="kira-companion-window" dir={fa ? "rtl" : "ltr"} data-kira-character={character.id || "kira"}>
    <section className="kira-companion-card">
      <header className="kira-companion-header" onMouseDown={beginDrag}>
        <div className="kira-companion-brand"><Icon name="sparkles" /><span>KIRA</span><small>{fa ? "همراه شناور" : "COMPANION"}</small></div>
        <div className="kira-companion-window-actions">
          <button type="button" onClick={() => void refresh()} aria-label={fa ? "به‌روزرسانی" : "Refresh"} title={fa ? "به‌روزرسانی" : "Refresh"}><Icon name="refresh-cw" /></button>
          <button type="button" onClick={hideCompanion} aria-label={fa ? "پنهان کردن همراه" : "Hide companion"} title={fa ? "پنهان کردن" : "Hide"}><Icon name="x" /></button>
        </div>
      </header>
      <div className="kira-companion-content">
        <AvatarSlot size="large" label={character.name} />
        <h1>{character.name}</h1>
        <p className="kira-companion-mood">{moodLabel}</p>
        <div className="kira-companion-presence"><span className="kira-companion-presence-dot" /><span>{voiceLabel}</span></div>
        {error && <p className="kira-companion-error" role="status">{error}</p>}
      </div>
      <footer className="kira-companion-footer">
        <button type="button" className="kira-companion-open" onClick={focusMain}>
          <Icon name="message-circle" /> {fa ? "باز کردن گفتگو" : "Open chat"}
        </button>
        <span className="kira-companion-drag-hint">{fa ? "برای جابه‌جایی بکش" : "Drag to move"}</span>
      </footer>
    </section>
  </main>;
}
