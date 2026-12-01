//! observations transitions for the emotional runtime.
use super::*;

pub(in crate::emotional_engine) fn observe_user_message(
    state: &mut EmotionalState,
    relationship: &mut RelationshipState,
    config: &RuntimeConfig,
    signals: Vec<String>,
    now: f64,
) -> Result<(), String> {
    observe_user_message_with_confidence(
        state,
        relationship,
        config,
        signals,
        now,
        crate::policy::DEFAULT_CLASSIFIER_CONFIDENCE,
    )
}

pub(in crate::emotional_engine) fn observe_user_message_with_confidence(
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

pub(in crate::emotional_engine) fn on_model_signals(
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

pub(in crate::emotional_engine) fn advance_relationship(
    relationship: &mut RelationshipState,
    config: &RuntimeConfig,
    elapsed_seconds: f64,
) {
    relationship.advance_with_recovery(
        elapsed_seconds,
        config.relationship_tension_recovery_per_day,
    );
}

pub(in crate::emotional_engine) fn observe_relationship_signals(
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

pub(in crate::emotional_engine) fn observe_relationship_reply(
    relationship: &mut RelationshipState,
    config: &RuntimeConfig,
    emotions: Vec<String>,
) {
    relationship.on_reply(&emotions, &config.relationship_deltas);
}

pub(in crate::emotional_engine) fn observe_relationship_feedback(
    state: &mut EmotionalState,
    relationship: &mut RelationshipState,
    config: &RuntimeConfig,
    category: &str,
) -> Result<(), String> {
    observe_relationship_feedback_with_confidence(
        state,
        relationship,
        config,
        category,
        crate::policy::DEFAULT_CLASSIFIER_CONFIDENCE,
    )
}

pub(in crate::emotional_engine) fn observe_relationship_feedback_with_confidence(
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
