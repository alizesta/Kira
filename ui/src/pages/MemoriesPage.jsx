import React, { useCallback, useEffect, useState } from "react";
import { call } from "../bridge/call.js";
import { Icon } from "../components/Icon.jsx";

export default function MemoriesPage({ lang }) {
  const fa = lang === "fa";
  const [items, setItems] = useState([]);
  const [draft, setDraft] = useState("");
  const [error, setError] = useState("");
  const load = useCallback(async () => {
    try { const r = await call("memory.list", { character_id: "kira" }); setItems(Array.isArray(r) ? r : []); setError(""); }
    catch (e) { setError(String(e.message || e)); }
  }, []);
  useEffect(() => { void load(); }, [load]);
  const act = async (command, payload) => {
    try { await call(command, { character_id: "kira", ...payload }); await load(); }
    catch (e) { setError(String(e.message || e)); }
  };
  return <section className="kira-page" dir={fa ? "rtl" : "ltr"}>
    <h1><Icon name="memories" /> {fa ? "حافظه‌ها" : "Memories"}</h1>
    <form onSubmit={e => { e.preventDefault(); if (draft.trim()) { void act("memory.add_note", { text: draft.trim() }); setDraft(""); } }}>
      <input value={draft} onChange={e => setDraft(e.target.value)} placeholder={fa ? "یادداشت تازه…" : "New note…"} />
      <button type="submit" aria-label={fa ? "افزودن" : "Add"}><Icon name="plus" /></button>
    </form>
    {error && <p role="alert">{error}</p>}
    {items.length === 0 && !error && <p>{fa ? "هنوز حافظه‌ای ثبت نشده." : "No memories yet."}</p>}
    <ul>{items.map(item => <li key={item.id}><span dir="auto">{String(item.text || item.content || item.summary || "")}</span>
      <button type="button" aria-label={fa ? "حذف" : "Delete"} onClick={() => void act("memory.delete_item", { item_id: String(item.id) })}><Icon name="close" /></button></li>)}</ul>
  </section>;
}
