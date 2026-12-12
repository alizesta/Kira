import React, { lazy, Suspense, useEffect, useState } from "react";
import { AvatarSlot } from "./components/AvatarSlot.jsx";
import { NAVIGATION_ITEMS, resolvePage } from "./navigation/pageRegistry.js";
import { GlassSurface } from "./glass/GlassSurface.jsx";
import { GlassSegmented } from "@kira/glass";
import { I18nProvider, useI18n } from "@kira/i18n";
import { createBridgeSettingsClient } from "@kira/settings/bridge-client";
import { Icon, EMBLEM } from "./components/Icon.jsx";
import NativeTitlebar from "./components/NativeTitlebar.jsx";
import ChatWorkspace from "./chat/ChatWorkspace.jsx";
const CompanionWindow = lazy(() => import("./components/CompanionWindow.jsx"));

const HomePage = lazy(() => import("./pages/HomePage.jsx"));
const AIWUPage = lazy(() => import("./pages/AIWUPage.jsx"));
const MemoriesPage = lazy(() => import("./pages/MemoriesPage.jsx"));
const GalleryPage = lazy(() => import("./pages/GalleryPage.jsx"));
const ProjectsPage = lazy(() => import("./pages/ProjectsPage.jsx"));
const SettingsPage = lazy(() => import("./pages/SettingsPage.jsx"));
const VoicePage = lazy(() => import("./pages/VoicePage.jsx"));

function readStoredPage() {
  try {
    const stored = window.localStorage.getItem("kira.ui.activePage");
    return resolvePage(stored)?.id ?? "chat";
  } catch {
    return "chat";
  }
}

function readStoredFontScale() {
  try {
    const stored = Number(window.localStorage.getItem("kira.ui.fontScale"));
    return [100, 110, 125, 150].includes(stored) ? stored : 100;
  } catch {
    return 100;
  }
}

function publishShellFeedback(kind, message) {
  window.dispatchEvent(new CustomEvent("kira-shell-feedback", { detail: { kind, message } }));
}

function ShellFeedbackRegion({ locale }) {
  const [feedback, setFeedback] = useState(null);
  const fa = locale === "fa";
  useEffect(() => {
    const receive = event => {
      const detail = event.detail;
      if (!detail || !["status", "success", "error"].includes(detail.kind)) return;
      if (typeof detail.message !== "string" || !detail.message.trim()) return;
      setFeedback({ kind: detail.kind, message: detail.message.slice(0, 320) });
    };
    window.addEventListener("kira-shell-feedback", receive);
    return () => window.removeEventListener("kira-shell-feedback", receive);
  }, []);
  if (!feedback) return null;
  return <div className={`kira-shell-feedback kira-shell-feedback--${feedback.kind}`}
    role={feedback.kind === "error" ? "alert" : "status"} aria-live={feedback.kind === "error" ? "assertive" : "polite"}>
    <span>{feedback.message}</span>
    <button type="button" onClick={() => setFeedback(null)} aria-label={fa ? "بستن پیام" : "Dismiss message"}>×</button>
  </div>;
}

class ShellErrorBoundary extends React.Component {
  constructor(props) {
    super(props);
    this.state = { failed: false };
  }
  static getDerivedStateFromError() {
    return { failed: true };
  }
  render() {
    if (!this.state.failed) return this.props.children;
    const fa = typeof document !== "undefined" && document.documentElement.lang === "fa";
    return <main className="kira-shell-fatal" role="alert">
      <h1>{fa ? "بخشی از رابط کاربری با خطا روبه‌رو شد" : "The interface encountered an error"}</h1>
      <p>{fa ? "اطلاعات حساس خطا نمایش داده نمی‌شود. می‌توانی رابط را دوباره بارگذاری کنی." : "Sensitive error details are hidden. You can retry rendering the interface."}</p>
      <button type="button" onClick={() => this.setState({ failed: false })}>{fa ? "تلاش دوباره" : "Try again"}</button>
    </main>;
  }
}

const fontScaleOptions = [
  { value: "100", label: "100%" },
  { value: "110", label: "110%" },
  { value: "125", label: "125%" },
  { value: "150", label: "150%" }
];

