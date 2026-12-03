import React, { useEffect, useState } from "react";
import { SettingsWorkspace } from "@kira/settings";
import { createQWebChannelSettingsClient } from "@kira/settings/bridge-client";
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

export default function SettingsPage({ lang = "en" }) {
  const [client, setClient] = useState(null);
  const [domainClient, setDomainClient] = useState(null);
  const [characterId, setCharacterId] = useState(undefined);
  const [error, setError] = useState("");
  const { setLocale } = useI18n();
  const t = copy[lang] ?? copy.en;

  useEffect(() => {
    let active = true;
    let connectedBridge = null;

    const connect = () => {
      const bridge = window.kiraBridge;
      if (!bridge || typeof bridge.dispatch !== "function" || bridge === connectedBridge) return;
      connectedBridge = bridge;

      const settingsClient = createQWebChannelSettingsClient(bridge);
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

    window.addEventListener("kira-qt-bridge-ready", connect);
    connect();
    return () => {
      active = false;
      window.removeEventListener("kira-qt-bridge-ready", connect);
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
    <SettingsWorkspace client={client} domainClient={domainClient} characterId={characterId} />
  </section>;
}
