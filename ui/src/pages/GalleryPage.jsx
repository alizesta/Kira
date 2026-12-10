import React, { useState } from "react";
import { GlassDialog } from "@kira/glass";
import { Icon } from "../components/Icon.jsx";

const PORTRAITS = [
  { id: "kira", name: "Kira", src: "./avatars/kira.jpg", description: "Kira character portrait" },
  { id: "ren", name: "Ren", src: "./avatars/ren.jpg", description: "Ren character portrait" },
  { id: "mika", name: "Mika", src: "./avatars/mika.jpg", description: "Mika character portrait" }
];

export default function GalleryPage({ lang }) {
  const fa = lang === "fa";
  const [selected, setSelected] = useState(null);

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
    <GlassDialog open={Boolean(selected)} title={selected ? (fa ? "پرتره " : "Portrait of ") + selected.name : ""} onClose={() => setSelected(null)}
      closeLabel={fa ? "بستن تصویر" : "Close image"}>
      {selected && <div className="kira-gallery-dialog-content">
        <img src={selected.src} alt={selected.description} />
        <strong>{selected.name}</strong>
      </div>}
    </GlassDialog>
  </section>;
}