function AppContent() {
  const {
    locale, setLocale,
    fontScale, setFontScale,
    setHighContrast,
    setReduceTransparency,
    setReduceMotion
  } = useI18n();
  const [activePage, setActivePage] = useState(readStoredPage);
  const [pendingChatCommand, setPendingChatCommand] = useState(null);
  const fa = locale === "fa";
  const activeNavigationPage = activePage;
  useEffect(() => {
    try { window.localStorage.setItem("kira.ui.activePage", activePage); } catch { /* Storage can be unavailable in restricted WebViews. */ }
  }, [activePage]);

  useEffect(() => {
    try { window.localStorage.setItem("kira.ui.fontScale", String(fontScale)); } catch { /* Storage can be unavailable in restricted WebViews. */ }
  }, [fontScale]);

  useEffect(() => {
    let active = true;
    const loadSavedLocale = () => {
      const bridge = window.kiraBridge;
      if (!bridge || typeof bridge.dispatch !== "function") return;
      const client = createBridgeSettingsClient(bridge);
      void client.get(["ui_lang", "ui_font_scale", "ui_high_contrast", "ui_reduce_transparency", "ui_reduce_motion"]).then(snapshot => {
        const values = snapshot?.values && typeof snapshot.values === "object" ? snapshot.values : snapshot;
        if (!active) return;
        if (values.ui_lang === "fa" || values.ui_lang === "en") setLocale(values.ui_lang);
        if ([100, 110, 125, 150].includes(Number(values.ui_font_scale))) setFontScale(Number(values.ui_font_scale));
        if (typeof values.ui_high_contrast === "boolean") setHighContrast(values.ui_high_contrast);
        if (typeof values.ui_reduce_transparency === "boolean") setReduceTransparency(values.ui_reduce_transparency);
        if (typeof values.ui_reduce_motion === "boolean") setReduceMotion(values.ui_reduce_motion);
      }).catch(() => {});
    };
    window.addEventListener("kira-bridge-ready", loadSavedLocale);
    loadSavedLocale();
    return () => {
      active = false;
      window.removeEventListener("kira-bridge-ready", loadSavedLocale);
    };
  }, [setLocale, setFontScale, setHighContrast, setReduceTransparency, setReduceMotion]);

  useEffect(() => {
    let nativeLifecycleActive = false;
    const activateNativePage = () => {
      if (!window.kiraShell?.notifyPageLifecycle) return;
      Promise.resolve(window.kiraShell.notifyPageLifecycle(activePage, true)).catch(() => {
        publishShellFeedback("error", fa ? "وضعیت صفحه به میزبان دسکتاپ اعلام نشد." : "The desktop host did not accept the page lifecycle update.");
      });
      nativeLifecycleActive = true;
    };
    const nativeNavigate = event => {
      const pageId = event.detail?.pageId;
      if (resolvePage(pageId)) setActivePage(pageId);
    };
    window.addEventListener("kira-shell-navigate", nativeNavigate);
    window.addEventListener("kira-bridge-ready", activateNativePage);
    window.dispatchEvent(new CustomEvent("kira-page-activated", { detail: { pageId: activePage } }));
    activateNativePage();
    return () => {
      window.removeEventListener("kira-shell-navigate", nativeNavigate);
      window.removeEventListener("kira-bridge-ready", activateNativePage);
      window.dispatchEvent(new CustomEvent("kira-page-deactivated", { detail: { pageId: activePage } }));
      if (nativeLifecycleActive) {
        try { window.kiraShell?.notifyPageLifecycle?.(activePage, false); } catch { /* Ignore host teardown races. */ }
      }
    };
  }, [activePage, fa]);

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
    const nativeNavigate = window.kiraShell?.navigate;
    if (typeof nativeNavigate !== "function") return;
    try {
      const navigation = nativeNavigate(pageId);
      if (navigation && typeof navigation.catch === "function") {
        void navigation.catch(() => publishShellFeedback("error", fa ? "باز کردن این صفحه ناموفق بود." : "The desktop host could not navigate to this page."));
      }
    } catch {
      publishShellFeedback("error", fa ? "باز کردن این صفحه ناموفق بود." : "The desktop host could not navigate to this page.");
    }
  };

  return <main className="app kira-app" dir={fa ? "rtl" : "ltr"}>
    <div className="backdrop" data-glisse-backdrop><i className="orb a" /><i className="orb b" /><i className="grid" /></div>
    <NativeTitlebar locale={locale} />
    <ShellFeedbackRegion locale={locale} />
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

      {activePage === "aiwu" ? <Suspense fallback={<div className="preview-page">Loading…</div>}><AIWUPage /></Suspense> :
        activePage === "home" ? <Suspense fallback={<div className="preview-page">Loading…</div>}><HomePage onSelectCharacter={id => { navigate("chat"); setPendingChatCommand({ eventName: "kira-select-character", detail: { id } }); }} /></Suspense> :
        activePage === "chat" ? <ChatWorkspace locale={locale} /> :
        activePage === "memories" ? <Suspense fallback={<div className="preview-page">Loading…</div>}><MemoriesPage lang={locale} /></Suspense> :
        activePage === "projects" ? <Suspense fallback={<div className="preview-page">Loading…</div>}><ProjectsPage lang={locale} /></Suspense> :
        activePage === "gallery" ? <Suspense fallback={<div className="preview-page">Loading…</div>}><GalleryPage lang={locale} /></Suspense> :
        activePage === "settings" ? <Suspense fallback={<div className="preview-page">Loading…</div>}><div className="kira-settings-wrap">
          <div className="kira-ui-prefs">
            <GlassSegmented label={fa ? "زبان" : "Language"} value={locale} options={[{ value: "fa", label: "فارسی" }, { value: "en", label: "English" }]} onChange={setLocale} />
            <GlassSegmented label={fa ? "اندازه متن" : "Text size"} value={String(fontScale)} options={fontScaleOptions} onChange={value => setFontScale(Number(value))} />
          </div>
          <SettingsPage lang={locale} /></div></Suspense> :
        activePage === "voice" ? <Suspense fallback={<div className="preview-page">Loading…</div>}><VoicePage /></Suspense> :
        <main className="preview-page" role="alert">{fa ? "این مسیر در پوسته ثبت نشده است." : "This route is not registered in the desktop shell."}</main>}
    </div>
  </main>;
}

const isCompanionWindow = typeof window !== "undefined" &&
  new URLSearchParams(window.location.search).get("window") === "companion";

export default function App() {
  return <I18nProvider initialLocale="fa" initialFontScale={readStoredFontScale()}>
    <ShellErrorBoundary>{isCompanionWindow ? <Suspense fallback={null}><CompanionWindow /></Suspense> : <AppContent />}</ShellErrorBoundary>
  </I18nProvider>;
}
