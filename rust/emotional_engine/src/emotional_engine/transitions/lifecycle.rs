//! lifecycle transitions for the emotional runtime.
use super::*;

pub(in crate::emotional_engine) fn advance(
    state: &mut EmotionalState,
    relationship: &mut RelationshipState,
    config: &RuntimeConfig,
    now: f64,
) -> Result<(), String> {
    if !now.is_finite() || now < 0.0 {
        return Err("now must be a finite non-negative timestamp".to_string());
    }
    if now < state.updated_at {
        return Err("event timestamp is older than the character state".to_string());
    }
    // Only the exact default state is an unanchored Python-loaded state.
    // Do not infer freshness from empty maps alone: a restored state may have
    // depleted energy or relationship tension while both maps are empty.
    let fresh_unanchored_state = state.updated_at == 0.0
        && state.emotions.is_empty()
        && state.behaviors.is_empty()
        && state.energy == crate::policy::DEFAULT_INITIAL_ENERGY
        && *relationship == Default::default()
        && state.last_signal.is_empty()
        && state.last_interaction == 0.0
        && state.last_user_signals.is_empty()
        && state.recent_events.is_empty()
        && state.emotion_momentum.is_empty()
        && state.active_emotion.is_none();
    let elapsed = if fresh_unanchored_state {
        0.0
    } else {
        now - state.updated_at
    };
    decay(
        &mut state.emotions,
        elapsed,
        config.emotion_half_life_s,
        config.decay_rate,
        &[],
    );
    decay(
        &mut state.behaviors,
        elapsed,
        config.behavior_half_life_s,
        config.decay_rate,
        &crate::policy::DEFAULT_INITIAL_EMOTIONAL_BEHAVIORS,
    );
    // Saturate before multiplication: elapsed * recovery_rate can overflow even
    // when both inputs are finite, and clamp() treats non-finite values as zero.
    let energy_room = (crate::policy::ENERGY_MAX - state.energy).max(0.0);
    let recovery_rate = config.energy_recovery_per_second;
    if recovery_rate > 0.0 && elapsed >= energy_room / recovery_rate {
        state.energy = crate::policy::ENERGY_MAX;
    } else {
        state.energy = clamp(state.energy + elapsed * recovery_rate);
    }
    relationship.advance_with_recovery(elapsed, config.relationship_tension_recovery_per_day);
    let momentum_decay_factor =
        0.5_f64.powf((elapsed / config.emotion_half_life_s) * config.decay_rate);
    for momentum in state.emotion_momentum.values_mut() {
        *momentum = round_three(*momentum * momentum_decay_factor);
    }
    state
        .emotion_momentum
        .retain(|_, value| value.abs() >= crate::policy::MIN_EMOTION_MOMENTUM);
    refresh_active_emotion(state);
    state.updated_at = now;
    Ok(())
}

pub(in crate::emotional_engine) fn observe_absence(
    state: &mut EmotionalState,
    relationship: &mut RelationshipState,
    config: &RuntimeConfig,
    elapsed_seconds: f64,
    now: f64,
) -> Result<(), String> {
    if !elapsed_seconds.is_finite() || elapsed_seconds < 0.0 {
        return Err("absence duration must be finite and non-negative".to_string());
    }
    if elapsed_seconds > now {
        return Err("absence duration cannot exceed the event timestamp".to_string());
    }
    advance(state, relationship, config, now)?;
    state.last_interaction = now - elapsed_seconds;
    record_event(
        state,
        config,
        "absence",
        now,
        format!(
            "{:.1}",
            elapsed_seconds / crate::policy::PROJECTION_SECONDS_PER_HOUR
        ),
    );
    Ok(())
}

