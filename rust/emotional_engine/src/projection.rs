//! Stable production-facing emotion projection assembly.
//!
//! This module contains presentation thresholds and field mapping only. It does not
//! mutate character state or own emotion/self-model policy.

use crate::policy::{
    AWAY_HOURS_THRESHOLD_SECONDS, ENERGY_ACTIVE_MAX, ENERGY_EXHAUSTED_MAX, ENERGY_LOW_MAX,
    ENERGY_NORMAL_MAX, ENERGY_TIRED_MAX, PROJECTION_ACTIVE_BEHAVIOR_MIN,
    PROJECTION_DEFAULT_EMOTION_INTENSITY, PROJECTION_DEFAULT_ENERGY,
    PROJECTION_MEMORY_ID_MAX_CHARS, PROJECTION_RECENT_EVENT_COUNT,
    PROJECTION_SECONDARY_EMOTION_MIN, UNKNOWN_INTERACTION_AGE_SECONDS,
};
use serde_json::{Map, Value};

pub(crate) fn build_production_snapshot(
    state: &Value,
    learning: &Value,
    memories: Value,
    recalled: Value,
    memory_count: usize,
    now: f64,
) -> Result<Value, String> {
    let emotions = state
        .get("emotions")
        .and_then(Value::as_object)
        .ok_or_else(|| "emotion projection is invalid".to_owned())?;
    let behaviors = state
        .get("behaviors")
        .and_then(Value::as_object)
        .ok_or_else(|| "behavior projection is invalid".to_owned())?;

    let mut ranked_emotions: Vec<(String, f64)> = emotions
        .iter()
        .filter_map(|(name, value)| value.as_f64().map(|score| (name.clone(), score)))
        .collect();
    ranked_emotions.sort_by(|left, right| {
        right
            .1
            .total_cmp(&left.1)
            .then_with(|| left.0.cmp(&right.0))
    });
    let active = state.get("active_emotion").and_then(Value::as_str);
    let top = ranked_emotions
        .iter()
        .find(|item| Some(item.0.as_str()) == active)
        .cloned()
        .or_else(|| ranked_emotions.first().cloned())
        .unwrap_or_else(|| ("playful".to_owned(), PROJECTION_DEFAULT_EMOTION_INTENSITY));

    let secondary: Vec<Value> = ranked_emotions
        .iter()
        .filter(|item| item.0 != top.0 && item.1 >= PROJECTION_SECONDARY_EMOTION_MIN)
        .take(crate::policy::PROJECTION_SECONDARY_OUTPUT_COUNT)
        .map(|(name, score)| serde_json::json!([name, score.round() as i64]))
        .collect();

    let mut ranked_behaviors: Vec<(String, f64)> = behaviors
        .iter()
        .filter_map(|(name, value)| value.as_f64().map(|score| (name.clone(), score)))
        .collect();
    ranked_behaviors.sort_by(|left, right| {
        right
            .1
            .total_cmp(&left.1)
            .then_with(|| left.0.cmp(&right.0))
    });
    let active_behaviors: Vec<Value> = ranked_behaviors
        .iter()
        .filter(|item| item.1 >= PROJECTION_ACTIVE_BEHAVIOR_MIN)
        .take(crate::policy::PROJECTION_ACTIVE_BEHAVIOR_OUTPUT_COUNT)
        .map(|(name, score)| serde_json::json!([name, score.round() as i64]))
        .collect();
    let dominant_behavior = active_behaviors
        .first()
        .and_then(|item| item.get(0))
        .and_then(Value::as_str)
        .unwrap_or("balanced");

    let energy = state
        .get("energy")
        .and_then(Value::as_f64)
        .unwrap_or(PROJECTION_DEFAULT_ENERGY)
        .round() as i64;
    let energy_label = if energy <= ENERGY_EXHAUSTED_MAX {
        "exhausted"
    } else if energy <= ENERGY_TIRED_MAX {
        "tired"
    } else if energy <= ENERGY_LOW_MAX {
        "low"
    } else if energy <= ENERGY_NORMAL_MAX {
        "normal"
    } else if energy <= ENERGY_ACTIVE_MAX {
        "active"
    } else {
        "hyper"
    };

    let last_interaction = state
        .get("last_interaction")
        .and_then(Value::as_f64)
        .unwrap_or(0.0);
    let age = if last_interaction > 0.0 {
        (now - last_interaction).max(0.0)
    } else {
        UNKNOWN_INTERACTION_AGE_SECONDS
    };
    let traits = learning
        .get("profile")
        .and_then(|value| value.get("traits"))
        .cloned()
        .unwrap_or_else(|| serde_json::json!({}));
    let recent_events = state
        .get("recent_events")
        .cloned()
        .unwrap_or_else(|| serde_json::json!([]));
    let initiative_event = recent_events
        .as_array()
        .and_then(|items| {
            items.iter().rev().find(|item| {
                matches!(
                    item.get("name").and_then(Value::as_str),
                    Some("initiative") | Some("proactive_check_in")
                )
            })
        })
        .cloned()
        .unwrap_or_else(|| serde_json::json!({}));
    let secondary_name = secondary
        .first()
        .and_then(|item| item.get(0))
        .and_then(Value::as_str)
        .unwrap_or("");
    let behavior_scores: Map<String, Value> = behaviors
        .iter()
        .filter_map(|(name, value)| {
            value
                .as_f64()
                .map(|score| (name.clone(), serde_json::json!(score.round() as i64)))
        })
        .collect();
    let updated = state
        .get("updated_at")
        .and_then(Value::as_f64)
        .unwrap_or(now);

    Ok(serde_json::json!({
        "emotion": top.0.clone(), "intensity": top.1.round() as i64,
        "secondary": secondary_name, "secondary_emotions": secondary.clone(),
        "user_states": state.get("last_user_signals").cloned().unwrap_or_else(|| serde_json::json!([])),
        "away_hours": if age >= AWAY_HOURS_THRESHOLD_SECONDS { (age / crate::policy::PROJECTION_SECONDS_PER_HOUR * crate::policy::PROJECTION_AWAY_HOURS_PRECISION).round() / crate::policy::PROJECTION_AWAY_HOURS_PRECISION } else { 0.0 },
        "age": age, "energy": energy, "energy_label": energy_label,
        "behavior": dominant_behavior, "dominant_behavior": dominant_behavior,
        "behaviors": active_behaviors.clone(), "behavior_scores": behavior_scores,
        "relationship": state.get("relationship").cloned().unwrap_or_else(|| serde_json::json!({})),
        "emotional_memories": recalled.clone(), "recalled_memories": recalled,
        "memories": memories, "emotional_memory_count": memory_count,
        "personality_traits": traits,
        "emotional_components": state.get("emotion_momentum").cloned().unwrap_or_else(|| serde_json::json!({})),
        "last_initiative": initiative_event.get("at").and_then(Value::as_f64).unwrap_or(0.0),
        "last_initiative_memory_id": if initiative_event.get("name").and_then(Value::as_str) == Some("proactive_check_in") {
            initiative_event.get("detail").and_then(Value::as_str).unwrap_or("").chars().take(PROJECTION_MEMORY_ID_MAX_CHARS).collect::<String>()
        } else { String::new() },
        "updated": updated, "recent_events": recent_events,
        "runtime_emotion": top.0, "runtime_intensity": top.1.round() as i64,
        "runtime_behaviors": active_behaviors
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn projection_keeps_active_emotion_and_energy_contract() {
        let state = serde_json::json!({
            "emotions": {"joy": 42.0, "calm": 30.0},
            "behaviors": {"warm": 24.0, "balanced": 12.0},
            "active_emotion": "calm",
            "energy": 80.0,
            "last_interaction": 100.0,
            "updated_at": 200.0,
            "recent_events": []
        });
        let result = build_production_snapshot(
            &state,
            &serde_json::json!({"profile":{"traits":{"kind":0.8}}}),
            serde_json::json!([]),
            serde_json::json!([]),
            0,
            200.0,
        )
        .expect("projection");
        assert_eq!(result["emotion"], "calm");
        assert_eq!(result["energy_label"], "active");
        assert_eq!(result["behavior"], "warm");
        assert_eq!(result["personality_traits"]["kind"], 0.8);
    }
}
