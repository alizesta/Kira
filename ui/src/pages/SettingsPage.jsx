import React, { useEffect, useMemo, useState } from "react";
import { SettingsWorkspace } from "@kira/settings";
import { createBridgeSettingsClient } from "@kira/settings/bridge-client";
import { createQWebChannelDomainClient } from "@kira/settings/domain-client";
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
const VISIBLE_GROUPS = ["appearance", "assistant", "characters", "connections", "eye", "news", "preferences", "skills", "voice", "help"];
// Language and text size live in the slim bar above the settings, so they are not repeated in the list.
const HIDDEN_KEYS = new Set(["ui_font_scale", "ui_lang"]);
const REGROUP = {
  start_with_windows: "appearance", always_on_top: "appearance", minimize_to_tray: "appearance", close_to_tray: "appearance",
  web_search: "connections", image_search: "connections"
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
    let connectedBridge = null;
    let onEvent = null;

    const connect = () => {
      const bridge = window.kiraBridge;
      if (!bridge || typeof bridge.dispatch !== "function" || bridge === connectedBridge) return;
      connectedBridge = bridge;

      if (connectedBridge && onEvent) connectedBridge.eventReceived?.disconnect?.(onEvent);
      connectedBridge = bridge;
      onEvent = rawEvent => {
        try {
          const normalized = typeof rawEvent === "string" ? JSON.parse(rawEvent) : rawEvent;
          const event = normalized?.kind === "event" ? normalized.event : normalized;
          if (event?.event_type !== "settings_changed") return;
          window.dispatchEvent(new CustomEvent("kira-settings-changed", { detail: event }));
        } catch { /* Ignore malformed or unrelated bridge events. */ }
      };
      bridge.eventReceived?.connect?.(onEvent);

      const settingsClient = createBridgeSettingsClient(bridge);
      setClient(settingsClient);
      setDomainClient(createQWebChannelDomainClient(bridge));
      setError("");
      void settingsClient.get(["active_character_id", "ui_lang"]).then(snapshot => {
        if (active) {
          const value = snapshot.active_character_id;
          setCharacterId(typeof value === "string" && value.trim() ? value : "kira");
          if (snapshot.ui_lang === "fa" || snapshot.ui_lang === "en") setLocale(snapshot.ui_lang);
        }
      }).catch(() => {
        if (active) setError(t.connectionFailed);
      });
    };

    window.addEventListener("kira-bridge-ready", connect);
    connect();
    return () => {
      active = false;
      window.removeEventListener("kira-bridge-ready", connect);
      if (connectedBridge && onEvent) connectedBridge.eventReceived?.disconnect?.(onEvent);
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
    <SettingsWorkspace client={simpleClient} domainClient={domainClient} characterId={characterId} visibleGroups={VISIBLE_GROUPS} initialGroup="appearance" />
  </section>;
}