pub(in crate::emotional_engine) fn observe_return(
    state: &mut EmotionalState,
    relationship: &mut RelationshipState,
    config: &RuntimeConfig,
    now: f64,
) -> Result<(), String> {
    advance(state, relationship, config, now)?;
    let gap = if state.last_interaction > 0.0 {
        (now - state.last_interaction).max(0.0)
    } else {
        0.0
    };
    apply_absence_effects(state, config, gap, now);
    state.last_interaction = now;
    record_event(
        state,
        config,
        "return",
        now,
        format!("{:.1}", gap / crate::policy::PROJECTION_SECONDS_PER_HOUR),
    );
    Ok(())
}

#[allow(clippy::too_many_arguments)]
pub(in crate::emotional_engine) fn observe_initiative(
    state: &mut EmotionalState,
    relationship: &mut RelationshipState,
    config: &RuntimeConfig,
    profile_traits: &BTreeMap<String, f64>,
    kind: &str,
    intensity: f64,
    detail: Option<&str>,
    now: f64,
) -> Result<(), String> {
    if !matches!(
        kind,
        "check_in" | "comfort" | "celebrate" | "playful_prompt" | "curiosity_prompt" | "protect"
    ) || !intensity.is_finite()
        || !(0.0..=crate::policy::ENERGY_MAX).contains(&intensity)
    {
        return Err("initiative kind or intensity is invalid".to_string());
    }
    advance(state, relationship, config, now)?;
    let (trait_name, emotion, behavior) = match kind {
        "check_in" => ("warmth", "affectionate", "gentle"),
        "comfort" => ("empathy", "protective", "gentle"),
        "celebrate" => ("confidence", "happy", "cheerful"),
        "playful_prompt" => ("playfulness", "playful", "teasing"),
        "curiosity_prompt" => ("curiosity", "curious", "focused"),
        "protect" => ("assertiveness", "protective", "protective"),
        _ => return Err("unsupported initiative kind".to_string()),
    };
    // Missing profile dimensions use a neutral 0.5 factor; approved profile traits
    // scale initiative strength in [0.5, 1.5] without changing shared policy.
    let trait_value = profile_traits.get(trait_name).copied().unwrap_or(0.5);
    if !trait_value.is_finite() || !(0.0..=1.0).contains(&trait_value) {
        return Err(format!(
            "initiative profile trait {trait_name} must be finite and within [0, 1]"
        ));
    }
    let trait_factor = crate::policy::INITIATIVE_NEUTRAL_TRAIT_FACTOR + trait_value;
    let impulse = intensity * crate::policy::INITIATIVE_INTENSITY_FACTOR * trait_factor;
    if intensity > 0.0 {
        bump_emotion(state, emotion, impulse);
        bump_behavior(
            state,
            behavior,
            impulse * crate::policy::INITIATIVE_BEHAVIOR_FACTOR,
        );
    }
    if kind == "check_in" && intensity == 0.0 {
        record_event(
            state,
            config,
            "proactive_check_in",
            now,
            detail.unwrap_or_default().to_string(),
        );
    } else {
        record_event(
            state,
            config,
            "initiative",
            now,
            format!("{kind}:{intensity:.3}:{trait_factor:.3}"),
        );
    }
    Ok(())
}

fn apply_absence_effects(state: &mut EmotionalState, config: &RuntimeConfig, gap: f64, _now: f64) {
    if gap >= config.away_after_s {
        bump_emotion(
            state,
            "affectionate",
            crate::policy::ABSENCE_AFFECTION_BOOST,
        );
        bump_emotion(state, "lonely", crate::policy::ABSENCE_LONELY_BOOST);
        bump_behavior(state, "clingy", crate::policy::ABSENCE_CLINGY_BOOST);
        if gap >= config.very_long_away_s {
            bump_emotion(
                state,
                "nostalgic",
                crate::policy::VERY_LONG_ABSENCE_NOSTALGIC_BOOST,
            );
        }
    } else if gap >= config.wait_after_s {
        bump_emotion(state, "bored", crate::policy::WAITING_BORED_BOOST);
    }
}

