import React, { useEffect, useRef, useState } from "react";
import { Icon } from "../components/Icon.jsx";

/**
 * Conversation list for the chat sidebar.
 * Every row shows its own actions: rename, pin, share, archive and move to trash.
 * Rows are one-third of the previous height and always show a name.
 * The component owns no Core calls; the parent passes the callbacks.
 */
export function conversationTitleOf(item, index, fa) {
  const raw = String(item?.title || item?.name || item?.preview || "").trim();
  if (raw) return raw;
  return fa ? "گفتگوی " + (index + 1) : "Conversation " + (index + 1);
}

export default function ConversationRail({
  conversations = [],
  activeConversationId = "",
  fa = true,
  busy = false,
  loading = false,
  query = "",
  onQueryChange,
  onSelect,
  onCreate,
  onRename,
  onTogglePin,
  onShare,
  onArchive,
  onTrash,
  labels = /** @type {Record<string, string>} */ ({})
}) {
  const [openId, setOpenId] = useState("");
  const [renameId, setRenameId] = useState("");
  const [renameValue, setRenameValue] = useState("");
  const menuRef = useRef(null);

  useEffect(() => {
    if (!openId) return undefined;
    const close = event => {
      if (menuRef.current && !menuRef.current.contains(event.target)) setOpenId("");
    };
    document.addEventListener("pointerdown", close);
    return () => document.removeEventListener("pointerdown", close);
  }, [openId]);

  const idOf = item => String(item?.conversation_id || item?.id || item?.uuid || "");
  const isPinned = item => item?.metadata?._ui_pinned === true;

  const commitRename = id => {
    const title = renameValue.trim().replace(/\s+/g, " ");
    if (title) onRename?.(id, title);
    setRenameId("");
    setRenameValue("");
  };

  const rowStyle = {
    minHeight: 30,
    height: "auto",
    padding: "4px 8px",
    display: "flex",
    alignItems: "center",
    gap: 6
  };

  return <aside className="aone-conversation-rail" dir={fa ? "rtl" : "ltr"}>
    <div className="aone-rail-heading">
      <h2>{labels.conversations}</h2>
      <button className="aone-icon-button" type="button" disabled={busy || loading}
        onClick={() => onCreate?.()} title={labels.newChat} aria-label={labels.newChat}><Icon name="plus" /></button>
    </div>
    <label className="aone-search">
      <Icon name="search" />
      <input aria-label={labels.search} value={query} placeholder={labels.search}
        onChange={event => onQueryChange?.(event.target.value)} />
    </label>
    <div className="aone-conversation-list" role="list" aria-label={labels.conversations}>
      {conversations.map((item, index) => {
        const id = idOf(item);
        const active = id === activeConversationId;
        const title = conversationTitleOf(item, index, fa);
        const menuOpen = openId === id;
        return <div key={id || index} role="listitem" ref={menuOpen ? menuRef : null}
          className={"aone-conversation-row" + (active ? " is-active" : "")} style={rowStyle}>
          {renameId === id ? <input autoFocus aria-label={labels.renamePlaceholder} maxLength={120}
            value={renameValue} style={{ flex: 1, minWidth: 0 }}
            onChange={event => setRenameValue(event.target.value)}
            onKeyDown={event => {
              if (event.key === "Enter") commitRename(id);
              if (event.key === "Escape") { setRenameId(""); setRenameValue(""); }
            }}
            onBlur={() => commitRename(id)} />
          : <button type="button" className="aone-conversation-select" disabled={busy}
            aria-current={active ? "true" : undefined} onClick={() => onSelect?.(item)}
            style={{ flex: 1, minWidth: 0, textAlign: fa ? "right" : "left", background: "none", border: 0, padding: 0 }}>
            <span className="aone-conversation-title" style={{ display: "block", overflow: "hidden", textOverflow: "ellipsis", whiteSpace: "nowrap", fontSize: 13 }}>
              {isPinned(item) ? "◆ " : ""}{title}
            </span>
          </button>}
          <span style={{ position: "relative", flex: "0 0 auto" }}>
            <button type="button" className="aone-conversation-archive" disabled={busy}
              title={labels.conversationOptions} aria-label={labels.conversationOptions} aria-haspopup="menu"
              aria-expanded={menuOpen} onClick={event => { event.stopPropagation(); setOpenId(menuOpen ? "" : id); }}>
              <Icon name="dots" />
            </button>
            {menuOpen && <div role="menu" className="aone-conversation-menu" style={{
              position: "absolute", top: "100%", [fa ? "left" : "right"]: 0, zIndex: 20,
              display: "flex", flexDirection: "column", minWidth: 160, padding: 4, borderRadius: 8,
              background: "rgba(20,16,40,0.98)", border: "1px solid rgba(255,255,255,0.12)"
            }}>
              <button type="button" role="menuitem" disabled={busy} onClick={() => {
                setRenameId(id); setRenameValue(title); setOpenId("");
              }}>{labels.renameConversation}</button>
              <button type="button" role="menuitem" disabled={busy} onClick={() => { setOpenId(""); onTogglePin?.(id, isPinned(item)); }}>
                {isPinned(item) ? labels.unpinConversation : labels.pinConversation}</button>
              <button type="button" role="menuitem" disabled={busy} onClick={() => { setOpenId(""); onShare?.(id); }}>{labels.shareConversation}</button>
              <button type="button" role="menuitem" disabled={busy} onClick={() => { setOpenId(""); onArchive?.(id); }}>{labels.archived}</button>
              <button type="button" role="menuitem" className="is-danger" disabled={busy} onClick={() => { setOpenId(""); onTrash?.(id); }}>{labels.deleteConversation}</button>
            </div>}
          </span>
        </div>;
      })}
      {!loading && conversations.length === 0 && <p className="aone-empty-hint">{labels.emptyConversations}</p>}
    </div>
  </aside>;
}
