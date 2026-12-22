import React, { useEffect, useMemo, useState } from "react";
import { SettingsWorkspace } from "@kira/settings";
import { createSettingsBridgeClient } from "@kira/settings/bridge-client";
import { call as callCore, subscribeEvents } from "../bridge/call.js";
import { GlassSurface } from "../glass/GlassSurface.jsx";
import { useI18n } from "@kira/i18n";

const copy = {
  fa: {
    title: "تنظیمات کیرا",
    unavailable: "تنظیمات زنده فقط در WebShell دسکتاپ و با اتصال Core در دسترس‌اند.",
    connectionFailed: "خواندن تنظیمات اولیه از Core ناموفق بود."
  },
  en: {
    title: "Kira settings",
    unavailable: "Live settings are available only in the desktop WebShell with a Core bridge.",
    connectionFailed: "Could not read the initial settings from Core."
  }
};

// Every schema group is visible; dedicated pages may provide shortcuts but must not hide settings.
const VISIBLE_GROUPS = ["appearance", "assistant", "characters", "connections", "eye", "skills", "voice", "help"];
// Language and text size live in the slim bar above the settings, so they are not repeated in the list.
const HIDDEN_KEYS = new Set(["ui_font_scale", "ui_lang",
  "appearance.background_color", "appearance.brightness", "appearance.glow", "appearance.transparency", "appearance.glass_tier",
  "ui_high_contrast", "ui_reduce_transparency", "ui_reduce_motion", "ui_engine", "window_effect",
  "assistant_name", "ollama_url", "model", "persona", "web_fallback", "web_depth",
  "character_notes", "character_resources",
  "desktop_vision_ocr_enabled", "vision_ocr_in_game_mode",
  "active_character_id", "google_api_key", "tavily_api_key", "desktop_pointer_tolerance_px",
  "local_asr_partial_preview", "realtime_asr_enabled", "whisper_model", "default_tts_backend", "kitten_model",
  "follow_strength", "motion_strength", "body_control", "memory_context_limit", "memory_top_k",
  "embedding_backend", "embedding_model", "embedding_provider", "model_filter_mode", "model_prices", "usage_limits",
  "active_modes", "brain_mode", "brain_reflection", "brain_memory_writer", "minimal_thinking",
  "role_minimal_thinking.surface", "role_minimal_thinking.deep", "role_minimal_thinking.reflection",
  "role_minimal_thinking.memory", "mcp_mode", "tools_max_rounds", "agent_max_steps", "agent_max_replans"]);
const REGROUP = {
  start_with_windows: "appearance", always_on_top: "appearance", minimize_to_tray: "appearance", close_to_tray: "appearance"
};
const simplifySpecs = specs => specs.filter(spec => !HIDDEN_KEYS.has(spec.key))
  .map(spec => REGROUP[spec.key] ? { ...spec, group: REGROUP[spec.key] } : spec);
const simplifyClient = client => ({
  ...client,
  catalog: async () => simplifySpecs(await client.catalog()),
  search: async (...args) => simplifySpecs(await client.search(...args))
});

export default function SettingsPage({ lang = "en" }) {
  const [client, setClient] = useState(null);
  const [domainClient, setDomainClient] = useState(null);
  const [characterId, setCharacterId] = useState(undefined);
  const [error, setError] = useState("");
  const { setLocale } = useI18n();
  const t = copy[lang] ?? copy.en;
  const simpleClient = useMemo(() => (client ? simplifyClient(client) : null), [client]);

  useEffect(() => {
    let active = true;
    let unlisten;
    const settingsClient = createSettingsBridgeClient((command, payload, scope) =>
      callCore(command, payload, scope));
    const domainApi = { call: (command, payload = {}) => callCore(command, payload) };
    setClient(settingsClient);
    setDomainClient(domainApi);
    setError("");

    void subscribeEvents(rawEvent => {
      try {
        const normalized = JSON.parse(rawEvent);
        const event = normalized?.kind === "event" ? normalized.event : normalized;
        if (event?.event_type !== "settings_changed") return;
        window.dispatchEvent(new CustomEvent("kira-settings-changed", { detail: event }));
      } catch { /* Ignore malformed or unrelated Host events. */ }
    }).then(stop => {
      if (active) unlisten = stop;
      else stop();
    }).catch(() => {});

    void settingsClient.get(["active_character_id", "ui_lang"]).then(snapshot => {
      if (!active) return;
      const value = snapshot.active_character_id;
      setCharacterId(typeof value === "string" && value.trim() ? value : "kira");
      if (snapshot.ui_lang === "fa" || snapshot.ui_lang === "en") setLocale(snapshot.ui_lang);
    }).catch(() => {
      if (active) setError(t.connectionFailed);
    });

    return () => {
      active = false;
      unlisten?.();
    };
  }, [t.connectionFailed, setLocale]);

  if (!client || !domainClient) {
    return <section className="preview-page" aria-live="polite">
      <GlassSurface className="preview-card">
        <h1>{t.title}</h1>
        <p>{t.unavailable}</p>
      </GlassSurface>
    </section>;
  }

  return <section className="settings-page">
    {error && <p className="settings-page__error" role="alert">{error}</p>}
    <SettingsWorkspace client={simpleClient} domainClient={domainClient} characterId={characterId} visibleGroups={/** @type {any} */ (VISIBLE_GROUPS)} initialGroup="appearance" />
  </section>;
}
