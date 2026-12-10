import React, { useCallback, useEffect, useRef, useState } from "react";
import { AvatarSlot } from "../components/AvatarSlot.jsx";
import { Icon } from "../components/Icon.jsx";
import { call } from "../bridge/call.js";
import { GlassButton, GlassPanel } from "@kira/glass";
import { useI18n } from "@kira/i18n";

function listOf(value) {
  if (Array.isArray(value)) return value;
  if (!value || typeof value !== "object") return [];
  for (const key of ["characters", "sessions", "conversations", "posts", "items"]) {
    if (Array.isArray(value[key])) return value[key];
  }
  return [];
}

function characterIdOf(item) {
  return String(item?.character_id || item?.id || item?.cid || "");
}

function moodSummary(value) {
  const state = value?.state && typeof value.state === "object" ? value.state : value || {};
  const label = state.label || state.mood || state.current_state || state.state;
  const focus = state.focus ?? state.focus_score ?? state.intensity;
  const bond = state.bond ?? state.bond_level ?? value?.bond ?? value?.bond_level;
  return {
    label: typeof label === "string" && label.trim() ? label : "—",
    focus: Number.isFinite(Number(focus)) ? Number(focus) : null,
    memoryCount: value?.memory_count != null && Number.isFinite(Number(value.memory_count)) ? Number(value.memory_count) : null,
    bond: bond != null && Number.isFinite(Number(bond)) ? Number(bond) : null
  };
}