pub(in crate::emotional_engine) fn reset(
    state: &mut EmotionalState,
    relationship: &mut RelationshipState,
    now: f64,
) -> Result<(), String> {
    if !now.is_finite() || now < state.updated_at {
        return Err("reset timestamp must be valid and monotonic".to_string());
    }
    *state = EmotionalState {
        updated_at: now,
        ..EmotionalState::default()
    };
    *relationship = RelationshipState::default();
    Ok(())
}

pub(in crate::emotional_engine) fn record_event(
    state: &mut EmotionalState,
    config: &RuntimeConfig,
    name: &str,
    at: f64,
    detail: String,
) {
    let detail: String = detail
        .chars()
        .take(crate::policy::MAX_LIBRARY_EVENT_DETAIL_CHARS)
        .collect();
    state.recent_events.push(RecentEvent {
        name: name
            .chars()
            .take(crate::policy::MAX_LIBRARY_EVENT_NAME_CHARS)
            .collect(),
        at,
        detail,
    });
    let excess = state.recent_events.len().saturating_sub(config.event_limit);
    if excess > 0 {
        state.recent_events.drain(0..excess);
    }
}

pub(in crate::emotional_engine) fn bump_emotion(
    state: &mut EmotionalState,
    name: &str,
    amount: f64,
) {
    if !EMOTIONS.contains(&name) {
        return;
    }
    let value = state.emotions.entry(name.to_string()).or_insert(0.0);
    *value = round_three(clamp(*value + amount));
    let remove_momentum = {
        let momentum = state
            .emotion_momentum
            .entry(name.to_string())
            .or_insert(0.0);
        *momentum = round_three(
            (*momentum * crate::policy::MOMENTUM_PREVIOUS_WEIGHT
                + amount * crate::policy::MOMENTUM_NEW_WEIGHT)
                .clamp(-crate::policy::ENERGY_MAX, crate::policy::ENERGY_MAX),
        );
        momentum.abs() < crate::policy::MIN_EMOTION_MOMENTUM
    };
    if remove_momentum {
        state.emotion_momentum.remove(name);
    }
    refresh_active_emotion(state);
}

/// Select a semantic lead emotion without oscillating on near-ties.
/// A challenger must exceed the current leader by the registered switch margin;
/// an empty state needs the registered minimum score before exposing a dominant emotion.
fn refresh_active_emotion(state: &mut EmotionalState) {
    let challenger = state
        .emotions
        .iter()
        .max_by(|left, right| left.1.total_cmp(right.1))
        .map(|(name, value)| (name.clone(), *value));
    let Some((candidate, candidate_score)) = challenger else {
        state.active_emotion = None;
        return;
    };
    match state.active_emotion.clone() {
        None if candidate_score >= crate::policy::ACTIVE_EMOTION_MIN_SCORE => {
            state.active_emotion = Some(candidate)
        }
        Some(current) if !state.emotions.contains_key(&current) => {
            state.active_emotion =
                (candidate_score >= crate::policy::ACTIVE_EMOTION_MIN_SCORE).then_some(candidate);
        }
        Some(current) if current == candidate => {}
        Some(current) => {
            let current_score = state.emotions.get(&current).copied().unwrap_or(0.0);
            if candidate_score >= current_score + crate::policy::ACTIVE_EMOTION_SWITCH_MARGIN {
                state.active_emotion = Some(candidate);
            }
        }
        None => {}
    }
}

pub(in crate::emotional_engine) fn bump_behavior(
    state: &mut EmotionalState,
    name: &str,
    amount: f64,
) {
    if !BEHAVIORS.contains(&name) {
        return;
    }
    let value = state.behaviors.entry(name.to_string()).or_insert(0.0);
    *value = round_three(clamp(*value + amount));
}

pub(in crate::emotional_engine) fn adjust_behavior(
    state: &mut EmotionalState,
    name: &str,
    amount: f64,
) {
    if !BEHAVIORS.contains(&name) {
        return;
    }
    let value = state.behaviors.entry(name.to_string()).or_insert(0.0);
    *value = clamp(*value + amount);
}
