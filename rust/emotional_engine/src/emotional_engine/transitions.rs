//! Pure deterministic state transitions; this module has no Python/PyO3 dependency.
use super::config::RuntimeConfig;
use super::signal_effects::{signal_effects, SignalEffects, BEHAVIORS, EMOTIONS};
use super::state::{clamp, decay, round_three, EmotionalState, RecentEvent};
use crate::events::{FeedbackCategory, RuntimeEventEffects, UserSignal};
use crate::relationship::RelationshipState;
use std::collections::{BTreeMap, HashSet};

pub(super) fn advance(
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
        &[
            // Reuse the canonical initial behavior profile from the policy registry.
            &crate::policy::DEFAULT_INITIAL_EMOTIONAL_BEHAVIORS
        ],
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
    let momentum_decay_factor = 0.5_f64.powf(
        (elapsed / config.emotion_half_life_s) * config.decay_rate,
    );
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

pub(super) fn observe_user_message(
    state: &mut EmotionalState,
    relationship: &mut RelationshipState,
    config: &RuntimeConfig,
    signals: Vec<String>,
    now: f64,
) -> Result<(), String> {
    observe_user_message_with_confidence(state, relationship, config, signals, now, crate::policy::DEFAULT_CLASSIFIER_CONFIDENCE)
}

pub(super) fn observe_user_message_with_confidence(
    state: &mut EmotionalState,
    relationship: &mut RelationshipState,
    config: &RuntimeConfig,
    signals: Vec<String>,
    now: f64,
    confidence: f64,
) -> Result<(), String> {
    if !confidence.is_finite() || !(0.0..=1.0).contains(&confidence) {
        return Err("classifier confidence must be finite and within [0, 1]".to_string());
    }
    let mut seen = HashSet::new();
    let signals: Vec<String> = signals
        .into_iter()
        .filter(|signal| seen.insert(signal.clone()))
        .collect();

    // Python EmotionalRuntime ignores unrecognized classifier tags but still
    // records the message, charges energy once and counts one relationship message.
    // Keep the original deduplicated tag list for snapshot parity; only recognized
    // tags participate in the typed relationship and emotion transitions.
    let recognized: Vec<(String, UserSignal, SignalEffects)> = signals
        .iter()
        .filter_map(|signal| {
            let parsed = UserSignal::parse(signal)?;
            let effects = signal_effects(signal)?;
            Some((signal.clone(), parsed, effects))
        })
        .collect();
    let parsed: Vec<UserSignal> = recognized.iter().map(|(_, parsed, _)| *parsed).collect();

    advance(state, relationship, config, now)?;
    state.energy = clamp(state.energy - config.user_message_energy_cost);
    for (signal, _parsed, (emotions, behaviors, suppressions)) in recognized {
        for (name, amount) in emotions {
            bump_emotion(state, name, *amount * confidence);
        }
        for (name, amount) in behaviors {
            bump_behavior(state, name, *amount * confidence);
        }
        for (name, amount) in suppressions {
            adjust_behavior(state, name, *amount * confidence);
        }
        state.last_signal = signal;
    }

    let gap = if state.last_interaction > 0.0 {
        (now - state.last_interaction).max(0.0)
    } else {
        0.0
    };
    if gap >= config.away_after_s {
        bump_emotion(state, "affectionate", crate::policy::ABSENCE_AFFECTION_BOOST);
        bump_emotion(state, "lonely", crate::policy::ABSENCE_LONELY_BOOST);
        bump_behavior(state, "clingy", crate::policy::ABSENCE_CLINGY_BOOST);
        if gap >= config.very_long_away_s {
            bump_emotion(state, "nostalgic", crate::policy::VERY_LONG_ABSENCE_NOSTALGIC_BOOST);
        }
        record_event(
            state,
            config,
            "reunion_after_absence",
            now,
            format!("{:.1}", gap / crate::policy::PROJECTION_SECONDS_PER_HOUR),
        );
    } else if gap >= config.wait_after_s {
        bump_emotion(state, "bored", crate::policy::WAITING_BORED_BOOST);
    }

    state.last_interaction = now;
    state.last_user_signals = signals.clone();
    record_event(state, config, "user_message", now, signals.join(","));
    let mut relationship_deltas = config.relationship_deltas;
    relationship_deltas.thanks_closeness *= confidence;
    relationship_deltas.thanks_comfort *= confidence;
    relationship_deltas.apology_tension *= confidence;
    relationship_deltas.apology_trust *= confidence;
    relationship_deltas.hostile_tension *= confidence;
    relationship_deltas.hostile_comfort *= confidence;
    relationship.on_user_signals(&parsed, true, &relationship_deltas);
    if signals.is_empty() {
        state.last_signal.clear();
    }
    Ok(())
}

pub(super) fn on_model_signals(
    state: &mut EmotionalState,
    relationship: &mut RelationshipState,
    config: &RuntimeConfig,
    signals: Vec<String>,
    now: f64,
    weight: f64,
) -> Result<(), String> {
    if !weight.is_finite() || !(0.0..=1.0).contains(&weight) {
        return Err("model signal weight must be finite and within [0, 1]".to_string());
    }
    advance(state, relationship, config, now)?;

    let already_seen: HashSet<String> = state.last_user_signals.iter().cloned().collect();
    let mut submitted = HashSet::new();
    let mut new_signals = Vec::new();
    let mut parsed_signals = Vec::new();

    for signal in signals {
        if !submitted.insert(signal.clone()) || already_seen.contains(&signal) {
            continue;
        }
        let Some(parsed) = UserSignal::parse(&signal) else {
            continue;
        };
        let Some((emotions, behaviors, suppressions)) = signal_effects(&signal) else {
            continue;
        };

        for (name, amount) in emotions {
            bump_emotion(state, name, amount * weight);
        }
        for (name, amount) in behaviors {
            bump_behavior(state, name, amount * weight);
        }
        for (name, amount) in suppressions {
            adjust_behavior(state, name, amount * weight);
        }
        new_signals.push(signal);
        parsed_signals.push(parsed);
    }

    if new_signals.is_empty() {
        return Ok(());
    }

    state.last_user_signals.extend(new_signals.iter().cloned());
    record_event(
        state,
        config,
        "model_user_signal",
        now,
        new_signals.join(","),
    );
    let mut relationship_deltas = config.relationship_deltas;
    relationship_deltas.thanks_closeness *= weight;
    relationship_deltas.thanks_comfort *= weight;
    relationship_deltas.apology_tension *= weight;
    relationship_deltas.apology_trust *= weight;
    relationship_deltas.hostile_tension *= weight;
    relationship_deltas.hostile_comfort *= weight;
    relationship.on_user_signals(&parsed_signals, false, &relationship_deltas);
    Ok(())
}

pub(super) fn advance_relationship(
    relationship: &mut RelationshipState,
    config: &RuntimeConfig,
    elapsed_seconds: f64,
) {
    relationship.advance_with_recovery(
        elapsed_seconds,
        config.relationship_tension_recovery_per_day,
    );
}

pub(super) fn observe_relationship_signals(
    relationship: &mut RelationshipState,
    config: &RuntimeConfig,
    signals: Vec<String>,
    count_message: bool,
) -> Result<(), String> {
    let parsed: Option<Vec<UserSignal>> = signals
        .iter()
        .map(|value| UserSignal::parse(value))
        .collect();
    let parsed = parsed.ok_or_else(|| "unsupported relationship signal".to_string())?;
    relationship.on_user_signals(&parsed, count_message, &config.relationship_deltas);
    Ok(())
}

pub(super) fn observe_relationship_reply(
    relationship: &mut RelationshipState,
    config: &RuntimeConfig,
    emotions: Vec<String>,
) {
    relationship.on_reply(&emotions, &config.relationship_deltas);
}

pub(super) fn observe_relationship_feedback(
    state: &mut EmotionalState,
    relationship: &mut RelationshipState,
    config: &RuntimeConfig,
    category: &str,
) -> Result<(), String> {
    observe_relationship_feedback_with_confidence(state, relationship, config, category, crate::policy::DEFAULT_CLASSIFIER_CONFIDENCE)
}

pub(super) fn observe_relationship_feedback_with_confidence(
    state: &mut EmotionalState,
    relationship: &mut RelationshipState,
    config: &RuntimeConfig,
    category: &str,
    confidence: f64,
) -> Result<(), String> {
    if !confidence.is_finite() || !(0.0..=1.0).contains(&confidence) {
        return Err("feedback confidence must be finite and within [0, 1]".to_string());
    }
    let parsed = FeedbackCategory::parse(category)
        .ok_or_else(|| "unsupported feedback category".to_string())?;
    let effects = crate::policy::feedback_emotion_effects(parsed);
    for (emotion, amount) in effects {
        bump_emotion(state, emotion, *amount * confidence);
    }
    let mut deltas = config.relationship_deltas;
    deltas.liked_feedback_comfort *= confidence;
    deltas.liked_feedback_trust *= confidence;
    deltas.disliked_teasing_comfort *= confidence;
    deltas.disliked_teasing_trust *= confidence;
    deltas.disliked_teasing_tension *= confidence;
    deltas.accuracy_correction_trust *= confidence;
    relationship.on_feedback(parsed, &deltas);
    Ok(())
}

/// Apply data-driven emotion/behavior impulses from a validated emotion-library event.
pub(super) fn trigger_event(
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

pub(super) fn observe_reply(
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
            "happy" => &[("cheerful", 8.0)],
            "sad" => &[("quiet", 8.0), ("gentle", 10.0)],
            "angry" => &[("stubborn", 6.0)],
            "fearful" => &[("reserved", 8.0), ("quiet", 6.0)],
            "disgusted" => &[("reserved", 5.0)],
            "proud" => &[("playful", 6.0)],
            "smug" => &[("teasing", 9.0)],
            "playful" => &[("playful", 10.0)],
            "teasing" => &[("teasing", 10.0)],
            "tsundere" => &[("tsundere", 10.0), ("stubborn", 5.0)],
            "affectionate" => &[("affectionate", 10.0), ("gentle", 6.0)],
            "flirty" => &[("flirty", 10.0)],
            "shy" | "embarrassed" => &[("reserved", 6.0)],
            "jealous" => &[("sulking", 8.0)],
            "laughing" => &[("playful", 10.0)],
            "protective" => &[("protective", 10.0)],
            "excited" => &[("energetic", 10.0), ("cheerful", 8.0)],
            "thinking" => &[("focused", 8.0)],
            "calm" => &[("gentle", 6.0)],
            _ => &[],
        };
        for (name, amount) in behaviors {
            bump_behavior(state, name, amount * (level / crate::policy::REPLY_BEHAVIOR_INTENSITY_DIVISOR));
        }
    }
    state.energy = clamp(state.energy - config.reply_energy_cost);
    record_event(state, config, "kira_reply", now, valid.join("+"));
    Ok(())
}

