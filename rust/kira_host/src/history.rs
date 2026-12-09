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
    d.register(
        "chat.get_messages",
        Box::new(move |r| {
            let limit = r
                .payload
                .get("limit")
                .and_then(Value::as_u64)
                .unwrap_or(200) as usize;
            let after = r
                .payload
                .get("after_id")
                .and_then(Value::as_i64)
                .unwrap_or(0);
            let msgs = store
                .messages(
                    text(r, "character_id")?,
                    text(r, "conversation_id")?,
                    limit,
                    after,
                )
                .map_err(|_| bad("Unknown conversation"))?;
            Ok(json!({"messages": msgs}))
        }),
    )
}
