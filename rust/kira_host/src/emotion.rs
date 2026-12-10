//! `emotion.*` handlers over the Rust Emotion owner. Scope-checked per character; the
//! request id is the idempotency event id so a replayed request cannot double-apply.
use kira_app::memory_emotion::EmotionHandle;
use kira_core::boundary::IntoEnvelope;
use kira_core::CharacterId;
use kira_ipc::dispatch::Dispatcher;
use kira_ipc::envelope::{CommandRequest, IpcError};
use serde_json::{json, Value};

fn fail(e: impl IntoEnvelope) -> IpcError {
    IpcError::new(e.code(), e.safe_message(), false)
}

fn text<'a>(r: &'a CommandRequest, k: &str) -> &'a str {
    r.payload.get(k).and_then(Value::as_str).unwrap_or_default()
}

fn who(r: &CommandRequest) -> Result<CharacterId, IpcError> {
    let id = text(r, "character_id");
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

fn signals(v: &[kira_emotional_engine::events::UserSignal]) -> Value {
    serde_json::to_value(v).unwrap_or(Value::Array(vec![]))
}

pub fn register(d: &mut Dispatcher, h: EmotionHandle) -> Result<(), String> {
    let hh = h.clone();
    d.register(
        "emotion.current",
        Box::new(move |r| {
            let v = hh.view(&who(r)?).map_err(fail)?;
            let state: Value = serde_json::from_str(&v.emotional_state_json).unwrap_or(Value::Null);
            Ok(json!({
                "character_id": v.character_id.as_str(), "display_name": v.display_name,
                "state": state, "memory_count": v.memory_count,
            }))
        }),
    )?;
    let hh = h.clone();
    d.register(
        "emotion.user_message",
        Box::new(move |r| {
            let s = hh
                .observe_user_message(&who(r)?, text(r, "text"), &r.request_id)
                .map_err(fail)?;
            Ok(json!({"signals": signals(&s)}))
        }),
    )?;
    let hh = h.clone();
    d.register(
        "emotion.model_user_states",
        Box::new(move |r| {
            let states: Vec<String> = r
                .payload
                .get("states")
                .and_then(Value::as_array)
                .map(|a| {
                    a.iter()
                        .filter_map(|v| v.as_str().map(String::from))
                        .collect()
                })
                .unwrap_or_default();
            let s = hh
                .process_model_signals(&who(r)?, &states, &r.request_id)
                .map_err(fail)?;
            Ok(json!({"signals": signals(&s)}))
        }),
    )?;
    d.register(
        "emotion.activate_character",
        Box::new(move |r| {
            h.advance(&who(r)?).map_err(fail)?;
            Ok(json!({"active": true}))
        }),
    )
}