export default function HomePage({ onSelectCharacter }) {
  const { locale } = useI18n();
  const fa = locale === "fa";
  const [state, setState] = useState({ loading: true, error: "", characters: [], refreshedAt: null });
  const [actionMessage, setActionMessage] = useState("");
  const mountedRef = useRef(false);

  useEffect(() => {
    mountedRef.current = true;
    return () => { mountedRef.current = false; };
  }, []);

  const load = useCallback(async () => {
    setState(current => ({ ...current, loading: true, error: "" }));
    try {
      if (!window.kiraBridge?.dispatch) throw new Error(fa ? "اتصال هسته در دسترس نیست." : "Kira Core is not connected.");
      const [characterResult, sessionResult] = await Promise.all([
        call("character.list", {}),
        call("session.list", {})
      ]);
      const sessions = listOf(sessionResult);
      const characters = await Promise.all(listOf(characterResult).map(async character => {
        const id = characterIdOf(character);
        if (!id) return null;
        const [emotionResult, conversationResult, newsResult] = await Promise.allSettled([
          call("emotion.current", { character_id: id }, id),
          call("chat.list_conversations", { character_id: id, statuses: ["active", "closed"] }, id),
          call("news.list", { character_id: id, limit: 3 }, id)
        ]);
        return {
          ...character,
          id,
          name: String(character.name || character.display_name || id),
          mood: emotionResult.status === "fulfilled" ? moodSummary(emotionResult.value) : null,
          conversationCount: conversationResult.status === "fulfilled" ? listOf(conversationResult.value).length : null,
          news: newsResult.status === "fulfilled" ? listOf(newsResult.value).slice(0, 3) : [],
          hasSession: sessions.some(session => characterIdOf(session) === id)
        };
      }));
      if (!mountedRef.current) return;
      setState({
        loading: false,
        error: "",
        characters: characters.filter(Boolean),
        refreshedAt: Date.now()
      });
    } catch (cause) {
      if (!mountedRef.current) return;
      setState(current => ({
        ...current,
        loading: false,
        error: cause instanceof Error ? cause.message : (fa ? "بارگذاری داشبورد ناموفق بود." : "Dashboard could not be loaded.")
      }));
    }
  }, [fa]);

  useEffect(() => {
    let active = true;
    const refresh = () => { if (active) void load(); };
    refresh();
    window.addEventListener("kira-qt-bridge-ready", refresh);
    return () => {
      active = false;
      window.removeEventListener("kira-qt-bridge-ready", refresh);
    };
  }, [load]);

  const readLatest = async character => {
    setActionMessage("");
    try {
      const conversations = await call("chat.list_conversations", {
        character_id: character.id,
        statuses: ["active", "closed"]
      }, character.id);
      const latest = listOf(conversations)[0];
      const conversationId = String(latest?.conversation_id || latest?.id || latest?.uuid || "");
      if (!conversationId) throw new Error(fa ? "گفتگویی برای خواندن وجود ندارد." : "No conversation is available to read.");
      const messages = await call("chat.get_messages", {
        character_id: character.id,
        conversation_id: conversationId,
        limit: 200
      }, character.id);
      const latestReply = listOf(messages).reverse().find(message =>
        String(message.role || "").toLowerCase() === "assistant" &&
        String(message.text || message.content || "").trim()
      );
      const text = String(latestReply?.text || latestReply?.content || "").trim();
      if (!text) throw new Error(fa ? "پاسخ قابل‌خواندنی پیدا نشد." : "No assistant reply was found.");
      await call("voice.speak", { character_id: character.id, text, test: false }, character.id);
      setActionMessage((fa ? "خواندن پاسخ " : "Read-aloud started for ") + character.name + (fa ? " شروع شد." : "."));
    } catch (cause) {
      setActionMessage(cause instanceof Error ? cause.message : (fa ? "خواندن پاسخ ناموفق بود." : "Read-aloud failed."));
    }
  };

  return <section className="kira-home-page" dir={fa ? "rtl" : "ltr"} aria-labelledby="kira-home-title">
    <header className="kira-home-header">
      <div>
        <p className="kira-home-eyebrow">{fa ? "وضعیت زنده هسته" : "LIVE CORE OVERVIEW"}</p>
        <h1 id="kira-home-title">{fa ? "خانه کیرا" : "Kira Home"}</h1>
        <p>{fa ? "وضعیت شخصیت‌ها و محتوای ثبت‌شده از هسته" : "Character state and published content from Core"}</p>
      </div>
      <GlassButton tone="neutral" onClick={() => void load()} disabled={state.loading}>
        <Icon name="refresh" size={16} /> {fa ? "به‌روزرسانی" : "Refresh"}
      </GlassButton>
    </header>

    {state.error && <div className="kira-home-error" role="alert">{state.error}</div>}
    {actionMessage && <div className="kira-home-status" role="status">{actionMessage}</div>}
    {state.loading && <p className="kira-home-loading" role="status">{fa ? "در حال دریافت اطلاعات واقعی از هسته…" : "Loading live Core data…"}</p>}

    {!state.loading && !state.error && <div className="kira-home-grid">
      {state.characters.map(character => <GlassPanel key={character.id} tier="flat" className="kira-home-character">
        <div className="kira-home-character__heading">
          <AvatarSlot label={character.id} size="large" />
          <div>
            <h2>{character.name}</h2>
            <p>{character.description || (fa ? "توضیحی ثبت نشده" : "No description recorded")}</p>
            <span className={character.hasSession ? "kira-home-presence is-active" : "kira-home-presence"}>
              <i aria-hidden="true" /> {character.hasSession ? (fa ? "نشست فعال" : "Active session") : (fa ? "بدون نشست فعال" : "No active session")}
            </span>
          </div>
        </div>
        <dl className="kira-home-metrics">
          <div><dt>{fa ? "حال‌وهوا" : "Mood"}</dt><dd>{character.mood?.label || "—"}</dd></div>
          <div><dt>{fa ? "تعداد گفتگو" : "Conversations"}</dt><dd>{character.conversationCount ?? "—"}</dd></div>
          <div><dt>{fa ? "حافظه‌ها" : "Memories"}</dt><dd>{character.mood?.memoryCount ?? "—"}</dd></div>
          {character.mood?.bond !== null && character.mood?.bond !== undefined &&
            <div><dt>{fa ? "پیوند" : "Bond"}</dt><dd>{character.mood.bond}</dd></div>}
          {character.mood?.focus !== null && character.mood?.focus !== undefined &&
            <div><dt>{fa ? "تمرکز" : "Focus"}</dt><dd>{character.mood.focus}</dd></div>}
        </dl>
        <div className="kira-home-actions">
          <GlassButton tone="accent" onClick={() => onSelectCharacter?.(character.id)}>
            <Icon name="chat" size={16} /> {fa ? "گفتگو" : "Open chat"}
          </GlassButton>
          <GlassButton tone="quiet" onClick={() => void readLatest(character)}>
            <Icon name="speaker" size={16} /> {fa ? "خواندن آخرین پاسخ" : "Read latest"}
          </GlassButton>
        </div>
        {character.news.length > 0 && <section className="kira-home-news" aria-label={fa ? "خبرهای ثبت‌شده" : "Published updates"}>
          <h3>{fa ? "تازه‌ها" : "Latest updates"}</h3>
          {character.news.map((item, index) => <article key={item.id || item.url || character.id + "-" + index}>
            <strong>{String(item.title || (fa ? "بدون عنوان" : "Untitled"))}</strong>
            {item.summary && <p>{String(item.summary)}</p>}
            {item.source && <small>{String(item.source)}</small>}
          </article>)}
        </section>}
      </GlassPanel>)}
    </div>}
    {!state.loading && !state.error && state.characters.length === 0 &&
      <p className="kira-home-empty">{fa ? "شخصیتی از هسته دریافت نشد." : "Core returned no characters."}</p>}
  </section>;
}
