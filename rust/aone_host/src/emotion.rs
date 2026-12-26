//! `emotion.*` handlers over the Rust Emotion owner. AOne-scoped and identity-checked; the
//! request id is the idempotency event id so a replayed request cannot double-apply.
use aone_app::memory_emotion::EmotionHandle;
use aone_core::boundary::IntoEnvelope;
use aone_core::CharacterId;
use aone_emotional_engine::{UserSignal, UserTurn};
use aone_ipc::dispatch::Dispatcher;
use aone_ipc::envelope::{CommandRequest, IpcError};
use serde_json::{json, Value};

fn fail(e: impl IntoEnvelope) -> IpcError {
    IpcError::new(e.code(), e.safe_message(), false)
}

fn text<'a>(r: &'a CommandRequest, k: &str) -> &'a str {
    r.payload.get(k).and_then(Value::as_str).unwrap_or_default()
}

fn who(r: &CommandRequest) -> Result<CharacterId, IpcError> {
    let id = text(r, "character_id");
    if id != "kira" {
        return Err(IpcError::new("unknown_character", "only AOne is available", false));
    }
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

fn signals(v: &[aone_emotional_engine::events::UserSignal]) -> Value {
    serde_json::to_value(v).unwrap_or(Value::Array(vec![]))
}

pub fn register(d: &mut Dispatcher, h: EmotionHandle) -> Result<(), String> {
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
    let hh = h.clone();
    d.register(
        "introspection.self_model",
        Box::new(move |r| {
            let v = hh.view(&who(r)?).map_err(fail)?;
            Ok(json!({
                "character_id": v.character_id.as_str(),
                "verified_capabilities": v.verified_capabilities,
                "inferred_capabilities": v.inferred_capabilities,
                "unknown_capabilities": v.unknown_capabilities,
                "limits": v.limits,
                "active_reflection": v.active_reflection,
            }))
        }),
    )?;
    // Explicit user action only; model output must never be routed here.
    let hh = h.clone();
    d.register(
        "introspection.user_confirmed_capability",
        Box::new(move |r| {
            let out = hh
                .record_user_confirmed_capability(
                    &who(r)?,
                    text(r, "capability"),
                    &r.request_id,
                    r.payload.get("confidence").and_then(Value::as_f64).unwrap_or(1.0),
                    r.payload.get("limit").and_then(Value::as_str),
                    r.payload.get("correction").and_then(Value::as_bool).unwrap_or(false),
                )
                .map_err(fail)?;
            serde_json::from_str(&out).map_err(|_| {
                IpcError::new("internal_error", "invalid introspection result", false)
            })
        }),
    )?;
    let hh = h.clone();
    d.register(
        "emotion.feedback",
        Box::new(move |r| {
            let category = aone_emotional_engine::events::FeedbackCategory::parse(text(r, "category"))
                .ok_or_else(|| IpcError::new("invalid_payload", "unknown feedback category", false))?;
            let confidence = r.payload.get("confidence").and_then(Value::as_f64).unwrap_or(1.0);
            let applied = hh
                .observe_feedback(&who(r)?, category, confidence, &r.request_id)
                .map_err(fail)?;
            Ok(json!({"applied": applied}))
        }),
    )?;
    let hh = h.clone();
    d.register(
        "emotion.reply",
        Box::new(move |r| {
            let id = who(r)?;
            let emotions: Vec<String> = r
                .payload
                .get("emotions")
                .and_then(Value::as_array)
                .map(|a| {
                    a.iter()
                        .filter_map(|v| v.as_str().map(String::from))
                        .collect()
                })
                .unwrap_or_default();
            let intensity = r
                .payload
                .get("intensity")
                .and_then(Value::as_f64)
                .unwrap_or(0.0);
            if !intensity.is_finite() || !(0.0..=100.0).contains(&intensity) {
                return Err(IpcError::new(
                    "invalid_payload",
                    "intensity must be 0..=100",
                    false,
                ));
            }
            let (accepted, level) = hh
                .observe_reply(&id, &emotions, intensity, text(r, "text"), &r.request_id)
                .map_err(fail)?;
            Ok(json!({"applied": true, "emotions": accepted, "intensity": level}))
        }),
    )?;
    let hh = h.clone();
    d.register(
        "emotion.user_turn",
        Box::new(move |r| {
            let id = who(r)?;
            let signals: Vec<String> = r
                .payload
                .get("signals")
                .and_then(Value::as_array)
                .map(|a| {
                    a.iter()
                        .filter_map(|v| v.as_str().map(String::from))
                        .collect()
                })
                .unwrap_or_default();
            let model_signals: Vec<String> = r
                .payload
                .get("model_signals")
                .and_then(Value::as_array)
                .map(|a| {
                    a.iter()
                        .filter_map(|v| v.as_str().map(String::from))
                        .collect()
                })
                .unwrap_or_default();
            let model_weight = r
                .payload
                .get("model_weight")
                .and_then(Value::as_f64)
                .unwrap_or(0.0);
            let turn = UserTurn {
                signals: signals.iter().filter_map(|s| UserSignal::parse(s)).collect(),
                model_signals: model_signals
                    .iter()
                    .filter_map(|s| UserSignal::parse(s))
                    .collect(),
                model_weight,
            };
            hh.observe_user_turn(&id, &turn, &r.request_id).map_err(fail)?;
            Ok(json!({"applied": true}))
        }),
    )?;
    let hh = h.clone();
    d.register(
        "emotion.memory_event",
        Box::new(move |r| {
            let id = who(r)?;
            let kind = text(r, "kind");
            let body = text(r, "text");
            let impact = r.payload.get("impact").and_then(Value::as_f64).unwrap_or(0.0);
            let signal = text(r, "signal");
            let signal = if signal.trim().is_empty() {
                None
            } else {
                Some(signal)
            };
            let applied = hh
                .observe_memory_event(&id, kind, body, impact, signal, &r.request_id)
                .map_err(fail)?;
            Ok(json!({"applied": applied}))
        }),
    )?;
    Ok(())
}
