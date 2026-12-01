//! replies transitions for the emotional runtime.
use super::*;

/// Apply data-driven emotion/behavior impulses from a validated emotion-library event.
pub(in crate::emotional_engine) fn trigger_event(
    state: &mut EmotionalState,
    relationship: &mut RelationshipState,
    config: &RuntimeConfig,
    event: &str,
    detail: Option<&str>,
    now: f64,
    effects: &RuntimeEventEffects,
) -> Result<(), String> {
    effects.validate()?;
    advance(state, relationship, config, now)?;
    for (name, amount) in &effects.runtime_emotions {
        bump_emotion(state, name, *amount);
    }
    for (name, amount) in &effects.runtime_behaviors {
        bump_behavior(state, name, *amount);
    }
    record_event(
        state,
        config,
        event,
        now,
        detail.unwrap_or_default().to_string(),
    );
    Ok(())
}

pub(in crate::emotional_engine) fn observe_reply(
    state: &mut EmotionalState,
    relationship: &mut RelationshipState,
    config: &RuntimeConfig,
    emotions: Vec<String>,
    intensity: f64,
    now: f64,
) -> Result<(), String> {
    if !intensity.is_finite() || !(0.0..=crate::policy::ENERGY_MAX).contains(&intensity) {
        return Err("reply intensity must be finite and within [0, 100]".to_string());
    }
    advance(state, relationship, config, now)?;
    let level = intensity;
    let weights = crate::policy::REPLY_EMOTION_WEIGHTS;
    let mut seen_emotions = HashSet::new();
    let valid: Vec<String> = emotions
        .into_iter()
        .filter(|emotion| {
            EMOTIONS.contains(&emotion.as_str())
                && emotion.as_str() != "neutral"
                && seen_emotions.insert(emotion.clone())
        })
        .take(crate::policy::MAX_REPLY_EMOTIONS)
        .collect();

    for (index, emotion) in valid.iter().enumerate() {
        let value = clamp(level * weights[index]);
        let current = state.emotions.get(emotion).copied().unwrap_or(0.0);
        if value > current {
            bump_emotion(state, emotion, value - current);
        }
        let behaviors = crate::policy::reply_behavior_effects(emotion);
        for (name, amount) in behaviors {
            bump_behavior(
                state,
                name,
                amount * (level / crate::policy::REPLY_BEHAVIOR_INTENSITY_DIVISOR),
            );
        }
    }
    state.energy = clamp(state.energy - config.reply_energy_cost);
    record_event(state, config, "kira_reply", now, valid.join("+"));
    Ok(())
}
