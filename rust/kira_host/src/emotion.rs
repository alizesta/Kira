//! `emotion.*` handlers over the Rust Emotion owner. Scope-checked per character; the
//! request id is the idempotency event id so a replayed request cannot double-apply.
use kira_app::memory_emotion::EmotionHandle;
use kira_core::boundary::IntoEnvelope;
use kira_core::CharacterId;
use kira_emotional_engine::events::FeedbackCategory;
use kira_emotional_engine::{UserSignal, UserTurn};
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

/// RFC 3339 UTC timestamp from epoch seconds (Howard Hinnant civil-from-days).
fn rfc3339_utc(epoch: f64) -> String {
    let secs = if epoch.is_finite() && epoch > 0.0 { epoch as i64 } else { 0 };
    let (days, rem) = (secs.div_euclid(86_400), secs.rem_euclid(86_400));
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    format!("{y:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}Z", rem / 3600, rem % 3600 / 60, rem % 60)
}

fn top_entry(map: Option<&serde_json::Map<String, Value>>, prefer: Option<&str>) -> Option<(String, f64)> {
    let map = map?;
    let mut ranked: Vec<(String, f64)> = map
        .iter()
        .filter_map(|(k, v)| v.as_f64().map(|n| (k.clone(), n)))
        .collect();
    ranked.sort_by(|a, b| b.1.total_cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    prefer
        .and_then(|p| ranked.iter().find(|e| e.0 == p).cloned())
        .or_else(|| ranked.first().cloned())
}

/// The `mood.current` contract (ADR-003): the Core derives intensity (0..1) from the
/// emotional engine state; the UI never computes it.
pub(crate) fn mood_payload(character_id: &str, state: &Value, now_epoch: f64) -> Value {
    let active = state.get("active_emotion").and_then(Value::as_str);
    let (label, score) = top_entry(state.get("emotions").and_then(Value::as_object), active)
        .unwrap_or_else(|| ("calm".to_owned(), 0.0));
    let intensity = (score / 100.0).clamp(0.0, 1.0);
    let behavior = top_entry(state.get("behaviors").and_then(Value::as_object), None)
        .filter(|(_, s)| *s > 0.0)
        .map(|(name, _)| name);
    let updated = state.get("updated_at").and_then(Value::as_f64).filter(|v| *v > 0.0).unwrap_or(now_epoch);
    let mut out = json!({
        "character_id": character_id,
        "intensity": intensity,
        "label": label,
        "updated_at": rfc3339_utc(updated),
    });
    if let Some(b) = behavior {
        out["behavior"] = Value::String(b);
    }
    out
}

#[cfg(test)]
mod mood_tests {
    use super::*;

    #[test]
    fn mood_bounds_and_shape() {
        let st = json!({"updated_at": 86400.0, "emotions": {"joy": 250.0, "calm": 30.0}, "behaviors": {"playful": 40.0}, "active_emotion": "calm"});
        let m = mood_payload("kira", &st, 0.0);
        assert_eq!(m["label"], "calm");
        assert!((m["intensity"].as_f64().unwrap() - 0.3).abs() < 1e-9);
        assert_eq!(m["behavior"], "playful");
        assert_eq!(m["updated_at"], "1970-01-02T00:00:00Z");
        let hi = mood_payload("kira", &json!({"emotions": {"joy": 250.0}}), 0.0);
        assert_eq!(hi["intensity"].as_f64().unwrap(), 1.0);
        let lo = mood_payload("kira", &json!({"emotions": {"joy": -5.0}}), 0.0);
        assert_eq!(lo["intensity"].as_f64().unwrap(), 0.0);
        assert!(mood_payload("kira", &Value::Null, 0.0).get("behavior").is_none());
    }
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
        "mood.current",
        Box::new(move |r| {
            let id = who(r)?;
            let v = hh.view(&id).map_err(fail)?;
            let state: Value = serde_json::from_str(&v.emotional_state_json).unwrap_or(Value::Null);
            let now = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_secs_f64())
                .unwrap_or(0.0);
            Ok(mood_payload(id.as_str(), &state, now))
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
<<<<<<< HEAD
    let handle = h.clone();
=======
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
            let category = kira_emotional_engine::events::FeedbackCategory::parse(text(r, "category"))
                .ok_or_else(|| IpcError::new("invalid_payload", "unknown feedback category", false))?;
            let confidence = r.payload.get("confidence").and_then(Value::as_f64).unwrap_or(1.0);
            let applied = hh
                .observe_feedback(&who(r)?, category, confidence, &r.request_id)
                .map_err(fail)?;
            Ok(json!({"applied": applied}))
        }),
    )?;
