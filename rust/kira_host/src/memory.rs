//! `memory.*` handlers over the Rust Memory owner. Every call is scoped to one character and
//! never touches another character's store; unknown/unsupported characters fail closed.
use crate::memory_observer::flags as observation_flags;
use crate::sqlite_store::SqliteChatStore;
use kira_app::memory_emotion::{BackfillMessage, MemoryHandle};
use kira_core::boundary::IntoEnvelope;
use kira_core::CharacterId;
use kira_ipc::dispatch::Dispatcher;
use kira_ipc::envelope::{CommandRequest, IpcError};
use serde_json::{json, Value};
use std::sync::Arc;

fn fail(e: impl IntoEnvelope) -> IpcError {
    IpcError::new(e.code(), e.safe_message(), false)
}

fn text<'a>(r: &'a CommandRequest, k: &str) -> &'a str {
    r.payload.get(k).and_then(Value::as_str).unwrap_or_default()
}

fn who(r: &CommandRequest) -> Result<CharacterId, IpcError> {
    let id = text(r, "character_id");
    if id != "kira" {
        return Err(IpcError::new("unknown_character", "only Kira is available", false));
    }
    // a scoped request may only touch its own character
    if r.character_id.as_deref().is_some_and(|s| s != id) {
        return Err(IpcError::new(
            "scope_mismatch",
            "character does not match the request scope",
            false,
        ));
    }
    CharacterId::new(id)
        .map_err(|_| IpcError::new("invalid_payload", "invalid character id", false))
}

pub fn register(
    d: &mut Dispatcher,
    m: MemoryHandle,
    chat: Arc<SqliteChatStore>,
) -> Result<(), String> {
    let mm = m.clone();
    d.register(
        "memory.list",
        Box::new(move |r| {
            let items = mm.list_items(&who(r)?, true, 512).map_err(fail)?;
            let items: Vec<Value> = items
                .into_iter()
                .map(|i| json!({"id": i.id, "group": i.group, "kind": i.kind, "text": i.text, "ts": i.ts, "archived": i.archived}))
                .collect();
            Ok(json!({"items": items}))
        }),
    )?;
    let mm = m.clone();
    d.register(
        "memory.add_note",
        Box::new(move |r| {
            let n = mm.add_note(&who(r)?, text(r, "text"), None).map_err(fail)?;
            Ok(json!({"item_id": n.id.to_string()}))
        }),
    )?;
    let mm = m.clone();
    d.register(
        "memory.update_item",
        Box::new(move |r| {
            let ok = mm
                .update_item(&who(r)?, text(r, "item_id"), text(r, "text"))
                .map_err(fail)?;
            Ok(json!({"updated": ok}))
        }),
    )?;
    let mm = m.clone();
    d.register(
        "memory.delete_item",
        Box::new(move |r| {
            let ok = mm.delete_item(&who(r)?, text(r, "item_id")).map_err(fail)?;
            Ok(json!({"deleted": ok}))
        }),
    )?;
    let mm = m.clone();
    let backfill_chat = Arc::clone(&chat);
    d.register(
        "memory.backfill_history",
        Box::new(move |r| {
            const DEFAULT_LIMIT: usize = 200;
            const MAX_LIMIT: usize = 500;
            const MAX_CONTENT_BYTES: usize = 32 * 1024;

            let character = who(r)?;
            let limit = r
                .payload
                .get("limit")
                .and_then(Value::as_u64)
                .unwrap_or(DEFAULT_LIMIT as u64)
                .clamp(1, MAX_LIMIT as u64) as usize;
            let watermark = mm.history_backfill_watermark(&character).map_err(fail)?;
            let fetch_limit = limit.saturating_add(1);
            let page = backfill_chat
                .history_after_id(character.as_str(), watermark, fetch_limit)
                .map_err(|_| IpcError::new("internal_error", "history unavailable", true))?;
            let has_more = page.len() > limit;
            let rows = page
                .into_iter()
                .take(limit)
                .map(|row| {
                    let mut content = row.content;
                    if content.len() > MAX_CONTENT_BYTES {
                        let marker = "\n[truncated for Memory]";
                        let mut end = MAX_CONTENT_BYTES.saturating_sub(marker.len());
                        while !content.is_char_boundary(end) {
                            end = end.saturating_sub(1);
                        }
                        content.truncate(end);
                        content.push_str(marker);
                    }
                    let flags = observation_flags(row.timestamp).map_err(|_| {
                        IpcError::new("internal_error", "local time unavailable", true)
                    })?;
                    Ok(BackfillMessage {
                        message_id: row.id.to_string(),
                        role: row.role,
                        content,
                        timestamp: row.timestamp,
                        flags,
                    })
                })
                .collect::<Result<Vec<_>, IpcError>>()?;
            let report = mm
                .backfill_history_batch(&character, &rows, limit)
                .map_err(fail)?;
            let next_watermark = report
                .last_message_id
                .as_deref()
                .and_then(|value| value.parse::<u64>().ok())
                .unwrap_or(watermark);
            Ok(json!({
                "processed": report.processed,
                "newly_observed": report.newly_observed,
                "duplicates": report.duplicates,
                "watermark": next_watermark.to_string(),
                "has_more": has_more
            }))
        }),
    )?;
    let mm = m.clone();
    d.register(
        "memory.forget_all",
        Box::new(move |r| {
            let c = who(r)?;
            // history before this point must never be re-imported into memory
            let mark = chat
                .max_message_id(c.as_str())
                .map_err(|_| IpcError::new("internal_error", "history unavailable", true))?;
            mm.forget_all(&c, &mark.to_string()).map_err(fail)?;
            Ok(json!({"forgotten": true}))
        }),
    )?;
    d.register(
        "memory.forget_conversation",
        Box::new(move |r| {
            let n = m.forget_conversation(&who(r)?).map_err(fail)?;
            Ok(json!({"forgotten": n}))
        }),
    )
}
