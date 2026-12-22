import React, { lazy, Suspense, useCallback, useEffect, useState } from "react";
import { AvatarSlot } from "./components/AvatarSlot.jsx";
import { NAVIGATION_ITEMS, resolvePage } from "./navigation/pageRegistry.js";
import { GlassSurface } from "./glass/GlassSurface.jsx";
import { GlassSegmented } from "@kira/glass";
import { I18nProvider, useI18n } from "@kira/i18n";
import { createSettingsBridgeClient } from "@kira/settings/bridge-client";
import { call as callCore, isTauriAvailable } from "./bridge/call.js";
import { Icon, EMBLEM } from "./components/Icon.jsx";
import PerformanceProbe from "./performance/PerformanceProbe.jsx";
import NativeTitlebar from "./components/NativeTitlebar.jsx";
const ChatWorkspace = lazy(() => import("./chat/ChatWorkspace.jsx"));
const CompanionWindow = lazy(() => import("./components/CompanionWindow.jsx"));

const HomePage = lazy(() => import("./pages/HomePage.jsx"));
const MemoriesPage = lazy(() => import("./pages/MemoriesPage.jsx"));
const GalleryPage = lazy(() => import("./pages/GalleryPage.jsx"));
const ProjectsPage = lazy(() => import("./pages/ProjectsPage.jsx"));
const SettingsPage = lazy(() => import("./pages/SettingsPage.jsx"));
const VoicePage = lazy(() => import("./pages/VoiceControlPage.jsx"));