>>>>>>> a85d06eaa95e2f67dcce9f98de141a22e611b915
    d.register(
        "emotion.activate_character",
        Box::new(move |r| {
            handle.advance(&who(r)?).map_err(fail)?;
            Ok(json!({"active": true}))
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
            let intensity: f64 = r
                .payload
                .get("intensity")
                .and_then(Value::as_f64)
                .unwrap_or(0.0);
            if !intensity.is_finite() {
                return Err(IpcError::new("invalid_payload", "intensity must be finite", false));
            }
            hh.observe_reply(&id, &emotions, intensity, text(r, "text"), text(r, "event_id"))
                .map_err(fail)?;
            Ok(json!({"applied": true}))
        }),
    )?;
    let hh = h.clone();
    d.register(
        "emotion.feedback",
        Box::new(move |r| {
            let id = who(r)?;
            let category = FeedbackCategory::parse(text(r, "category")).ok_or_else(|| {
                IpcError::new("invalid_payload", "unknown feedback category", false)
            })?;
            let confidence: f64 = r
                .payload
                .get("evidence_confidence")
                .and_then(Value::as_f64)
                .unwrap_or(1.0);
            if !confidence.is_finite() || !(0.0..=1.0).contains(&confidence) {
                return Err(IpcError::new("invalid_payload", "evidence_confidence must be 0..=1", false));
            }
            hh.observe_feedback(&id, category, confidence, text(r, "event_id"))
                .map_err(fail)?;
            Ok(json!({"applied": true}))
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
            let model_weight: f64 = r
                .payload
                .get("model_weight")
                .and_then(Value::as_f64)
                .unwrap_or(0.0);
            let turn = UserTurn {
                signals: signals.iter().filter_map(|s| UserSignal::parse(s)).collect(),
                model_signals: model_signals.iter().filter_map(|s| UserSignal::parse(s)).collect(),
                model_weight,
            };
            hh.observe_user_turn(&id, &turn, text(r, "event_id")).map_err(fail)?;
            Ok(json!({"applied": true}))
        }),
    )?;
    let hh = h.clone();
    d.register(
        "emotion.memory_event",
        Box::new(move |r| {
            let id = who(r)?;
            let kind = text(r, "kind");
            let text_val = text(r, "text");
            let impact: f64 = r.payload.get("impact").and_then(Value::as_f64).unwrap_or(0.0);
            let signal = text(r, "signal");
            let signal = if signal.trim().is_empty() {
                None
            } else {
                Some(signal)
            };
            hh.observe_memory_event(&id, kind, text_val, impact, signal.as_deref(), text(r, "event_id"))
                .map_err(fail)?;
            Ok(json!({"applied": true}))
        }),
    )?;
    let hh = h.clone();
    d.register(
        "introspection.user_confirmed_capability",
        Box::new(move |r| {
            let id = who(r)?;
            let capability = text(r, "capability");
            let evidence_id = text(r, "evidence_id");
            if capability.trim().is_empty() || evidence_id.trim().is_empty() {
                return Err(IpcError::new("invalid_payload", "capability and evidence_id are required", false));
            }
            let confidence: f64 = r
                .payload
                .get("confidence")
                .and_then(Value::as_f64)
                .unwrap_or(0.0);
            if !confidence.is_finite() || !(0.0..=1.0).contains(&confidence) {
                return Err(IpcError::new("invalid_payload", "confidence must be 0..=1", false));
            }
            let limit = text(r, "limit");
            let limit = if limit.trim().is_empty() { None } else { Some(limit) };
            let correction: bool = r.payload.get("correction").and_then(Value::as_bool).unwrap_or(false);
            let result = hh
                .record_user_confirmed_capability(
                    &id, capability, evidence_id, confidence, limit.as_deref(), correction,
                )
                .map_err(fail)?;
            let outcome: Value = serde_json::from_str(&result).unwrap_or(Value::Null);
            Ok(json!({"capability": outcome}))
        }),
    )?;
    let hh = h.clone();
    d.register(
        "introspection.self_model",
        Box::new(move |r| {
            let id = who(r)?;
            let view = hh.view(&id).map_err(fail)?;
            let state: Value = serde_json::from_str(&view.emotional_state_json).unwrap_or(Value::Null);
            Ok(json!({
                "character_id": view.character_id.as_str(),
                "display_name": view.display_name,
                "identity_version": view.identity_version,
                "state": state,
                "verified_capabilities": view.verified_capabilities,
                "inferred_capabilities": view.inferred_capabilities,
                "unknown_capabilities": view.unknown_capabilities,
                "limits": view.limits,
                "active_reflection": view.active_reflection,
                "memory_count": view.memory_count,
                "read_only": true,
            }))
        }),
    )
}
