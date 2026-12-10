import React, { useEffect, useState } from "react";
import { Icon } from "../components/Icon.jsx";

const PORTRAITS = [
  { id: "kira", name: "Kira", src: "./avatars/kira.jpg", description: "Kira character portrait" },
  { id: "ren", name: "Ren", src: "./avatars/ren.jpg", description: "Ren character portrait" },
  { id: "mika", name: "Mika", src: "./avatars/mika.jpg", description: "Mika character portrait" }
];

export default function GalleryPage({ lang }) {
  const fa = lang === "fa";
  const [selected, setSelected] = useState(null);

  useEffect(() => {
    if (!selected) return undefined;
    const onKeyDown = event => { if (event.key === "Escape") setSelected(null); };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, [selected]);

  return <section className="kira-page kira-gallery-page" dir={fa ? "rtl" : "ltr"}>
    <header className="kira-gallery-header">
      <div>
        <h1><Icon name="gallery" /> {fa ? "گالری شخصیت‌ها" : "Character Gallery"}</h1>
        <p>{fa ? "پرتره‌های محلی شخصیت‌های کیرا" : "Local character portrait collection"}</p>
      </div>
      <span>{PORTRAITS.length} {fa ? "پرتره" : "portraits"}</span>
    </header>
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
    {selected && <div className="kira-gallery-lightbox" role="presentation" onMouseDown={event => {
      if (event.target === event.currentTarget) setSelected(null);
    }}>
      <section className="kira-gallery-lightbox__dialog" role="dialog" aria-modal="true"
        aria-label={(fa ? "پرتره " : "Portrait of ") + selected.name}>
        <button type="button" className="kira-gallery-lightbox__close" onClick={() => setSelected(null)}
          aria-label={fa ? "بستن تصویر" : "Close image"}><Icon name="x" /></button>
        <img src={selected.src} alt={selected.description} />
        <strong>{selected.name}</strong>
      </section>
    </div>}
  </section>;
}
