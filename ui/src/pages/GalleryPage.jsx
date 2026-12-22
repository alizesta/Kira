import React, { useEffect, useState } from "react";
import { GlassDialog } from "@kira/glass";
import { Icon } from "../components/Icon.jsx";
import { call as callCore, isTauriAvailable } from "../bridge/call.js";

/** @typedef {{ id: string, captured_at_ms: number, size_bytes: number }} LibraryScreenshot */
/** @typedef {{ items?: LibraryScreenshot[] }} ScreenshotListResponse */
/** @typedef {{ b64?: unknown, mime?: unknown }} ScreenshotImageResponse */

const PORTRAITS = [
  { id: "kira", name: "Kira", src: "./avatars/kira.jpg", description: "Kira character portrait" },
  { id: "ren", name: "Ren", src: "./avatars/ren.jpg", description: "Ren character portrait" },
  { id: "mika", name: "Mika", src: "./avatars/mika.jpg", description: "Mika character portrait" }
];

function formatCaptureDate(value, fa) {
  const timestamp = Number(value);
  if (!Number.isFinite(timestamp) || timestamp <= 0) return "";
  try {
    return new Intl.DateTimeFormat(fa ? "fa-IR" : "en-US", {
      dateStyle: "medium",
      timeStyle: "short"
    }).format(new Date(timestamp));
  } catch {
    return "";
  }
}

export default function GalleryPage({ lang }) {
  const fa = lang === "fa";
  const [selected, setSelected] = useState(null);
  const [screenshots, setScreenshots] = useState(/** @type {LibraryScreenshot[]} */ ([]));
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState("");

  useEffect(() => {
    let active = true;
    if (!isTauriAvailable()) {
      setLoading(false);
      return undefined;
    }
    void callCore("library.list_screenshots", {}, "kira")
      .then(result => {
        if (active) {
          const payload = /** @type {ScreenshotListResponse} */ (result);
          setScreenshots(Array.isArray(payload?.items) ? payload.items : []);
        }
      })
      .catch(() => {
        if (active) setError(fa ? "بارگذاری کتابخانه ناموفق بود." : "Could not load the screenshot library.");
      })
      .finally(() => {
        if (active) setLoading(false);
      });
    return () => { active = false; };
  }, [fa]);

  async function openScreenshot(item) {
    setError("");
    try {
      const result = await callCore("library.get_screenshot", { id: item.id }, "kira");
      const payload = /** @type {ScreenshotImageResponse} */ (result);
      if (typeof payload?.b64 !== "string" || payload.mime !== "image/png") {
        throw new Error("Invalid screenshot response");
      }
      setSelected({
        id: item.id,
        name: fa ? "اسکرین‌شات ذخیره‌شده" : "Saved screenshot",
        description: formatCaptureDate(item.captured_at_ms, fa),
        src: "data:image/png;base64," + payload.b64
      });
    } catch {
      setError(fa ? "باز کردن تصویر ناموفق بود." : "Could not open this screenshot.");
    }
  }

  return <section className="kira-page kira-gallery-page" dir={fa ? "rtl" : "ltr"}>
    <header className="kira-gallery-header">
      <div>
        <h1><Icon name="gallery" /> {fa ? "کتابخانه" : "Library"}</h1>
        <p>{fa ? "اسکرین‌شات‌های ذخیره‌شده و پرتره‌های شخصیت‌ها" : "Saved screenshots and character portraits"}</p>
      </div>
      <span>{screenshots.length} {fa ? "تصویر ذخیره‌شده" : "saved screenshots"}</span>
    </header>

    <section aria-labelledby="kira-screenshot-library-title">
      <h2 id="kira-screenshot-library-title">{fa ? "اسکرین‌شات‌ها" : "Screenshots"}</h2>
      {loading ? <p role="status">{fa ? "در حال بارگذاری…" : "Loading…"}</p> :
        screenshots.length === 0 ? <p>{fa ? "هنوز اسکرین‌شاتی ذخیره نشده." : "No screenshots saved yet."}</p> :
        <div className="kira-gallery-grid">
          {screenshots.map(item => <button key={item.id} type="button"
            className="kira-gallery-card" onClick={() => void openScreenshot(item)}
            title={formatCaptureDate(item.captured_at_ms, fa)}
            aria-label={(fa ? "نمایش اسکرین‌شات " : "View screenshot ") + formatCaptureDate(item.captured_at_ms, fa)}
            aria-haspopup="dialog">
            <span className="kira-library-image-placeholder"><Icon name="image" size={30} /></span>
            <span>{fa ? "اسکرین‌شات صفحه" : "Screen capture"}</span>
            <small>{formatCaptureDate(item.captured_at_ms, fa)}</small>
          </button>)}
        </div>}
      {error && <p role="alert">{error}</p>}
    </section>

    <section aria-labelledby="kira-character-gallery-title">
      <h2 id="kira-character-gallery-title">{fa ? "پرتره شخصیت‌ها" : "Character portraits"}</h2>
      <div className="kira-gallery-grid">
        {PORTRAITS.map(portrait => <button key={portrait.id} type="button"
          className="kira-gallery-card" onClick={() => setSelected(portrait)}
          aria-label={(fa ? "نمایش پرتره " : "View portrait of ") + portrait.name}
          aria-haspopup="dialog">
          <img src={portrait.src} alt={portrait.description} loading="lazy" />
          <span>{portrait.name}</span>
          <small>{fa ? "نمایش بزرگ" : "View full size"}</small>
        </button>)}
      </div>
    </section>

    <GlassDialog open={Boolean(selected)} title={selected ? selected.name : ""} onClose={() => setSelected(null)}
      closeLabel={fa ? "بستن تصویر" : "Close image"}>
      {selected && <div className="kira-gallery-dialog-content">
        <img src={selected.src} alt={selected.description || selected.name} />
        {selected.description && <strong>{selected.description}</strong>}
      </div>}
    </GlassDialog>
  </section>;
}