pub(super) fn observe_absence(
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
        format!("{:.1}", elapsed_seconds / 3_600.0),
    );
    Ok(())
}

pub(super) fn observe_return(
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
        format!("{:.1}", gap / 3_600.0),
    );
    Ok(())
}

pub(super) fn observe_initiative(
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
        || !(0.0..=100.0).contains(&intensity)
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
    let trait_factor = 0.5 + trait_value;
    let impulse = intensity * 0.25 * trait_factor;
    if intensity > 0.0 {
        bump_emotion(state, emotion, impulse);
        bump_behavior(state, behavior, impulse * 0.6);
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
        bump_emotion(state, "affectionate", 12.0);
        bump_emotion(state, "lonely", 5.0);
        bump_behavior(state, "clingy", 5.0);
        if gap >= config.very_long_away_s {
            bump_emotion(state, "nostalgic", 10.0);
        }
    } else if gap >= config.wait_after_s {
        bump_emotion(state, "bored", 6.0);
    }
}

pub(super) fn reset(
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

fn record_event(
    state: &mut EmotionalState,
    config: &RuntimeConfig,
    name: &str,
    at: f64,
    detail: String,
) {
    let detail: String = detail.chars().take(180).collect();
    state.recent_events.push(RecentEvent {
        name: name.chars().take(80).collect(),
        at,
        detail,
    });
    let excess = state.recent_events.len().saturating_sub(config.event_limit);
    if excess > 0 {
        state.recent_events.drain(0..excess);
    }
}

fn bump_emotion(state: &mut EmotionalState, name: &str, amount: f64) {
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
        *momentum = round_three((*momentum * 0.75 + amount * 0.25).clamp(-100.0, 100.0));
        momentum.abs() < 0.05
    };
    if remove_momentum {
        state.emotion_momentum.remove(name);
    }
    refresh_active_emotion(state);
}

