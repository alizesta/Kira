import React, { useState } from "react";
const NAMES = ["Kira", "Ren", "Mika"];
export default function GalleryPage({ lang }) {
  const [open, setOpen] = useState("");
  return <section className="kira-page">
    <h1>▧ {lang === "fa" ? "گالری" : "Gallery"}</h1>
    <div className="kira-gallery">{NAMES.map(name => <button key={name} type="button" onClick={() => setOpen(open === name ? "" : name)} className={open === name ? "is-large" : ""}>
      <img src={"./avatars/" + name.toLowerCase() + ".jpg"} alt={name} /><span>{name}</span></button>)}</div>
  </section>;
}
