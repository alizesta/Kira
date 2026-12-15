//! `chat.create_conversation`, `chat.list_conversations`, `chat.get_messages`.
use crate::sqlite_store::SqliteChatStore;
use kira_ipc::dispatch::Dispatcher;
use kira_ipc::envelope::IpcError;
use serde_json::{json, Value};
use std::sync::Arc;

/// Upper bound for one `chat.export_transcript` reply (8 MiB of text).
const MAX_EXPORT_TRANSCRIPT_BYTES: usize = 8 * 1024 * 1024;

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
            // Bound the reply: a huge conversation must not become one gigantic IPC string.
            // Export stops at the byte cap and says so, newest messages included only if they fit.
            let mut transcript = String::new();
            let mut exported = 0usize;
            for m in &msgs {
                let line = format!(
                    "{}: {}\n",
                    m["role"].as_str().unwrap_or(""),
                    m["content"].as_str().unwrap_or("")
                );
                if transcript.len().saturating_add(line.len()) > MAX_EXPORT_TRANSCRIPT_BYTES {
                    break;
                }
                transcript.push_str(&line);
                exported += 1;
            }
            let truncated = exported < msgs.len();
            Ok(json!({"conversation_id": text(r, "conversation_id")?, "message_count": exported, "total_messages": msgs.len(), "truncated": truncated, "transcript": transcript}))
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
