//! `chat.create_conversation`, `chat.list_conversations`, `chat.get_messages`.
use crate::sqlite_store::SqliteChatStore;
use kira_ipc::dispatch::Dispatcher;
use kira_ipc::envelope::IpcError;
use serde_json::{json, Value};
use std::sync::Arc;

fn bad(m: &str) -> IpcError {
    IpcError::new("invalid_argument", m, true)
}

fn text<'a>(r: &'a kira_ipc::envelope::CommandRequest, k: &str) -> Result<&'a str, IpcError> {
    r.payload
        .get(k)
        .and_then(Value::as_str)
        .ok_or_else(|| bad("missing field"))
}

pub fn register(d: &mut Dispatcher, store: Arc<SqliteChatStore>) -> Result<(), String> {
    let s = store.clone();
    d.register(
        "chat.create_conversation",
        Box::new(move |r| {
            let id = format!(
                "conv-{}",
                std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map(|d| d.as_nanos())
                    .unwrap_or(0)
            );
            let title = r.payload.get("title").and_then(Value::as_str).unwrap_or("");
            let meta = r
                .payload
                .get("metadata")
                .cloned()
                .unwrap_or_else(|| json!({}));
            let id = s
                .create_conversation(text(r, "character_id")?, &id, title, &meta)
                .map_err(|_| bad("Cannot create conversation"))?;
            Ok(json!({"conversation_id": id}))
        }),
    )?;
    let s = store.clone();
    d.register(
        "chat.list_conversations",
        Box::new(move |r| {
            let statuses: Vec<String> = r
                .payload
                .get("statuses")
                .and_then(Value::as_array)
                .map(|a| {
                    a.iter()
                        .filter_map(|v| v.as_str().map(String::from))
                        .collect()
                })
                .unwrap_or_default();
            let list = s
                .list_conversations(text(r, "character_id")?, &statuses)
                .map_err(|_| IpcError::new("internal_error", "Internal error", true))?;
            Ok(json!({"conversations": list}))
        }),
    )?;
    for (cmd, status) in [
        ("chat.archive_conversation", "archived"),
        ("chat.restore_conversation", "active"),
        ("chat.trash_conversation", "trashed"),
    ] {
        let s = store.clone();
        d.register(
            cmd,
            Box::new(move |r| {
                s.set_status(
                    text(r, "character_id")?,
                    text(r, "conversation_id")?,
                    status,
                )
                .map_err(|_| bad("Unknown conversation"))?;
                Ok(json!({"conversation_id": text(r, "conversation_id")?, "status": status}))
            }),
        )?;
    }
    let s = store.clone();
    d.register(
        "chat.update_conversation",
        Box::new(move |r| {
            let title = r.payload.get("title").and_then(Value::as_str);
            let pinned = r.payload.get("pinned").and_then(Value::as_bool);
            s.update_conversation(
                text(r, "character_id")?,
                text(r, "conversation_id")?,
                title,
                pinned,
            )
            .map_err(|_| bad("Unknown conversation"))?;
            Ok(json!({"conversation_id": text(r, "conversation_id")?}))
        }),
    )?;
    let s = store.clone();
    d.register(
        "chat.export_transcript",
        Box::new(move |r| {
            let msgs = s
                .messages(text(r, "character_id")?, text(r, "conversation_id")?, 100_000, 0)
                .map_err(|_| bad("Unknown conversation"))?;
            let transcript: String = msgs
                .iter()
                .map(|m| {
                    format!(
                        "{}: {}\n",
                        m["role"].as_str().unwrap_or(""),
                        m["content"].as_str().unwrap_or("")
                    )
                })
                .collect();
            Ok(json!({"conversation_id": text(r, "conversation_id")?, "message_count": msgs.len(), "transcript": transcript}))
        }),
    )?;
    let s = store.clone();
    d.register(
        "chat.delete_turn_messages",
        Box::new(move |r| {
            let roles: Vec<String> = r
                .payload
                .get("roles")
                .and_then(Value::as_array)
                .map(|a| {
                    a.iter()
                        .filter_map(|v| v.as_str().map(String::from))
                        .collect()
                })
                .unwrap_or_default();
            let n = s
                .delete_turn(
                    text(r, "character_id")?,
                    text(r, "conversation_id")?,
                    text(r, "turn_id")?,
                    &roles,
                )
                .map_err(|_| bad("Unknown conversation"))?;
            Ok(json!({"deleted": n}))
        }),
    )?;
    d.register(
        "chat.get_messages",
        Box::new(move |r| {
            let limit = r
                .payload
                .get("limit")
                .and_then(Value::as_u64)
                .unwrap_or(200) as usize;
            let character = text(r, "character_id")?;
            let conversation = text(r, "conversation_id")?;
            let msgs = (if let Some(before) = r.payload.get("before_id").and_then(Value::as_i64) {
                store.messages_before(character, conversation, limit, before)
            } else {
                let after = r.payload.get("after_id").and_then(Value::as_i64).unwrap_or(0);
                store.messages(character, conversation, limit, after)
            })
            .map_err(|_| bad("Unknown conversation"))?;
            Ok(json!({"messages": msgs}))
        }),
    )
}