/// Select a semantic lead emotion without oscillating on near-ties.
/// A challenger must exceed the current leader by 8 points; an empty state
/// needs a minimum score of 8 before exposing a dominant emotion.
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
        None if candidate_score >= 8.0 => state.active_emotion = Some(candidate),
        Some(current) if !state.emotions.contains_key(&current) => {
            state.active_emotion = (candidate_score >= 8.0).then_some(candidate);
        }
        Some(current) if current == candidate => {}
        Some(current) => {
            let current_score = state.emotions.get(&current).copied().unwrap_or(0.0);
            if candidate_score >= current_score + 8.0 {
                state.active_emotion = Some(candidate);
            }
        }
        None => {}
    }
}

fn bump_behavior(state: &mut EmotionalState, name: &str, amount: f64) {
    if !BEHAVIORS.contains(&name) {
        return;
    }
    let value = state.behaviors.entry(name.to_string()).or_insert(0.0);
    *value = round_three(clamp(*value + amount));
}

fn adjust_behavior(state: &mut EmotionalState, name: &str, amount: f64) {
    if !BEHAVIORS.contains(&name) {
        return;
    }
    let value = state.behaviors.entry(name.to_string()).or_insert(0.0);
    *value = clamp(*value + amount);
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;

    /// A Python-loaded fresh state has updated=0 and no materialized behaviors.
    fn python_like_state() -> EmotionalState {
        EmotionalState {
            updated_at: 0.0,
            behaviors: BTreeMap::new(),
            ..EmotionalState::default()
        }
    }

    #[test]
    fn character_decay_rate_scales_emotion_and_behavior_half_lives_in_rust() {
        let mut state = EmotionalState {
            updated_at: 0.0,
            emotions: BTreeMap::from([("happy".to_owned(), 100.0)]),
            behaviors: BTreeMap::from([("playful".to_owned(), 100.0)]),
            ..EmotionalState::default()
        };
        let config = RuntimeConfig { decay_rate: 2.0, ..RuntimeConfig::default() };
        advance(&mut state, &config, 1_320.0).unwrap();
        assert_eq!(state.emotions.get("happy"), Some(&25.0));
        assert_eq!(state.behaviors.get("playful"), Some(&36.25));
    }

    #[test]
    fn first_advance_seeds_behavior_baseline_before_user_signal_impulses() {
        let config = RuntimeConfig::default();
        let now = 50_000.25;
        let cases = [
            ("praise", "playful", 23.0),
            ("flirt", "affectionate", 26.0),
            ("thanks", "affectionate", 22.0),
            ("joke", "playful", 35.0),
            ("joke", "teasing", 20.0),
            ("bored", "playful", 31.0),
            ("achievement", "playful", 23.0),
            ("gaming", "playful", 27.0),
        ];

        for (signal, behavior, expected) in cases {
            let mut state = python_like_state();
            observe_user_message(&mut state, &config, vec![signal.to_string()], now).unwrap();
            assert_eq!(
                state.behaviors[behavior].round(),
                expected,
                "{signal}/{behavior}"
            );
            assert_eq!(state.behaviors["sarcastic"], 6.0, "{signal}: baseline");
        }
    }

    #[test]
    fn first_advance_seeds_baseline_before_reply_behavior_impulses() {
        let config = RuntimeConfig::default();
        let now = 50_000.25;
        let cases = [
            ("proud", "playful", 21.0),
            ("smug", "teasing", 17.0),
            ("playful", "playful", 25.0),
            ("teasing", "teasing", 18.0),
            ("affectionate", "affectionate", 24.0),
            ("laughing", "playful", 25.0),
        ];

        for (emotion, behavior, expected) in cases {
            let mut state = python_like_state();
            observe_reply(&mut state, &config, vec![emotion.to_string()], 60.0, now).unwrap();
            assert_eq!(
                state.behaviors[behavior].round(),
                expected,
                "{emotion}/{behavior}"
            );
            assert_eq!(state.behaviors["sarcastic"], 6.0, "{emotion}: baseline");
        }
    }

    #[test]
    fn first_advance_seeds_baseline_before_configured_library_event_impulses() {
        let config = RuntimeConfig::default();
        let now = 50_000.25;
        let effects = RuntimeEventEffects {
            runtime_emotions: BTreeMap::from([
                ("laughing".to_string(), 18.0),
                ("playful".to_string(), 14.0),
            ]),
            runtime_behaviors: BTreeMap::from([
                ("playful".to_string(), 14.0),
                ("teasing".to_string(), 8.0),
            ]),
        };
        let mut state = python_like_state();

        trigger_event(&mut state, &config, "game_funny", None, now, &effects).unwrap();

        assert_eq!(state.behaviors["playful"], 29.0);
        assert_eq!(state.behaviors["teasing"], 16.0);
        assert_eq!(state.behaviors["affectionate"], 14.0);
        assert_eq!(state.behaviors["sarcastic"], 6.0);
    }

    #[test]
    fn first_advance_seeds_baseline_for_batch_and_model_signal_paths() {
        let config = RuntimeConfig::default();
        let now = 50_000.25;
        let mut batch = python_like_state();

        observe_user_message(
            &mut batch,
            &config,
            vec![
                "thanks".to_string(),
                "praise".to_string(),
                "thanks".to_string(),
            ],
            now,
        )
        .unwrap();

        assert_eq!(batch.behaviors["affectionate"], 22.0);
        assert_eq!(batch.behaviors["playful"], 23.0);

        let mut model = python_like_state();
        on_model_signals(&mut model, &config, vec!["flirt".to_string()], now, 0.6).unwrap();

        assert_eq!(model.behaviors["affectionate"], 21.2);
        assert_eq!(model.behaviors["playful"], 15.0);
        assert_eq!(model.behaviors["sarcastic"], 6.0);
    }

    #[test]
    fn unknown_user_signal_only_materializes_python_behavior_baseline() {
        let config = RuntimeConfig::default();
        let now = 50_000.25;
        let mut state = python_like_state();

        observe_user_message(
            &mut state,
            &config,
            vec!["not_a_real_signal".to_string()],
            now,
        )
        .unwrap();

        assert_eq!(
            state.behaviors,
            BTreeMap::from([
                ("playful".to_string(), 15.0),
                ("affectionate".to_string(), 14.0),
                ("teasing".to_string(), 8.0),
                ("sarcastic".to_string(), 6.0),
            ])
        );
    }
}
