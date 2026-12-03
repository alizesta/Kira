import React, { lazy, Suspense, useEffect, useState } from "react";
import { AvatarSlot } from "./components/AvatarSlot.jsx";
import { PAGE_REGISTRY, resolvePage } from "./navigation/pageRegistry.js";
import { GlassSurface } from "./glass/GlassSurface.jsx";
import { I18nProvider, useI18n } from "@kira/i18n";
import { createQWebChannelSettingsClient } from "@kira/settings/bridge-client";
import ChatWorkspace from "./chat/ChatWorkspace.jsx";

const PreviewPage = lazy(() => import("./pages/PreviewPage.jsx"));
const SettingsPage = lazy(() => import("./pages/SettingsPage.jsx"));

const words = {
  fa: { title: "کیرا", subtitle: "همراه هوشمند تو", chat: "گفت‌وگو", memories: "حافظه", voice: "صدا", settings: "تنظیمات", language: "زبان", core: "هسته" },
  en: { title: "Kira", subtitle: "Your intelligent companion", chat: "Chat", memories: "Memories", voice: "Voice", settings: "Settings", language: "Language", core: "Core" }
};

function AppContent() {
  const { locale, setLocale } = useI18n();
  const [activePage, setActivePage] = useState("chat");
  const fa = locale === "fa";
  const labels = words[locale];

  useEffect(() => {
    let active = true;
    const loadSavedLocale = () => {
      const bridge = window.kiraBridge;
      if (!bridge || typeof bridge.dispatch !== "function") return;
      const client = createQWebChannelSettingsClient(bridge);
      void client.get(["ui_lang"]).then(snapshot => {
        if (active && (snapshot.ui_lang === "fa" || snapshot.ui_lang === "en")) setLocale(snapshot.ui_lang);
      }).catch(() => {});
    };
    window.addEventListener("kira-qt-bridge-ready", loadSavedLocale);
    loadSavedLocale();
    return () => {
      active = false;
      window.removeEventListener("kira-qt-bridge-ready", loadSavedLocale);
    };
  }, [setLocale]);

  useEffect(() => {
    const nativeNavigate = event => {
      const pageId = event.detail?.pageId;
      if (resolvePage(pageId)) setActivePage(pageId);
    };
    window.addEventListener("kira-shell-navigate", nativeNavigate);
    window.dispatchEvent(new CustomEvent("kira-page-activated", { detail: { pageId: activePage } }));
    window.kiraShell?.notifyPageLifecycle(activePage, true);
    return () => {
      window.removeEventListener("kira-shell-navigate", nativeNavigate);
      window.dispatchEvent(new CustomEvent("kira-page-deactivated", { detail: { pageId: activePage } }));
      window.kiraShell?.notifyPageLifecycle(activePage, false);
    };
  }, [activePage]);

  const navigate = pageId => {
    if (!resolvePage(pageId)) return;
    setActivePage(pageId);
    window.kiraShell?.navigate(pageId);
  };

  return <main className="app kira-app" dir={fa ? "rtl" : "ltr"}>
    <div className="backdrop"><i className="orb a" /><i className="orb b" /><i className="grid" /></div>
    <header className="top">
      <div className="brand">
        <b className="logo">✧</b>
        <div><strong>{labels.title}</strong><small>{labels.subtitle}</small></div>
      </div>
      <div className="top-actions">
        <span className="live" />
        {labels.core}
        <button className="kira-language-toggle" type="button" onClick={() => setLocale(fa ? "en" : "fa")}>
          {labels.language}: {fa ? "FA" : "EN"}
        </button>
      </div>
    </header>

    <div className={"layout" + (activePage === "chat" ? " layout--chat" : "")}>
      <GlassSurface className="nav" aria-label={fa ? "ناوبری اصلی" : "Main navigation"}>
        <button className={activePage === "chat" ? "selected" : ""} aria-current={activePage === "chat" ? "page" : undefined} onClick={() => navigate("chat")}>
          ◉<small>{labels.chat}</small><i>{PAGE_REGISTRY.chat.status === "available" ? labels.core : "Preview"}</i>
        </button>
        <button className={activePage === "memories" ? "selected" : ""} aria-current={activePage === "memories" ? "page" : undefined} onClick={() => navigate("memories")}>
          ◇<small>{labels.memories}</small><i>Preview</i>
        </button>
        <button className={activePage === "voice" ? "selected" : ""} aria-current={activePage === "voice" ? "page" : undefined} onClick={() => navigate("voice")}>
          ♫<small>{labels.voice}</small><i>Preview</i>
        </button>
        <button className={activePage === "settings" ? "selected" : ""} aria-current={activePage === "settings" ? "page" : undefined} onClick={() => navigate("settings")}>
          ⚙<small>{labels.settings}</small><i>{PAGE_REGISTRY.settings.status === "available" ? labels.core : "Preview"}</i>
        </button>
        <AvatarSlot size="small" />
      </GlassSurface>

      {activePage === "chat" ? <ChatWorkspace locale={locale} /> :
        activePage === "settings" ? <Suspense fallback={<div className="preview-page">Loading…</div>}><SettingsPage lang={locale} /></Suspense> :
        <Suspense fallback={<div className="preview-page">Loading…</div>}><PreviewPage page={PAGE_REGISTRY[activePage]} lang={locale} /></Suspense>}
    </div>
    <footer><span>Kira</span><span>React · QtWebEngine · KiraBridge</span></footer>
  </main>;
}

export default function App() {
  return <I18nProvider initialLocale="fa"><AppContent /></I18nProvider>;
}