function readStoredPage() {
  try {
    const stored = window.localStorage.getItem("kira.ui.activePage");
    return resolvePage(stored)?.id ?? "chat";
  } catch {
    return "chat";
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

function PageLoading({ fa }) {
  return <div className="preview-page" role="status" aria-live="polite">
    {fa ? "در حال بارگذاری…" : "Loading…"}
  </div>;
}

const fontScaleOptions = [
  { value: "100", label: "100%" },
  { value: "110", label: "110%" },
  { value: "125", label: "125%" },
  { value: "150", label: "150%" }
];

// The performance indicator is kept, but shown as a slim strip so it does not take the top of the shell.
const perfStripStyle = {
  width: "fit-content",
  maxWidth: 240,
  marginInlineStart: "auto",
  height: 22,
  maxHeight: 22,
  overflow: "hidden",
  fontSize: 11,
  lineHeight: "22px",
  padding: 0,
  margin: 0
};

// Short status line under each character's name. It rotates every three hours. Memory-based lines come later.
const PRESENCE_LINES = {
  kira: [["تنها نیستی.", "You are not alone."], ["امروز کنارت هستم.", "I am here with you today."], ["یه قهوه بخور و نفس بکش.", "Take a breath and a coffee."]],
  ren: [["همیشه یه راه پیدا می‌کنیم.", "We always find a way."], ["کمی استراحت کن.", "Rest a little."]],
  mika: [["دلم برای حرف زدن تنگ شده.", "I miss talking with you."], ["بیا یه چیز قشنگ بسازیم.", "Let's make something nice."]]
};
// Built-in line (rotates every three hours) used until the Core has written today's line.
function fallbackPresenceLine(id, fa) {
  const lines = PRESENCE_LINES[id] || [];
  if (lines.length === 0) return "";
  const slot = Math.floor(Date.now() / (3 * 60 * 60 * 1000));
  const pair = lines[slot % lines.length];
  return fa ? pair[0] : pair[1];
}

function presenceText(stored, id, fa) {
  const line = stored[id];
  return line ? (fa ? line.fa : line.en) : fallbackPresenceLine(id, fa);
}

const PRESENCE_IDS = ["kira", "ren", "mika"];
const PRESENCE_POLL_MS = 30 * 60 * 1000;
const PRESENCE_RETRY_MS = 20 * 1000;

/**
 * The Core rewrites each character's line once a day (presence.current). The first call after a
 * day starts the rewrite and returns the old line, so poll again shortly while it is running.
 * Without the Core, or when a read fails, the built-in line stays.
 */
function usePresenceLines() {
  const [lines, setLines] = useState({});
  useEffect(() => {
    if (!isTauriAvailable()) return undefined;
    let cancelled = false;
    let timer = 0;
    const load = async () => {
      let refreshing = false;
      await Promise.all(PRESENCE_IDS.map(async id => {
        try {
          const result = await callCore("presence.current", { character_id: id }, id);
          if (cancelled) return;
          refreshing = refreshing || result?.refreshing === true;
          if (typeof result?.fa === "string" && typeof result?.en === "string") {
            setLines(current => current[id]?.fa === result.fa && current[id]?.en === result.en
              ? current : { ...current, [id]: { fa: result.fa, en: result.en } });
          }
        } catch { /* keep the previous or built-in line */ }
      }));
      if (!cancelled) timer = window.setTimeout(load, refreshing ? PRESENCE_RETRY_MS : PRESENCE_POLL_MS);
    };
    void load();
    return () => { cancelled = true; window.clearTimeout(timer); };
  }, []);
  return lines;
}

// Pulls the sidebar up so it starts at the top edge of the window, above the old header row.
const sidebarStyle = { marginTop: -30 };

function AppContent() {
  const presence = usePresenceLines();
  const {
    locale, setLocale,
    fontScale, setFontScale,
    setHighContrast,
    setReduceTransparency,
    setReduceMotion
  } = useI18n();
  const [activePage, setActivePage] = useState(readStoredPage);
  const [activeCharacterId, setActiveCharacterId] = useState("kira");
  const [pendingChatCommand, setPendingChatCommand] = useState(null);
  const fa = locale === "fa";
  const activeNavigationPage = activePage;
  useEffect(() => {
    try { window.localStorage.setItem("kira.ui.activePage", activePage); } catch { /* Storage can be unavailable in restricted WebViews. */ }
  }, [activePage]);

  // Settings (`ui_font_scale`) is the only durable owner; the browser keeps no copy.
  const changeFontScale = useCallback(value => {
    setFontScale(value);
    void callCore("settings.set", { key: "ui_font_scale", value }).catch(() => {});
  }, [setFontScale]);

  const changeLocale = useCallback(value => {
    setLocale(value);
    void callCore("settings.set", { key: "ui_lang", value }).catch(() => {});
  }, [setLocale]);

  useEffect(() => {
    let active = true;
    const client = createSettingsBridgeClient((command, payload, characterId) =>
      callCore(command, payload, characterId));
    void client.get(["active_character_id", "ui_lang", "ui_font_scale", "ui_high_contrast", "ui_reduce_transparency", "ui_reduce_motion"])
      .then(values => {
        if (!active) return;
        if (["kira", "ren", "mika"].includes(String(values.active_character_id || "").toLowerCase())) setActiveCharacterId(String(values.active_character_id).toLowerCase());
        if (values.ui_lang === "fa" || values.ui_lang === "en") setLocale(values.ui_lang);
        if ([100, 110, 125, 150].includes(Number(values.ui_font_scale))) setFontScale(/** @type {any} */ (Number(values.ui_font_scale)));
        if (typeof values.ui_high_contrast === "boolean") setHighContrast(values.ui_high_contrast);
        if (typeof values.ui_reduce_transparency === "boolean") setReduceTransparency(values.ui_reduce_transparency);
        if (typeof values.ui_reduce_motion === "boolean") setReduceMotion(values.ui_reduce_motion);
      }).catch(() => {});
    return () => { active = false; };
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
    window.dispatchEvent(new CustomEvent("kira-page-activated", { detail: { pageId: activePage } }));
    activateNativePage();
    return () => {
      window.removeEventListener("kira-shell-navigate", nativeNavigate);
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

  return <main className="app kira-app" dir={fa ? "rtl" : "ltr"} data-kira-character={activeCharacterId}>
    <div className="backdrop" data-glisse-backdrop><i className="orb a" /><i className="orb b" /><i className="grid" /></div>
    <NativeTitlebar locale={locale} />
    <div style={perfStripStyle} className="kira-perf-strip"><PerformanceProbe locale={locale} /></div>
    <ShellFeedbackRegion locale={locale} />
    <div className={"layout kira-ref-layout" + (activePage === "chat" || activePage === "home" ? " layout--chat" : "")} dir="ltr">
      <GlassSurface className="nav kira-side" style={sidebarStyle} role="navigation" aria-label={fa ? "ناوبری اصلی" : "Main navigation"}>
        <div className="kira-side-brand"><strong><Icon name="cat" size={34} /> KIRA <Icon name="sparkle" size={18} /></strong><small>Your AI Companion</small></div>
        {NAVIGATION_ITEMS.map(item =>
          <button key={item.id} type="button"
            className={item.kind === "page" && activeNavigationPage === item.id ? "selected" : ""}
            aria-current={item.kind === "page" && activeNavigationPage === item.id ? "page" : undefined}
            onClick={() => {
              if (/** @type {string} */ (item.kind) === "chat-action") {
                navigate("chat");
                setPendingChatCommand({ eventName: /** @type {any} */ (item).eventName });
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
            <AvatarSlot size="small" label={name} /><small>{name}<em><Icon name={EMBLEM[name.toLowerCase()]} /> <span dir="auto">{presenceText(presence, name.toLowerCase(), fa)}</span></em></small>
          </button>)}
        </div>
      </GlassSurface>

      {activePage === "home" ? <Suspense fallback={<PageLoading fa={fa} />}><HomePage onSelectCharacter={id => { navigate("chat"); setPendingChatCommand({ eventName: "kira-select-character", detail: { id } }); }} /></Suspense> :
        activePage === "chat" ? <Suspense fallback={<PageLoading fa={fa} />}><ChatWorkspace locale={locale} onActiveCharacterChange={setActiveCharacterId} /></Suspense> :
        activePage === "memories" ? <Suspense fallback={<PageLoading fa={fa} />}><MemoriesPage lang={locale} /></Suspense> :
        activePage === "projects" ? <Suspense fallback={<PageLoading fa={fa} />}><ProjectsPage lang={locale} /></Suspense> :
        activePage === "gallery" ? <Suspense fallback={<PageLoading fa={fa} />}><GalleryPage lang={locale} /></Suspense> :
        activePage === "settings" ? <Suspense fallback={<PageLoading fa={fa} />}><div className="kira-settings-wrap">
          <div className="kira-ui-prefs">
            <GlassSegmented label={fa ? "زبان" : "Language"} value={locale} options={[{ value: "fa", label: "فارسی" }, { value: "en", label: "English" }]} onChange={changeLocale} />
            <GlassSegmented label={fa ? "اندازه متن" : "Text size"} value={String(fontScale)} options={fontScaleOptions} onChange={value => changeFontScale(Number(value))} />
          </div>
          <div className="kira-settings-memory">
            <button type="button" onClick={() => navigate("memories")}><Icon name="memories" /><span>{fa ? "حافظه" : "Memories"}</span></button>
          </div>
          <SettingsPage lang={locale} /></div></Suspense> :
        activePage === "voice" ? <Suspense fallback={<PageLoading fa={fa} />}><VoicePage /></Suspense> :
        <main className="preview-page" role="alert">{fa ? "این مسیر در پوسته ثبت نشده است." : "This route is not registered in the desktop shell."}</main>}
    </div>
  </main>;
}

const isCompanionWindow = typeof window !== "undefined" &&
  new URLSearchParams(window.location.search).get("window") === "companion";

export default function App() {
  return <I18nProvider initialLocale="en">
    <ShellErrorBoundary>{isCompanionWindow ? <Suspense fallback={null}><CompanionWindow /></Suspense> : <AppContent />}</ShellErrorBoundary>
  </I18nProvider>;
}
