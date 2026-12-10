import React, { lazy, Suspense, useEffect, useState } from "react";
import { AvatarSlot } from "./components/AvatarSlot.jsx";
import { NAVIGATION_ITEMS, PAGE_REGISTRY, resolvePage } from "./navigation/pageRegistry.js";
import { GlassSurface } from "./glass/GlassSurface.jsx";
import { GlassSegmented } from "@kira/glass";
import { I18nProvider, useI18n } from "@kira/i18n";
import { createQWebChannelSettingsClient } from "@kira/settings/bridge-client";
import { Icon, EMBLEM } from "./components/Icon.jsx";
import NativeTitlebar from "./components/NativeTitlebar.jsx";
import ChatWorkspace from "./chat/ChatWorkspace.jsx";

const MemoriesPage = lazy(() => import("./pages/MemoriesPage.jsx"));
const GalleryPage = lazy(() => import("./pages/GalleryPage.jsx"));
const PreviewPage = lazy(() => import("./pages/PreviewPage.jsx"));
const SettingsPage = lazy(() => import("./pages/SettingsPage.jsx"));
const VoicePage = lazy(() => import("./pages/VoicePage.jsx"));

const fontScaleOptions = [
  { value: "100", label: "100%" },
  { value: "110", label: "110%" },
  { value: "125", label: "125%" },
  { value: "150", label: "150%" }
];

function AppContent() {
  const {
    locale, setLocale,
    fontScale, setFontScale
  } = useI18n();
  const [activePage, setActivePage] = useState("chat");
  const [pendingChatCommand, setPendingChatCommand] = useState(null);
  const fa = locale === "fa";
  const activeNavigationPage = activePage === "home" ? "chat" : activePage;

  useEffect(() => {
    let active = true;
    const loadSavedLocale = () => {
      const bridge = window.kiraBridge;
      if (!bridge || typeof bridge.dispatch !== "function") return;
      const client = createQWebChannelSettingsClient(bridge);
      void client.get(["ui_lang"]).then(snapshot => {
        const values = snapshot?.values && typeof snapshot.values === "object" ? snapshot.values : snapshot;
        if (active && (values.ui_lang === "fa" || values.ui_lang === "en")) setLocale(values.ui_lang);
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

  useEffect(() => {
    if (activePage !== "chat" || !pendingChatCommand) return;
    window.dispatchEvent(new CustomEvent(pendingChatCommand.eventName, {
      detail: pendingChatCommand.detail
    }));
    setPendingChatCommand(null);
  }, [activePage, pendingChatCommand]);

  const navigate = pageId => {
    if (!resolvePage(pageId)) return;
    if (pageId !== "chat") setPendingChatCommand(null);
    setActivePage(pageId);
    const navigation = window.kiraShell?.navigate(pageId);
    if (navigation && typeof navigation.catch === "function") {
      void navigation.catch(() => {});
    }
  };

  return <main className="app kira-app" dir={fa ? "rtl" : "ltr"}>
    <div className="backdrop" data-glisse-backdrop><i className="orb a" /><i className="orb b" /><i className="grid" /></div>
    <NativeTitlebar locale={locale} />
    <div className={"layout kira-ref-layout" + (activePage === "chat" || activePage === "home" ? " layout--chat" : "")} dir="ltr">
      <GlassSurface className="nav kira-side" role="navigation" aria-label={fa ? "ناوبری اصلی" : "Main navigation"}>
        <div className="kira-side-brand"><strong><Icon name="cat" size={34} /> KIRA <Icon name="sparkle" size={18} /></strong><small>Your AI Companion</small></div>
        {NAVIGATION_ITEMS.map(item =>
          <button key={item.id} type="button"
            className={item.kind === "page" && activeNavigationPage === item.id ? "selected" : ""}
            aria-current={item.kind === "page" && activeNavigationPage === item.id ? "page" : undefined}
            onClick={() => {
              if (item.kind === "chat-action") {
                navigate("chat");
                setPendingChatCommand({ eventName: item.eventName });
              } else {
                navigate(item.id);
              }
            }}>
            <Icon name={item.icon} /><small dir="auto">{fa ? item.label.fa : item.label.en}</small>
          </button>)}
        <div id="kira-side-conversations" />
        <div className="kira-side-people">
          <h4>{fa ? "افراد" : "Quick People"}</h4>
          {["Kira", "Ren", "Mika"].map(name => <button key={name} type="button" data-character={name.toLowerCase()}
            onClick={() => { navigate("chat"); setPendingChatCommand({ eventName: "kira-select-character", detail: { id: name.toLowerCase() } }); }}>
            <AvatarSlot size="small" label={name} /><small>{name}<em><Icon name={EMBLEM[name.toLowerCase()]} /> {fa ? "آنلاین" : "Online"}</em></small>
          </button>)}
        </div>
      </GlassSurface>

      {activePage === "chat" || activePage === "home" ? <ChatWorkspace locale={locale} /> :
        activePage === "memories" ? <Suspense fallback={<div className="preview-page">Loading…</div>}><MemoriesPage lang={locale} /></Suspense> :
        activePage === "gallery" ? <Suspense fallback={<div className="preview-page">Loading…</div>}><GalleryPage lang={locale} /></Suspense> :
        activePage === "settings" ? <Suspense fallback={<div className="preview-page">Loading…</div>}><div className="kira-settings-wrap">
          <div className="kira-ui-prefs">
            <GlassSegmented label={fa ? "زبان" : "Language"} value={locale} options={[{ value: "fa", label: "فارسی" }, { value: "en", label: "English" }]} onChange={setLocale} />
            <GlassSegmented label={fa ? "اندازه متن" : "Text size"} value={String(fontScale)} options={fontScaleOptions} onChange={value => setFontScale(Number(value))} />
          </div>
          <SettingsPage lang={locale} /></div></Suspense> :
        activePage === "voice" ? <Suspense fallback={<div className="preview-page">Loading…</div>}><VoicePage /></Suspense> :
        <Suspense fallback={<div className="preview-page">Loading…</div>}><PreviewPage page={PAGE_REGISTRY[activePage]} lang={locale} /></Suspense>}
    </div>
  </main>;
}

export default function App() {
  return <I18nProvider initialLocale="fa"><AppContent /></I18nProvider>;
}
