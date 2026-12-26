import React, { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { call } from "../bridge/call.js";
import { createRequestGuard } from "./request-guard.js";
import { createMemoryClient } from "../memory/memory-client.js";
import { Icon } from "../components/Icon.jsx";
import { GlassButton, GlassDialog, GlassField, GlassPanel, GlassSelect } from "@aone/glass";

const memoryClient = createMemoryClient(call);

function listOf(value, key) {
  if (Array.isArray(value)) return value;
  if (value && typeof value === "object" && Array.isArray(value[key])) return value[key];
  return [];
}
function record(value) {
  return value && typeof value === "object" && !Array.isArray(value) ? value : {};
}
function formatTime(value, fa) {
  const numeric = Number(value);
  if (!Number.isFinite(numeric) || numeric <= 0) return "";
  return new Date(numeric * 1000).toLocaleString(fa ? "fa-IR" : "en-US");
}

export default function MemoriesPage({ lang }) {
  const fa = lang === "fa";
  const [characters, setCharacters] = useState([]);
  const [characterId, setCharacterId] = useState("kira");
  const [characterReady, setCharacterReady] = useState(false);
  const loadGuard = useRef(createRequestGuard());
  const [items, setItems] = useState([]);
  const [draft, setDraft] = useState("");
  const [search, setSearch] = useState("");
  const [showArchived, setShowArchived] = useState(false);
  const [displayLimit, setDisplayLimit] = useState(100);
  const [editingId, setEditingId] = useState("");
  const [editDraft, setEditDraft] = useState("");
  const [pendingDeleteId, setPendingDeleteId] = useState("");
  const [confirmForgetAll, setConfirmForgetAll] = useState(false);
  const [confirmForgetConversation, setConfirmForgetConversation] = useState(false);
  const [loading, setLoading] = useState(true);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const [status, setStatus] = useState("");

  const loadItems = useCallback(async () => {
    if (!characterId || !characterReady) return;
    const token = loadGuard.current.begin(characterId);
    setLoading(true);
    setError("");
    try {
      const result = await memoryClient.list(characterId);
      if (!loadGuard.current.isCurrent(token)) return;
      setItems(listOf(result, "items"));
    } catch (cause) {
      if (!loadGuard.current.isCurrent(token)) return;
      setError(cause instanceof Error ? cause.message : (fa ? "بارگذاری حافظه ناموفق بود." : "Memories could not be loaded."));
    } finally {
      if (loadGuard.current.isCurrent(token)) setLoading(false);
    }
  }, [characterId, characterReady, fa]);

  useEffect(() => {
    let active = true;
    const loadCharacters = async () => {
      try {
        const [characterResult, settingsResult] = await Promise.all([
          memoryClient.listCharacters(),
          memoryClient.getActiveCharacter()
        ]);
        if (!active) return;
        const found = listOf(characterResult, "characters").map(item => ({
          id: String(item.character_id || item.id || item.cid || ""),
          name: String(item.name || item.display_name || item.character_id || item.id || "")
        })).filter(item => item.id);
        setCharacters(found);
        const values = record(record(settingsResult).values || settingsResult);
        const preferred = String(values.active_character_id || "kira");
        setCharacterId(found.some(item => item.id === preferred) ? preferred : found[0]?.id || "kira");
        setCharacterReady(true);
      } catch (cause) {
        if (active) setError(cause instanceof Error ? cause.message : (fa ? "فهرست شخصیت‌ها بارگذاری نشد." : "Character list could not be loaded."));
        if (active) setCharacterReady(true);
      }
    };
    void loadCharacters();
    return () => { active = false; };
  }, [fa]);

  useEffect(() => { void loadItems(); }, [loadItems]);

  const filteredItems = useMemo(() => {
    const query = search.trim().toLocaleLowerCase();
    return items.filter(item => {
      if (!showArchived && item.archived === true) return false;
      if (!query) return true;
      return [item.text, item.content, item.group, item.kind]
        .some(value => String(value || "").toLocaleLowerCase().includes(query));
    });
  }, [items, search, showArchived]);
  const visibleItems = useMemo(() => filteredItems.slice(0, displayLimit), [filteredItems, displayLimit]);
  useEffect(() => { setDisplayLimit(100); }, [characterId, search, showArchived]);

  const backfillHistory = async () => {
    if (busy || !characterId) return;
    setBusy(true);
    setError("");
    setStatus(fa ? "در حال واردکردن تاریخچه گفتگو…" : "Importing chat history…");
    let processed = 0;
    let newlyObserved = 0;
    let pages = 0;
    let hasMore = true;
    try {
      while (hasMore && pages < 20) {
        const result = record(await memoryClient.backfillHistory(characterId, 250));
        const pageProcessed = Number(result.processed || 0);
        processed += Number.isFinite(pageProcessed) ? pageProcessed : 0;
        const pageNew = Number(result.newly_observed || 0);
        newlyObserved += Number.isFinite(pageNew) ? pageNew : 0;
        pages += 1;
        hasMore = result.has_more === true;
        setStatus(fa
          ? "تا اینجا " + processed + " پیام بررسی شد؛ " + newlyObserved + " مورد تازه وارد حافظه شد…"
          : "Checked " + processed + " messages; " + newlyObserved + " new observations added…");
        if (hasMore && pageProcessed === 0) {
          throw new Error(fa
            ? "واردکردن تاریخچه بدون پیشرفت متوقف شد؛ می‌توانی پس از رفع مشکل دوباره ادامه بدهی."
            : "History backfill stopped without progress; retry after resolving the reported issue.");
        }
      }
      await loadItems();
      setStatus(hasMore
        ? (fa
          ? processed + " پیام پردازش شد. برای ادامه، دوباره واردکردن تاریخچه را انتخاب کن."
          : processed + " messages processed. Run history import again to continue.")
        : (fa
          ? (processed === 0 ? "تاریخچه تازه‌ای برای واردکردن نبود." : processed + " پیام بررسی شد؛ " + newlyObserved + " حافظه تازه اضافه شد.")
          : (processed === 0 ? "No new chat history to import." : processed + " messages checked; " + newlyObserved + " new memories added.")));
    } catch (cause) {
      setError(cause instanceof Error ? cause.message : (fa ? "واردکردن تاریخچه ناموفق بود." : "Chat history could not be imported."));
      if (processed > 0) {
        setStatus(fa
          ? processed + " پیام تا اینجا پردازش شد؛ اجرای بعدی از آخرین نقطه ثبت‌شده ادامه می‌دهد."
          : processed + " messages were processed; the next run resumes from the last committed point.");
      } else {
        setStatus("");
      }
    } finally {
      setBusy(false);
    }
  };

  const addNote = async event => {
    event.preventDefault();
    const text = draft.trim();
    if (!text || busy) return;
    setBusy(true);
    setError("");
    setStatus("");
    try {
      const result = record(await memoryClient.addNote(characterId, text));
      if (!result.item_id) throw new Error(fa ? "هسته ایجاد حافظه را تأیید نکرد." : "Core did not confirm memory creation.");
      setDraft("");
      await loadItems();
      setStatus(fa ? "یادداشت ذخیره شد." : "Memory saved.");
    } catch (cause) {
      setError(cause instanceof Error ? cause.message : (fa ? "ذخیره یادداشت ناموفق بود." : "Memory could not be saved."));
    } finally {
      setBusy(false);
    }
  };

  const saveEdit = async itemId => {
    const text = editDraft.trim();
    if (!text || busy) return;
    setBusy(true);
    setError("");
    try {
      const result = record(await memoryClient.updateItem(characterId, itemId, text));
      if (result.updated !== true) throw new Error(fa ? "هسته ویرایش حافظه را تأیید نکرد." : "Core did not confirm the memory update.");
      setEditingId("");
      setEditDraft("");
      await loadItems();
      setStatus(fa ? "حافظه ویرایش شد." : "Memory updated.");
    } catch (cause) {
      setError(cause instanceof Error ? cause.message : (fa ? "ویرایش حافظه ناموفق بود." : "Memory could not be updated."));
    } finally {
      setBusy(false);
    }
  };

  const deleteItem = async itemId => {
    setBusy(true);
    setError("");
    try {
      const result = record(await memoryClient.deleteItem(characterId, itemId));
      if (result.deleted !== true) throw new Error(fa ? "هسته حذف حافظه را تأیید نکرد." : "Core did not confirm memory deletion.");
      setPendingDeleteId("");
      await loadItems();
      setStatus(fa ? "حافظه حذف شد." : "Memory deleted.");
    } catch (cause) {
      setError(cause instanceof Error ? cause.message : (fa ? "حذف حافظه ناموفق بود." : "Memory could not be deleted."));
    } finally {
      setBusy(false);
    }
  };

  const forgetConversation = async () => {
    setBusy(true);
    setError("");
    try {
      const result = record(await memoryClient.forgetConversation(characterId));
      if (!Number.isFinite(Number(result.forgotten))) throw new Error(fa ? "هسته پاک‌سازی حافظه گفتگو را تأیید نکرد." : "Core did not confirm conversation-memory cleanup.");
      setConfirmForgetConversation(false);
      await loadItems();
      setStatus(fa ? String(result.forgotten) + " حافظه گفتگو پاک شد." : String(result.forgotten) + " conversation memories cleared.");
    } catch (cause) {
      setError(cause instanceof Error ? cause.message : (fa ? "پاک‌سازی حافظه گفتگو ناموفق بود." : "Conversation-memory cleanup failed."));
    } finally {
      setBusy(false);
    }
  };

  const forgetAll = async () => {
    setBusy(true);
    setError("");
    try {
      const result = record(await memoryClient.forgetAll(characterId));
      if (result.forgotten !== true) throw new Error(fa ? "هسته پاک‌سازی حافظه را تأیید نکرد." : "Core did not confirm the memory purge.");
      setConfirmForgetAll(false);
      await loadItems();
      setStatus(fa ? "حافظه‌های این شخصیت پاک شدند." : "This character's memories were cleared.");
    } catch (cause) {
      setError(cause instanceof Error ? cause.message : (fa ? "پاک‌سازی حافظه ناموفق بود." : "Memory purge failed."));
    } finally {
      setBusy(false);
    }
  };

  const options = characters.map(character => ({ value: character.id, label: character.name }));
  return <section className="aone-page aone-memories-page" dir={fa ? "rtl" : "ltr"}>
    <header className="aone-memories-header">
      <div><h1><Icon name="memories" /> {fa ? "حافظه‌ها" : "Memories"}</h1>
        <p>{fa ? "حافظه‌ها برای هر شخصیت جداگانه از Core خوانده و ذخیره می‌شوند." : "Memories are loaded and stored independently for each character by Core."}</p></div>
      <GlassSelect label={fa ? "شخصیت" : "Character"} value={characterId} options={options} disabled={busy || loading || !options.length} onChange={setCharacterId} />
    </header>
    <form className="aone-memories-add" onSubmit={event => void addNote(event)}>
      <GlassField aria-label={fa ? "یادداشت تازه" : "New memory note"} value={draft} disabled={busy} onChange={event => setDraft(event.target.value)} placeholder={fa ? "یادداشت تازه…" : "New note…"} />
      <GlassButton tone="accent" type="submit" disabled={busy || !draft.trim()}><Icon name="plus" size={16} /> {fa ? "افزودن" : "Add note"}</GlassButton>
    </form>
    <div className="aone-memories-toolbar">
      <GlassField aria-label={fa ? "جست‌وجو در حافظه‌ها" : "Search memories"} value={search} disabled={loading} onChange={event => setSearch(event.target.value)} placeholder={fa ? "جست‌وجو در حافظه‌ها…" : "Search memories…"} />
      <label><input type="checkbox" checked={showArchived} onChange={event => setShowArchived(event.target.checked)} /> {fa ? "نمایش بایگانی‌شده‌ها" : "Show archived"}</label>
      <GlassButton tone="neutral" disabled={loading || busy || !characterId} onClick={() => void backfillHistory()}><Icon name="memories" size={16} /> {fa ? "واردکردن تاریخچه گفتگو" : "Import chat history"}</GlassButton>
      <GlassButton tone="neutral" disabled={loading || busy} onClick={() => void loadItems()}><Icon name="refresh" size={16} /> {fa ? "بازخوانی" : "Reload"}</GlassButton>
      <GlassButton tone="neutral" disabled={busy || loading || items.length === 0} onClick={() => setConfirmForgetConversation(true)}>{fa ? "فراموش‌کردن حافظه گفتگو" : "Forget conversation"}</GlassButton>
      <GlassButton tone="neutral" className="aone-button-danger" disabled={busy || loading || items.length === 0} onClick={() => setConfirmForgetAll(true)}>{fa ? "فراموش‌کردن همه" : "Forget all"}</GlassButton>
    </div>
    {error && <p className="aone-home-error" role="alert">{error}</p>}
    {status && <p className="aone-home-status" role="status">{status}</p>}
    {loading && <p role="status">{fa ? "در حال دریافت حافظه‌ها…" : "Loading memories…"}</p>}
    {!loading && visibleItems.length === 0 && <p className="aone-home-empty">{fa ? "حافظه‌ای مطابق این فیلتر پیدا نشد." : "No memories match this filter."}</p>}
    <div className="aone-memories-list">
      {visibleItems.map(item => {
        const id = String(item.id || "");
        const text = String(item.text || item.content || item.summary || "");
        return <GlassPanel key={id} tier="flat" className="aone-memory-item">
          <div className="aone-memory-item__meta">
            <span>{[item.group, item.kind].filter(Boolean).map(String).join(" · ") || (fa ? "یادداشت" : "Note")}</span>
            <time>{formatTime(item.ts, fa)}</time>
            {item.archived === true && <small>{fa ? "بایگانی‌شده" : "Archived"}</small>}
          </div>
          {editingId === id
            ? <textarea aria-label={fa ? "متن یادداشت" : "Memory text"} value={editDraft} disabled={busy} onChange={event => setEditDraft(event.target.value)} />
            : <p dir="auto">{text}</p>}
          {pendingDeleteId === id
            ? <div className="aone-domain-actions">
                <GlassButton tone="neutral" className="aone-button-danger" disabled={busy} onClick={() => void deleteItem(id)}>{fa ? "تأیید حذف" : "Confirm delete"}</GlassButton>
                <GlassButton tone="neutral" disabled={busy} onClick={() => setPendingDeleteId("")}>{fa ? "انصراف" : "Cancel"}</GlassButton>
              </div>
            : <div className="aone-domain-actions">
                {editingId === id
                  ? <><GlassButton tone="accent" disabled={busy || !editDraft.trim()} onClick={() => void saveEdit(id)}>{fa ? "ذخیره" : "Save"}</GlassButton>
                      <GlassButton tone="neutral" disabled={busy} onClick={() => setEditingId("")}>{fa ? "انصراف" : "Cancel"}</GlassButton></>
                  : <><GlassButton tone="neutral" disabled={busy} onClick={() => { setEditingId(id); setEditDraft(text); }}>{fa ? "ویرایش" : "Edit"}</GlassButton>
                      <GlassButton tone="neutral" className="aone-button-danger" disabled={busy} onClick={() => setPendingDeleteId(id)}>{fa ? "حذف" : "Delete"}</GlassButton></>}
              </div>}
        </GlassPanel>;
      })}
    </div>
    {filteredItems.length > visibleItems.length && <div className="aone-memories-load-more">
      <small>{fa ? "نمایش " + visibleItems.length + " از " + filteredItems.length : "Showing " + visibleItems.length + " of " + filteredItems.length}</small>
      <GlassButton tone="neutral" onClick={() => setDisplayLimit(limit => Math.min(limit + 100, filteredItems.length))}>
        {fa ? "بارگذاری موارد بیشتر" : "Load more"}
      </GlassButton>
    </div>}
    <GlassDialog open={confirmForgetConversation} title={fa ? "فراموش‌کردن حافظه‌های گفتگو؟" : "Forget conversation memories?"}
      onClose={() => setConfirmForgetConversation(false)} closeLabel={fa ? "بستن" : "Close"}>
      <p>{fa ? "حافظه‌های حاصل از گفتگو برای این شخصیت پاک می‌شوند." : "Conversation-derived memories for this character will be cleared."}</p>
      <div className="aone-domain-actions">
        <GlassButton tone="neutral" className="aone-button-danger" disabled={busy} onClick={() => void forgetConversation()}>{fa ? "تأیید" : "Confirm"}</GlassButton>
        <GlassButton tone="neutral" disabled={busy} onClick={() => setConfirmForgetConversation(false)}>{fa ? "انصراف" : "Cancel"}</GlassButton>
      </div>
    </GlassDialog>
    <GlassDialog open={confirmForgetAll} title={fa ? "پاک‌سازی همه حافظه‌ها؟" : "Forget all memories?"}
      onClose={() => setConfirmForgetAll(false)} closeLabel={fa ? "بستن" : "Close"}>
      <p>{fa ? "این کار حافظه‌های ذخیره‌شده این شخصیت را پاک می‌کند و قابل بازگشت نیست." : "This permanently clears the selected character's stored memories and cannot be undone."}</p>
      <div className="aone-domain-actions">
        <GlassButton tone="neutral" className="aone-button-danger" disabled={busy} onClick={() => void forgetAll()}>{fa ? "تأیید پاک‌سازی" : "Confirm purge"}</GlassButton>
        <GlassButton tone="neutral" disabled={busy} onClick={() => setConfirmForgetAll(false)}>{fa ? "انصراف" : "Cancel"}</GlassButton>
      </div>
    </GlassDialog>
  </section>;
}
