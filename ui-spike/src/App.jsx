import React, { lazy, Suspense, useEffect, useState } from "react";
import { AvatarSlot } from "./components/AvatarSlot.jsx";
import { PAGE_REGISTRY, resolvePage } from "./navigation/pageRegistry.js";
import { GlassSurface } from "./glass/GlassSurface.jsx";
import { GlassSwitch, GlassSegmented } from "@kira/glass";
import { I18nProvider, useI18n } from "@kira/i18n";
import { createQWebChannelSettingsClient } from "@kira/settings/bridge-client";
import ChatWorkspace from "./chat/ChatWorkspace.jsx";

const PreviewPage = lazy(() => import("./pages/PreviewPage.jsx"));
const SettingsPage = lazy(() => import("./pages/SettingsPage.jsx"));
const VoicePage = lazy(() => import("./pages/VoicePage.jsx"));

const words = {
  fa: { title: "کیرا", subtitle: "همراه هوشمند تو", chat: "گفت‌وگو", memories: "حافظه", voice: "صدا", settings: "تنظیمات", language: "زبان", core: "هسته" },
  en: { title: "Kira", subtitle: "Your intelligent companion", chat: "Chat", memories: "Memories", voice: "Voice", settings: "Settings", language: "Language", core: "Core" }
};

const fontScaleOptions = [
  { value: "100", label: "100%" },
  { value: "110", label: "110%" },
  { value: "125", label: "125%" },
  { value: "150", label: "150%" }
];

function AppContent() {
  const {
    locale, setLocale,
    highContrast, setHighContrast,
    reduceTransparency, setReduceTransparency,
    reduceMotion, setReduceMotion,
    fontScale, setFontScale
  } = useI18n();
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
    let nativeLifecycleActive = false;
    const activateNativePage = () => {
      if (!window.kiraShell?.notifyPageLifecycle) return;
      window.kiraShell.notifyPageLifecycle(activePage, true);
      nativeLifecycleActive = true;
    };
    const nativeNavigate = event => {
      const pageId = event.detail?.pageId;
      if (resolvePage(pageId)) setActivePage(pageId);
    };
    window.addEventListener("kira-shell-navigate", nativeNavigate);
    window.addEventListener("kira-qt-bridge-ready", activateNativePage);
    window.dispatchEvent(new CustomEvent("kira-page-activated", { detail: { pageId: activePage } }));
    activateNativePage();
    return () => {
      window.removeEventListener("kira-shell-navigate", nativeNavigate);
      window.removeEventListener("kira-qt-bridge-ready", activateNativePage);
      window.dispatchEvent(new CustomEvent("kira-page-deactivated", { detail: { pageId: activePage } }));
      if (nativeLifecycleActive) window.kiraShell?.notifyPageLifecycle(activePage, false);
    };
  }, [activePage]);

  const navigate = pageId => {
    if (!resolvePage(pageId)) return;
    setActivePage(pageId);
    const navigation = window.kiraShell?.navigate(pageId);
    if (navigation && typeof navigation.catch === "function") {
      void navigation.catch(() => {});
    }
  };

  return <main className="app kira-app" dir={fa ? "rtl" : "ltr"}>
    <div className="backdrop" data-glisse-backdrop><i className="orb a" /><i className="orb b" /><i className="grid" /></div>
    <header className="top">
      <div className="top-actions">
        <span className="live" />
        {labels.core}
        <details className="kira-accessibility-menu">
          <summary>{fa ? "دسترس‌پذیری" : "Accessibility"}</summary>
          <div className="kira-accessibility-menu__panel">
            <GlassSwitch checked={highContrast} onChange={setHighContrast}
              label={fa ? "کنتراست بالا" : "High contrast"} />
            <GlassSwitch checked={reduceTransparency} onChange={setReduceTransparency}
              label={fa ? "کاهش شفافیت" : "Reduce transparency"} />
            <GlassSwitch checked={reduceMotion} onChange={setReduceMotion}
              label={fa ? "کاهش حرکت" : "Reduce motion"} />
            <GlassSegmented label={fa ? "اندازه متن" : "Text size"} value={String(fontScale)}
              options={fontScaleOptions} onChange={value => {
                const scale = Number(value);
                if (scale === 100 || scale === 110 || scale === 125 || scale === 150) setFontScale(scale);
              }} />
          </div>
        </details>
        <button className="kira-language-toggle" type="button" onClick={() => setLocale(fa ? "en" : "fa")}>
          {labels.language}: {fa ? "FA" : "EN"}
        </button>
      </div>
    </header>

    <div className={"layout kira-ref-layout" + (activePage === "chat" ? " layout--chat" : "")} dir="ltr">
      <GlassSurface className="nav kira-side" role="navigation" aria-label={fa ? "ناوبری اصلی" : "Main navigation"}>
        <div className="kira-side-brand"><strong>KIRA ✦</strong><small>{labels.subtitle}</small></div>
        {[["chat", "✉", labels.chat], ["voice", "✆", labels.voice], ["memories", "♡", labels.memories]].map(([id, icon, label]) =>
          <button key={id} type="button" className={activePage === id ? "selected" : ""} aria-current={activePage === id ? "page" : undefined} onClick={() => navigate(id)}>
            <span>{icon}</span><small>{label}</small>{PAGE_REGISTRY[id].status !== "available" && <i>Preview</i>}
          </button>)}
        <button type="button" onClick={() => { navigate("chat"); setTimeout(() => window.dispatchEvent(new Event("kira-open-journal")), 60); }}>
          <span>▤</span><small>{fa ? "ژورنال" : "Journal"}</small>
        </button>
        <button type="button" className={activePage === "settings" ? "selected" : ""} aria-current={activePage === "settings" ? "page" : undefined} onClick={() => navigate("settings")}>
          <span>⚙</span><small>{labels.settings}</small>
        </button>
        <div className="kira-side-people">
          <h4>{fa ? "افراد" : "Quick People"}</h4>
          {["Kira", "Ren", "Mika"].map(name => <button key={name} type="button"
            onClick={() => { navigate("chat"); window.dispatchEvent(new CustomEvent("kira-select-character", { detail: { id: name.toLowerCase() } })); }}>
            <AvatarSlot size="small" label={name} /><small>{name}</small>
          </button>)}
        </div>
      </GlassSurface>

      {activePage === "chat" ? <ChatWorkspace locale={locale} /> :
        activePage === "settings" ? <Suspense fallback={<div className="preview-page">Loading…</div>}><SettingsPage lang={locale} /></Suspense> :
        activePage === "voice" ? <Suspense fallback={<div className="preview-page">Loading…</div>}><VoicePage /></Suspense> :
        <Suspense fallback={<div className="preview-page">Loading…</div>}><PreviewPage page={PAGE_REGISTRY[activePage]} lang={locale} /></Suspense>}
    </div>
  </main>;
}

export default function App() {
  return <I18nProvider initialLocale="fa"><AppContent /></I18nProvider>;
}
