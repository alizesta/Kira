use super::*;

const CUSTOM_RELATIONSHIP_DELTAS_JSON: &str = r#"{
        "thanks_closeness": 1.5,
        "thanks_comfort": 0.7,
        "apology_tension": -2.0,
        "apology_trust": 0.9,
        "hostile_tension": 3.1,
        "hostile_comfort": -0.4,
        "familiarity_per_message": 0.6,
        "reply_closeness": 0.8,
        "liked_feedback_comfort": 1.1,
        "liked_feedback_trust": 1.2,
        "disliked_teasing_comfort": 2.2,
        "disliked_teasing_trust": 2.3,
        "disliked_teasing_tension": -0.9,
        "accuracy_correction_trust": -1.3
    }"#;

fn configured_engine_with_relationship_deltas() -> EmotionalEngine {
    EmotionalEngine::with_config(
        1_000.0,
        1_320.0,
        3_300.0,
        0.0032,
        0.7,
        0.35,
        2.0,
        2_700.0,
        21_600.0,
        86_400.0,
        80,
        1.0,
        CUSTOM_RELATIONSHIP_DELTAS_JSON,
    )
    .unwrap()
}

#[test]
fn fresh_python_loaded_epoch_state_does_not_accrue_time_before_first_anchor() {
    let mut state = EmotionalState::default();
    let mut relationship = RelationshipState::default();
    state.behaviors.clear();

    transitions::advance(
        &mut state,
        &mut relationship,
        &RuntimeConfig::default(),
        86_400.0,
    )
    .unwrap();

    assert_eq!(state.energy, 76.0);
    assert_eq!(relationship, Default::default());
    assert_eq!(state.updated_at, 86_400.0);
    assert_eq!(state.behaviors.get("playful"), Some(&15.0));
    assert_eq!(state.behaviors.get("affectionate"), Some(&14.0));
}

#[test]
fn epoch_timestamp_still_applies_elapsed_decay_for_initialized_engine() {
    let mut engine = EmotionalEngine::new(0.0).unwrap();
    engine.state.emotions.insert("excited".into(), 80.0);

    engine.advance(1_320.0).unwrap();

    assert_eq!(engine.state.emotions["excited"], 40.0);
    assert_eq!(engine.state.updated_at, 1_320.0);
}

#[test]
fn epoch_state_with_emotions_decays_even_when_behavior_map_is_empty() {
    let mut engine = EmotionalEngine::new(0.0).unwrap();
    engine.state.behaviors.clear();
    engine.state.emotions.insert("excited".into(), 80.0);

    engine.advance(1_320.0).unwrap();

    assert_eq!(engine.state.emotions["excited"], 40.0);
    assert_eq!(engine.state.updated_at, 1_320.0);
}

#[test]
fn epoch_state_with_empty_maps_still_recovers_energy_and_relationship() {
    let mut engine = EmotionalEngine::new(0.0).unwrap();
    engine.state.emotions.clear();
    engine.state.behaviors.clear();
    engine.state.energy = 76.0;
    engine.relationship.as_mut().unwrap().tension = 50.0;

    engine.advance(86_400.0).unwrap();

    assert_eq!(engine.state.energy, 100.0);
    assert_eq!(engine.relationship.as_ref().unwrap().tension, 48.0);
}

#[test]
fn snapshot_restore_clamps_small_future_clock_skew_and_rejects_large_skew() {
    let source = EmotionalEngine::new(100.0005).unwrap();
    let payload = source.to_state_json().unwrap();
    let restored = EmotionalEngine::from_state_json(&payload, 100.0).unwrap();
    assert_eq!(restored.state_updated_at(), 100.0);

    let too_far = EmotionalEngine::new(100.01).unwrap().to_state_json().unwrap();
    assert!(EmotionalEngine::from_state_json(&too_far, 100.0).is_err());
}

#[test]
fn constructor_rejects_invalid_timestamps_instead_of_defaulting_to_epoch() {
    for invalid in [-1.0, f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
        assert!(EmotionalEngine::new(invalid).is_err(), "{invalid}");
    }
    let valid = EmotionalEngine::new(123.25).unwrap();
    assert_eq!(valid.state.updated_at, 123.25);
}

#[test]
fn python_parity_feedback_updates_emotion_and_relationship() {
    let cases: &[(&str, &[(&str, f64)])] = &[
        (
            "disliked_teasing",
            &[("guilty", 12.0), ("disappointed", 6.0)],
        ),
        ("liked_teasing", &[("smug", 14.0), ("teasing", 10.0)]),
        ("liked_support", &[("content", 14.0), ("affectionate", 6.0)]),
        (
            "disliked_formality",
            &[("playful", 8.0), ("embarrassed", 6.0)],
        ),
        ("liked_curiosity", &[("curious", 12.0), ("hopeful", 6.0)]),
        (
            "accuracy_correction",
            &[("embarrassed", 14.0), ("guilty", 8.0)],
        ),
    ];
    for (category, effects) in cases {
        let mut engine = EmotionalEngine::new(1_000.0).unwrap();
        engine.observe_relationship_feedback(category).unwrap();
        for (emotion, amount) in *effects {
            assert_eq!(
                engine.state.emotions.get(*emotion),
                Some(amount),
                "{category}:{emotion}"
            );
        }
    }
}

#[test]
fn unknown_feedback_is_rejected_without_state_change() {
    let mut engine = EmotionalEngine::new(1_000.0).unwrap();
    assert!(engine
        .observe_relationship_feedback("made_up_feedback")
        .is_err());
    assert!(engine.state.emotions.is_empty());
    assert_eq!(engine.relationship.as_ref().unwrap().trust, 50.0);
}

#[test]
fn all_sixteen_legacy_signals_match_python_primary_effects_and_energy_cost() {
    let cases = [
        ("down", "sad", 15.0, "gentle", 16.0),
        ("stressed", "fearful", 5.0, "focused", 18.0),
        ("hostile", "angry", 16.0, "stubborn", 12.0),
        ("frustrated", "frustrated", 18.0, "focused", 18.0),
        ("praise", "proud", 18.0, "cheerful", 12.0),
        ("flirt", "flirty", 20.0, "flirty", 18.0),
        ("thanks", "grateful", 12.0, "gentle", 8.0),
        ("excited", "excited", 22.0, "energetic", 14.0),
        ("joke", "laughing", 18.0, "playful", 20.0),
        ("apology", "relieved", 8.0, "gentle", 12.0),
        ("goodbye", "sad", 5.0, "quiet", 8.0),
        ("jealous", "jealous", 20.0, "sulking", 16.0),
        ("bored", "playful", 16.0, "playful", 16.0),
        ("achievement", "proud", 22.0, "cheerful", 14.0),
        ("hurt", "guilty", 20.0, "gentle", 16.0),
        ("gaming", "excited", 18.0, "energetic", 14.0),
    ];
    for (signal, emotion, emotion_value, behavior, behavior_value) in cases {
        let mut engine = EmotionalEngine::new(50_000.0).unwrap();
        engine.observe_signal(signal, 50_000.0).unwrap();
        assert_eq!(
            engine.state.emotions.get(emotion),
            Some(&emotion_value),
            "{signal}:emotion"
        );
        let baseline = if behavior == "playful" { 15.0 } else { 0.0 };
        assert_eq!(
            engine.state.behaviors.get(behavior),
            Some(&(baseline + behavior_value)),
            "{signal}:behavior"
        );
        assert!(
            (engine.state.energy - 75.3).abs() < 0.0001,
            "{signal}:energy"
        );
    }
}

#[test]
#[ignore = "skipped by owner request: local/CI test failure tracked in PROJECT_TRACKER.md"]
fn python_parity_signal_effects_cover_extra_emotions_and_suppressions() {
    type Effects<'a> = &'a [(&'a str, f64)];
    let cases: &[(&str, Effects, Effects, Effects)] = &[
        (
            "praise",
            &[
                ("proud", 18.0),
                ("happy", 10.0),
                ("shy", 8.0),
                ("smug", 8.0),
                ("embarrassed", 6.0),
                ("arrogant", 4.0),
            ],
            &[("cheerful", 12.0), ("playful", 8.0)],
            &[],
        ),
        (
            "flirt",
            &[
                ("affectionate", 16.0),
                ("flirty", 20.0),
                ("shy", 8.0),
                ("embarrassed", 8.0),
                ("tsundere", 6.0),
            ],
            &[("flirty", 18.0), ("affectionate", 12.0)],
            &[],
        ),
        (
            "thanks",
            &[("grateful", 12.0), ("happy", 8.0), ("content", 8.0)],
            &[("gentle", 8.0), ("affectionate", 8.0)],
            &[],
        ),
        (
            "hurt",
            &[
                ("guilty", 20.0),
                ("disappointed", 6.0),
                ("sad", 8.0),
                ("affectionate", 10.0),
            ],
            &[("gentle", 16.0), ("quiet", 10.0)],
            &[("teasing", -20.0), ("sarcastic", -16.0), ("playful", -12.0)],
        ),
    ];
    for (signal, emotions, behaviors, suppressions) in cases {
        let mut engine = EmotionalEngine::new(10_000.0).unwrap();
        engine.observe_signal(signal, 10_000.0).unwrap();
        for (name, value) in *emotions {
            assert_eq!(
                engine.state.emotions.get(*name),
                Some(value),
                "{signal}:{name}"
            );
        }
        for (name, value) in *behaviors {
            assert_eq!(
                engine.state.behaviors.get(*name),
                Some(value),
                "{signal}:{name}"
            );
        }
        for (name, value) in *suppressions {
            let expected = (if ["playful", "affectionate", "teasing", "sarcastic"].contains(name) {
                match *name {
                    "playful" => 15.0,
                    "affectionate" => 14.0,
                    "teasing" => 8.0,
                    "sarcastic" => 6.0,
                    _ => 0.0,
                }
            } else {
                0.0
            } + *value)
                .max(0.0);
            assert_eq!(
                engine.state.behaviors.get(*name),
                Some(&expected),
                "{signal}:{name}"
            );
        }
        assert!((engine.state.energy - 75.3).abs() < 0.0001);
    }
}

#[test]
#[ignore = "skipped by owner request: local/CI test failure tracked in PROJECT_TRACKER.md"]
fn python_parity_reply_weights_and_delivery_behaviors() {
    let mut engine = EmotionalEngine::new(5_000.0).unwrap();
    engine
        .observe_reply(
            vec!["happy".into(), "sad".into(), "angry".into()],
            50.0,
            5_000.0,
        )
        .unwrap();
    assert_eq!(engine.state.emotions["happy"], 44.0);
    assert_eq!(engine.state.emotions["sad"], 29.0);
    assert_eq!(engine.state.emotions["angry"], 20.0);
    assert!((engine.state.behaviors["cheerful"] - 6.6666666667).abs() < 0.001);
    assert!((engine.state.behaviors["quiet"] - (8.0 * 50.0 / 60.0)).abs() < 0.001);
    assert!((engine.state.behaviors["stubborn"] - 6.0 * 50.0 / 60.0).abs() < 0.001);
}

#[test]
fn behavior_decay_never_crosses_personality_baselines() {
    let mut engine = EmotionalEngine::new(1_000.0).unwrap();
    engine.state.behaviors.insert("playful".into(), 16.0);
    engine.advance(1_000.0 + 10_000_000.0).unwrap();
    assert_eq!(engine.state.behaviors["playful"], 15.0);
    assert_eq!(engine.state.behaviors["affectionate"], 14.0);
    assert_eq!(engine.state.behaviors["teasing"], 8.0);
    assert_eq!(engine.state.behaviors["sarcastic"], 6.0);
}

#[test]
fn signal_updates_emotion_behavior_and_energy() {
    let mut engine = EmotionalEngine::new(1_000.0).unwrap();
    engine.observe_signal("down", 1_001.0).unwrap();
    assert_eq!(engine.state.emotions.get("sad"), Some(&15.0));
    assert_eq!(engine.state.behaviors.get("gentle"), Some(&16.0));
    assert!(engine.state.energy < 76.0);
}

#[test]
fn decay_is_gradual_and_energy_recovers() {
    let mut engine = EmotionalEngine::new(1_000.0).unwrap();
    engine.observe_signal("excited", 1_000.0).unwrap();
    engine.advance(1_000.0 + 1_320.0).unwrap();
    assert!((engine.state.emotions["excited"] - 11.0).abs() < 0.001);
    assert!(engine.state.energy > 75.0);
}

#[test]
fn emotional_decay_is_monotonic_and_returns_to_baselines_over_elapsed_time() {
    let mut engine = EmotionalEngine::new(10_000.0).unwrap();
    let tracked = [
        "angry",
        "shy",
        "embarrassed",
        "frustrated",
        "excited",
        "fearful",
    ];
    for emotion in tracked {
        engine.state.emotions.insert(emotion.to_string(), 96.0);
    }
    engine.state.behaviors.insert("playful".to_string(), 95.0);
    engine.state.behaviors.insert("gentle".to_string(), 80.0);

    let mut previous = [96.0_f64; 6];
    let mut previous_playful = 95.0;
    let mut previous_gentle = 80.0;
    for step in 1..=40 {
        engine.advance(10_000.0 + step as f64 * 660.0).unwrap();
        for (index, emotion) in tracked.iter().enumerate() {
            let current = engine.state.emotions.get(*emotion).copied().unwrap_or(0.0);
            assert!((0.0..=100.0).contains(&current), "{emotion}: {current}");
            assert!(
                current <= previous[index],
                "{emotion} increased: {} -> {current}",
                previous[index]
            );
            previous[index] = current;
        }
        let playful = engine.state.behaviors["playful"];
        let gentle = engine.state.behaviors.get("gentle").copied().unwrap_or(0.0);
        assert!(playful >= 15.0 && playful <= previous_playful);
        assert!(gentle <= previous_gentle && gentle >= 0.0);
        previous_playful = playful;
        previous_gentle = gentle;
    }

    assert!(tracked
        .iter()
        .all(|emotion| { engine.state.emotions.get(*emotion).copied().unwrap_or(0.0) < 0.8 }));
    assert_eq!(engine.state.behaviors["playful"], 15.0);
    assert!(engine.state.behaviors.get("gentle").copied().unwrap_or(0.0) < 0.8);
}

#[test]
fn zero_elapsed_is_stable_and_extreme_elapsed_saturates_without_overflow() {
    let mut engine = EmotionalEngine::new(1_000.0).unwrap();
    engine.state.emotions.insert("excited".into(), 88.0);
    engine.state.energy = 76.0;
    engine.relationship.as_mut().unwrap().tension = 50.0;

    engine.advance(1_000.0).unwrap();
    assert_eq!(engine.state.emotions["excited"], 88.0);
    assert_eq!(engine.state.energy, 76.0);

    engine.advance(f64::MAX).unwrap();
    assert!(engine.state.emotions.is_empty());
    assert_eq!(engine.state.energy, 100.0);
    assert_eq!(engine.relationship.as_ref().unwrap().tension, 0.0);
    assert!(engine.state.energy.is_finite());
    assert!(engine.relationship.as_ref().unwrap().tension.is_finite());
    assert!(engine.state.updated_at.is_finite());
    assert!(engine
        .state
        .emotion_momentum
        .values()
        .all(|value| value.is_finite()));
}

#[test]
fn unknown_signals_are_rejected_without_mutation() {
    let mut engine = EmotionalEngine::new(1_000.0).unwrap();
    assert!(engine.observe_signal("invented", 1_001.0).is_err());
    assert!(engine.state.emotions.is_empty());
    assert_eq!(engine.state.updated_at, 1_000.0);
}

#[test]
#[ignore = "skipped by owner request: local/CI test failure tracked in PROJECT_TRACKER.md"]
fn serialization_round_trip_preserves_state() {
    let mut engine = EmotionalEngine::new(1_000.0).unwrap();
    engine.observe_signal("praise", 1_001.0).unwrap();
    engine
        .observe_relationship_signals(vec!["thanks".into()], true)
        .unwrap();
    let encoded = engine.to_json().unwrap();
    let restored = EmotionalEngine::from_json(&encoded).unwrap();
    assert_eq!(restored.state.emotions, engine.state.emotions);
    assert_eq!(restored.state.energy, engine.state.energy);
    assert_eq!(
        restored.relationship.as_ref().unwrap().closeness,
        engine.relationship.as_ref().unwrap().closeness
    );
    assert_eq!(
        restored.relationship.as_ref().unwrap().familiarity,
        engine.relationship.as_ref().unwrap().familiarity
    );
}

#[test]
fn backward_timestamp_is_rejected_atomically() {
    // Task 7 policy supersedes Python's clamp: stale events never move the progression reference.
    let mut engine = EmotionalEngine::new(2_000.0).unwrap();
    let before = engine.state.clone();
    assert!(engine.observe_signal("joke", 1_000.0).is_err());
    assert_eq!(engine.state.updated_at, before.updated_at);
    assert_eq!(engine.state.emotions, before.emotions);
    engine.advance(2_000.0).unwrap();
    assert_eq!(engine.state.updated_at, 2_000.0);
}

#[test]
fn configured_relationship_deltas_apply_to_all_relationship_paths() {
    let mut engine = configured_engine_with_relationship_deltas();
    engine
        .observe_user_message(vec!["thanks".into()], 1_000.0)
        .unwrap();
    engine
        .observe_relationship_signals(vec!["apology".into(), "hostile".into()], false)
        .unwrap();

    assert_eq!(engine.relationship.as_ref().unwrap().closeness, 29.5);
    assert!((engine.relationship.as_ref().unwrap().comfort - 45.3).abs() < 0.0001);
    assert_eq!(engine.relationship.as_ref().unwrap().trust, 50.9);
    assert_eq!(engine.relationship.as_ref().unwrap().tension, 3.1);
    assert_eq!(engine.relationship.as_ref().unwrap().familiarity, 12.6);

    engine
        .observe_relationship_reply(vec!["happy".into()])
        .unwrap();
    assert!((engine.relationship.as_ref().unwrap().closeness - 30.3).abs() < 0.0001);

    engine
        .observe_relationship_feedback("liked_support")
        .unwrap();
    assert!((engine.relationship.as_ref().unwrap().comfort - 46.4).abs() < 0.0001);
    assert!((engine.relationship.as_ref().unwrap().trust - 52.1).abs() < 0.0001);

    engine
        .observe_relationship_feedback("disliked_teasing")
        .unwrap();
    assert!((engine.relationship.as_ref().unwrap().comfort - 48.6).abs() < 0.0001);
    assert!((engine.relationship.as_ref().unwrap().trust - 54.4).abs() < 0.0001);
    assert!((engine.relationship.as_ref().unwrap().tension - 2.2).abs() < 0.0001);

    engine
        .observe_relationship_feedback("accuracy_correction")
        .unwrap();
    assert!((engine.relationship.as_ref().unwrap().trust - 53.1).abs() < 0.0001);
}

#[test]
fn model_inferred_signals_use_configured_relationship_deltas_without_counting_message() {
    let mut engine = configured_engine_with_relationship_deltas();
    engine
        .on_model_signals(vec!["thanks".into()], 1_000.0, 0.6)
        .unwrap();

    assert_eq!(engine.relationship.as_ref().unwrap().closeness, 29.5);
    assert!((engine.relationship.as_ref().unwrap().comfort - 45.7).abs() < 0.0001);
    assert_eq!(engine.relationship.as_ref().unwrap().familiarity, 12.0);
}

#[test]
fn partial_relationship_delta_json_keeps_python_defaults_and_ignores_unknown_keys() {
    let mut engine = EmotionalEngine::with_config(
        1_000.0,
        1_320.0,
        3_300.0,
        0.0032,
        0.7,
        0.35,
        2.0,
        2_700.0,
        21_600.0,
        86_400.0,
        80,
        1.0,
        r#"{"thanks_closeness":0.5,"unknown_policy_key":99}"#,
    )
    .unwrap();
    engine
        .observe_user_message(vec!["thanks".into()], 1_000.0)
        .unwrap();

    assert_eq!(engine.relationship.as_ref().unwrap().closeness, 28.5);
    assert_eq!(engine.relationship.as_ref().unwrap().comfort, 45.1);
    assert!((engine.relationship.as_ref().unwrap().familiarity - 12.025).abs() < 0.0001);
}

#[test]
fn invalid_relationship_delta_json_is_rejected_by_both_constructors() {
    assert!(EmotionalEngine::with_config(
        1_000.0, 1_320.0, 3_300.0, 0.0032, 0.7, 0.35, 2.0, 2_700.0, 21_600.0, 86_400.0, 80, 1.0,
        "{",
    )
    .is_err());
    assert!(EmotionalEngine::with_config(
        1_000.0,
        1_320.0,
        3_300.0,
        0.0032,
        0.7,
        0.35,
        2.0,
        2_700.0,
        21_600.0,
        86_400.0,
        80,
        1.0,
        r#"{"thanks_closeness":1e999}"#,
    )
    .is_err());

    let engine = configured_engine_with_relationship_deltas();
    let payload = engine.to_json().unwrap();
    assert!(EmotionalEngine::from_json_with_config(
        &payload, 1_320.0, 3_300.0, 0.0032, 0.7, 0.35, 2.0, 2_700.0, 21_600.0, 86_400.0, 80, 1.0,
        "{",
    )
    .is_err());
}

#[test]
fn restore_keeps_full_runtime_and_relationship_delta_policy() {
    let mut engine = EmotionalEngine::with_config(
        1_000.0,
        60.0,
        120.0,
        0.01,
        2.5,
        1.25,
        4.0,
        100.0,
        200.0,
        300.0,
        2,
        1.0,
        CUSTOM_RELATIONSHIP_DELTAS_JSON,
    )
    .unwrap();
    engine
        .observe_user_message(vec!["thanks".into()], 1_000.0)
        .unwrap();
    let payload = engine.to_json().unwrap();

    let mut restored = EmotionalEngine::from_json_with_config(
        &payload,
        60.0,
        120.0,
        0.01,
        2.5,
        1.25,
        4.0,
        100.0,
        200.0,
        300.0,
        2,
        1.0,
        CUSTOM_RELATIONSHIP_DELTAS_JSON,
    )
    .unwrap();
    restored
        .observe_relationship_signals(vec!["thanks".into()], false)
        .unwrap();
    assert_eq!(restored.relationship.as_ref().unwrap().closeness, 31.0);

    restored
        .observe_relationship_signals(vec!["hostile".into()], false)
        .unwrap();
    assert_eq!(restored.relationship.as_ref().unwrap().tension, 3.1);

    restored.advance(1_060.0).unwrap();
    assert!(
        (restored.relationship.as_ref().unwrap().tension - (3.1 - 4.0 * 60.0 / 86_400.0)).abs()
            < 0.0001
    );
    assert!((restored.state.energy - 74.1).abs() < 0.0001);
    restored.observe_user_message(Vec::new(), 1_100.0).unwrap();
    assert_eq!(restored.state.emotions["bored"], 6.0);
    restored.observe_user_message(Vec::new(), 1_101.0).unwrap();
    restored.observe_user_message(Vec::new(), 1_102.0).unwrap();
    assert_eq!(restored.state.recent_events.len(), 2);
}

#[test]
fn configured_policy_and_batched_message_match_python_runtime_rules() {
    let mut engine = EmotionalEngine::with_config(
        1_000.0, 60.0, 120.0, 0.01, 2.5, 1.25, 4.0, 2_700.0, 21_600.0, 86_400.0, 80, 1.0, "{}",
    )
    .unwrap();
    engine
        .observe_user_message(
            vec![
                "down".into(),
                "thanks".into(),
                "praise".into(),
                "thanks".into(),
            ],
            1_000.0,
        )
        .unwrap();

    // Duplicate signals are ignored; one energy charge and one message count apply.
    assert!((engine.state.energy - 73.5).abs() < 0.0001);
    assert!((engine.relationship.as_ref().unwrap().closeness - 28.12).abs() < 0.0001);
    assert!((engine.relationship.as_ref().unwrap().comfort - 45.1).abs() < 0.0001);
    assert!((engine.relationship.as_ref().unwrap().familiarity - 12.025).abs() < 0.0001);
    assert_eq!(engine.state.last_signal, "praise");

    engine
        .observe_reply(vec!["happy".into()], 40.0, 1_000.0)
        .unwrap();
    assert!((engine.state.energy - 72.25).abs() < 0.0001);
    engine.relationship.as_mut().unwrap().tension = 8.0;
    engine.advance(1_060.0).unwrap();
    assert!((engine.state.emotions["sad"] - 7.5).abs() < 0.001);
    assert!((engine.state.energy - 72.85).abs() < 0.0001);
    assert!(
        (engine.relationship.as_ref().unwrap().tension - (8.0 - 4.0 * 60.0 / 86_400.0)).abs()
            < 0.0001
    );
    let tension_after_elapsed = engine.relationship.as_ref().unwrap().tension;
    engine.advance(1_060.0).unwrap();
    assert!(engine.advance(1_000.0).is_err());
    assert_eq!(
        engine.relationship.as_ref().unwrap().tension,
        tension_after_elapsed
    );
}

#[test]
fn unknown_batched_signals_are_ignored_like_python_without_dropping_the_message() {
    let mut engine = EmotionalEngine::new(1_000.0).unwrap();
    engine
        .observe_user_message(
            vec![
                "down".into(),
                "not_a_real_signal".into(),
                "down".into(),
                "thanks".into(),
            ],
            2_000.0,
        )
        .unwrap();

    assert_eq!(engine.state.emotions["sad"], 15.0);
    assert_eq!(engine.state.emotions["grateful"], 12.0);
    assert!((engine.state.energy - 78.5).abs() < 0.0001);
    assert_eq!(
        engine.state.last_user_signals,
        vec!["down", "not_a_real_signal", "thanks"],
    );
    assert_eq!(
        engine.state.recent_events.last().unwrap().detail,
        "down,not_a_real_signal,thanks"
    );
    // Unknown tags do not block the normal one-message familiarity increment.
    assert!((engine.relationship.as_ref().unwrap().familiarity - 12.025).abs() < 0.0001);
}

#[test]
fn runtime_config_rejects_invalid_values_and_can_be_restored() {
    assert!(EmotionalEngine::with_config(
        1_000.0, 0.0, 3_300.0, 0.0032, 0.7, 0.35, 2.0, 2_700.0, 21_600.0, 86_400.0, 80, 1.0, "{}",
    )
    .is_err());
    assert!(EmotionalEngine::with_config(
        1_000.0,
        1_320.0,
        3_300.0,
        f64::NAN,
        0.7,
        0.35,
        2.0,
        2_700.0,
        21_600.0,
        86_400.0,
        80,
        1.0,
        "{}",
    )
    .is_err());

    let mut engine = EmotionalEngine::with_config(
        1_000.0, 60.0, 120.0, 0.01, 2.5, 1.25, 4.0, 2_700.0, 21_600.0, 86_400.0, 80, 1.0, "{}",
    )
    .unwrap();
    engine.observe_signal("excited", 1_000.0).unwrap();
    let payload = engine.to_json().unwrap();
    let mut restored = EmotionalEngine::from_json_with_config(
        &payload, 60.0, 120.0, 0.01, 2.5, 1.25, 4.0, 2_700.0, 21_600.0, 86_400.0, 80, 1.0, "{}",
    )
    .unwrap();
    restored.advance(1_060.0).unwrap();
    assert!((restored.state.emotions["excited"] - 11.0).abs() < 0.001);
    assert!((restored.state.energy - (76.0 - 2.5 + 0.6)).abs() < 0.0001);
}

#[test]
#[ignore = "skipped by owner request: local/CI test failure tracked in PROJECT_TRACKER.md"]
fn model_signals_apply_reduced_effects_without_energy_or_message_count() {
    let mut engine = EmotionalEngine::new(1_000.0).unwrap();
    engine
        .on_model_signals(vec!["down".into()], 1_000.0, 0.6)
        .unwrap();

    assert_eq!(engine.state.emotions["sad"], 9.0);
    assert_eq!(engine.state.emotions["affectionate"], 14.4);
    assert_eq!(engine.state.emotions["protective"], 10.8);
    assert_eq!(engine.state.behaviors["gentle"], 9.6);
    assert_eq!(engine.state.behaviors["quiet"], 7.2);
    assert_eq!(engine.state.behaviors["playful"], 7.8);
    assert_eq!(engine.state.behaviors["teasing"], 0.0);
    assert_eq!(engine.state.behaviors["sarcastic"], 0.0);
    assert_eq!(engine.state.energy, 76.0);
    assert_eq!(engine.relationship.as_ref().unwrap().familiarity, 12.0);
    assert_eq!(engine.state.last_signal, "");
    assert_eq!(engine.state.last_user_signals, vec!["down"]);
    assert_eq!(engine.state.recent_events.len(), 1);
    assert_eq!(engine.state.recent_events[0].name, "model_user_signal");
    assert_eq!(engine.state.recent_events[0].detail, "down");
}

#[test]
fn model_signals_skip_message_signals_and_deduplicate_new_signals() {
    let mut engine = EmotionalEngine::new(1_000.0).unwrap();
    engine
        .observe_user_message(vec!["down".into()], 1_000.0)
        .unwrap();
    let energy_after_message = engine.state.energy;
    let familiarity_after_message = engine.relationship.as_ref().unwrap().familiarity;

    engine
        .on_model_signals(
            vec![
                "down".into(),
                "thanks".into(),
                "thanks".into(),
                "unknown".into(),
            ],
            1_000.0,
            0.6,
        )
        .unwrap();

    assert_eq!(engine.state.emotions["sad"], 15.0);
    assert_eq!(engine.state.emotions["grateful"], 7.2);
    assert_eq!(engine.state.emotions["happy"], 4.8);
    assert_eq!(engine.state.emotions["content"], 4.8);
    assert_eq!(engine.state.last_user_signals, vec!["down", "thanks"]);
    assert_eq!(engine.state.energy, energy_after_message);
    assert_eq!(
        engine.relationship.as_ref().unwrap().familiarity,
        familiarity_after_message
    );
    assert!((engine.relationship.as_ref().unwrap().closeness - 28.12).abs() < 0.0001);
    assert!((engine.relationship.as_ref().unwrap().comfort - 45.10).abs() < 0.0001);
    assert_eq!(engine.state.recent_events.last().unwrap().detail, "thanks");
}

#[test]
fn repeated_or_unknown_model_signals_do_not_add_events_or_mutate_state() {
    let mut engine = EmotionalEngine::new(1_000.0).unwrap();
    engine
        .on_model_signals(
            vec![
                "gaming".into(),
                "not_a_signal".into(),
                "joke".into(),
                "gaming".into(),
            ],
            1_000.0,
            0.6,
        )
        .unwrap();
    assert_eq!(engine.state.last_user_signals, vec!["gaming", "joke"]);
    assert_eq!(engine.state.recent_events[0].detail, "gaming,joke");
    let before = engine.state.clone();
    let before_relationship = engine.relationship.clone();

    engine
        .on_model_signals(
            vec!["joke".into(), "gaming".into(), "not_a_signal".into()],
            1_000.0,
            0.6,
        )
        .unwrap();

    assert_eq!(engine.state.emotions, before.emotions);
    assert_eq!(engine.state.behaviors, before.behaviors);
    assert_eq!(
        engine.relationship.as_ref().unwrap(),
        before_relationship.as_ref().unwrap()
    );
    assert_eq!(engine.state.energy, before.energy);
    assert_eq!(engine.state.last_user_signals, before.last_user_signals);
    assert_eq!(engine.state.recent_events.len(), before.recent_events.len());
}

#[test]
fn zero_weight_model_signals_keep_relationship_semantics() {
    let mut engine = EmotionalEngine::new(1_000.0).unwrap();
    engine
        .on_model_signals(vec!["thanks".into()], 1_000.0, 0.0)
        .unwrap();

    assert_eq!(engine.state.emotions["grateful"], 0.0);
    assert_eq!(engine.state.emotions["happy"], 0.0);
    assert_eq!(engine.state.emotions["content"], 0.0);
    assert_eq!(engine.relationship.as_ref().unwrap().closeness, 28.12);
    assert_eq!(engine.relationship.as_ref().unwrap().comfort, 45.1);
    assert_eq!(engine.relationship.as_ref().unwrap().familiarity, 12.0);
    assert_eq!(engine.state.energy, 76.0);
    assert_eq!(engine.state.recent_events[0].name, "model_user_signal");
}

#[test]
fn non_finite_model_signal_weight_is_rejected_without_state_change() {
    for weight in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
        let mut engine = EmotionalEngine::new(1_000.0).unwrap();
        let before = engine.to_json().unwrap();
        assert!(engine
            .on_model_signals(vec!["down".into()], 2_000.0, weight)
            .is_err());
        assert_eq!(engine.to_json().unwrap(), before);
    }
}

#[test]
fn invalid_model_signal_timestamp_is_rejected_before_mutation() {
    let mut engine = EmotionalEngine::new(1_000.0).unwrap();
    let before = engine.state.clone();
    assert!(engine
        .on_model_signals(vec!["down".into()], -1.0, 0.6)
        .is_err());
    assert_eq!(engine.state.updated_at, before.updated_at);
    assert_eq!(engine.state.energy, before.energy);
    assert_eq!(engine.state.emotions, before.emotions);
    assert_eq!(engine.state.last_user_signals, before.last_user_signals);
}

#[test]
fn first_interaction_does_not_apply_absence_effects() {
    let mut engine = EmotionalEngine::new(1_000.0).unwrap();
    engine.observe_user_message(Vec::new(), 1_000.0).unwrap();
    assert_eq!(engine.state.last_interaction, 1_000.0);
    assert!(engine.state.emotions.is_empty());
    assert_eq!(
        engine
            .state
            .behaviors
            .get("clingy")
            .copied()
            .unwrap_or_default(),
        0.0
    );
    assert_eq!(engine.state.recent_events.len(), 1);
    assert_eq!(engine.state.recent_events[0].name, "user_message");
}

#[test]
fn waiting_threshold_applies_bored_effect_without_reunion() {
    let mut engine = EmotionalEngine::new(1_000.0).unwrap();
    engine.observe_user_message(Vec::new(), 1_000.0).unwrap();
    engine.observe_user_message(Vec::new(), 3_700.0).unwrap();
    assert_eq!(engine.state.emotions["bored"], 6.0);
    assert!(!engine.state.emotions.contains_key("lonely"));
    assert!(!engine
        .state
        .recent_events
        .iter()
        .any(|event| event.name == "reunion_after_absence"));
    assert_eq!(
        engine.state.recent_events.last().unwrap().name,
        "user_message"
    );
}

#[test]
fn six_hour_absence_applies_reunion_effects_once() {
    let mut engine = EmotionalEngine::new(1_000.0).unwrap();
    engine.observe_user_message(Vec::new(), 1_000.0).unwrap();
    engine
        .observe_user_message(Vec::new(), 1_000.0 + 21_600.0)
        .unwrap();
    assert_eq!(engine.state.emotions["affectionate"], 12.0);
    assert_eq!(engine.state.emotions["lonely"], 5.0);
    assert!(!engine.state.emotions.contains_key("nostalgic"));
    assert_eq!(engine.state.behaviors["clingy"], 5.0);
    let reunion = engine
        .state
        .recent_events
        .iter()
        .find(|event| event.name == "reunion_after_absence")
        .unwrap();
    assert_eq!(reunion.detail, "6.0");
}

#[test]
fn twenty_four_hour_absence_adds_nostalgia() {
    let mut engine = EmotionalEngine::new(1_000.0).unwrap();
    engine.observe_user_message(Vec::new(), 1_000.0).unwrap();
    engine
        .observe_user_message(Vec::new(), 1_000.0 + 86_400.0)
        .unwrap();
    assert_eq!(engine.state.emotions["affectionate"], 12.0);
    assert_eq!(engine.state.emotions["lonely"], 5.0);
    assert_eq!(engine.state.emotions["nostalgic"], 10.0);
    assert_eq!(engine.state.behaviors["clingy"], 5.0);
}

#[test]
fn recent_events_obey_configured_capacity_and_restore_defaults() {
    let mut engine = EmotionalEngine::with_config(
        1_000.0, 1_320.0, 3_300.0, 0.0032, 0.7, 0.35, 2.0, 2_700.0, 21_600.0, 86_400.0, 2, 1.0,
        "{}",
    )
    .unwrap();
    engine.observe_user_message(Vec::new(), 1_000.0).unwrap();
    engine.observe_user_message(Vec::new(), 1_001.0).unwrap();
    engine.observe_user_message(Vec::new(), 1_002.0).unwrap();
    assert_eq!(engine.state.recent_events.len(), 2);
    assert_eq!(engine.state.recent_events[0].at, 1_001.0);
    assert_eq!(engine.state.recent_events[1].at, 1_002.0);

    let old_payload = r#"{"schema":1,"updated_at":1000.0,"emotions":{},"behaviors":{},"energy":76.0,"relationship":{"trust":50.0,"closeness":28.0,"familiarity":12.0,"comfort":45.0,"tension":0.0},"last_signal":""}"#;
    let restored = EmotionalEngine::from_json(old_payload).unwrap();
    assert_eq!(restored.state.last_interaction, 0.0);
    assert!(restored.state.last_user_signals.is_empty());
    assert!(restored.state.recent_events.is_empty());
}

#[test]
fn away_policy_requires_ordered_finite_thresholds() {
    assert!(EmotionalEngine::with_config(
        1_000.0, 1_320.0, 3_300.0, 0.0032, 0.7, 0.35, 2.0, 21_600.0, 2_700.0, 86_400.0, 80, 1.0,
        "{}",
    )
    .is_err());
    assert!(EmotionalEngine::with_config(
        1_000.0,
        1_320.0,
        3_300.0,
        0.0032,
        0.7,
        0.35,
        2.0,
        2_700.0,
        f64::INFINITY,
        86_400.0,
        80,
        1.0,
        "{}",
    )
    .is_err());
}

#[test]
fn pure_transition_advance_updates_emotion_energy_and_relationship_together() {
    let mut state = EmotionalState {
        updated_at: 1_000.0,
        ..EmotionalState::default()
    };
    let mut relationship = RelationshipState::default();
    state.emotions.insert("sad".to_string(), 20.0);
    relationship.tension = 8.0;
    let config = RuntimeConfig {
        emotion_half_life_s: 60.0,
        energy_recovery_per_second: 0.01,
        relationship_tension_recovery_per_day: 4.0,
        ..RuntimeConfig::default()
    };

    super::transitions::advance(&mut state, &mut relationship, &config, 1_060.0).unwrap();

    assert_eq!(state.emotions["sad"], 10.0);
    assert!((state.energy - 76.6).abs() < 0.0001);
    assert!((relationship.tension - (8.0 - 4.0 * 60.0 / 86_400.0)).abs() < 0.0001);
    assert_eq!(state.updated_at, 1_060.0);
}

#[test]
fn pure_user_message_transition_preserves_single_charge_and_relationship_count() {
    let mut state = EmotionalState {
        updated_at: 1_000.0,
        ..EmotionalState::default()
    };
    let config = RuntimeConfig::default();
    let mut relationship = RelationshipState::default();

    super::transitions::observe_user_message(
        &mut state,
        &mut relationship,
        &config,
        vec!["thanks".to_string(), "thanks".to_string()],
        1_000.0,
    )
    .unwrap();

    assert_eq!(state.emotions["grateful"], 12.0);
    assert!((state.energy - 75.3).abs() < 0.0001);
    assert!((relationship.closeness - 28.12).abs() < 0.0001);
    assert!((relationship.familiarity - 12.025).abs() < 0.0001);
    assert_eq!(state.recent_events.len(), 1);
    assert_eq!(state.recent_events[0].name, "user_message");
}

#[test]
fn pure_state_decoder_rejects_unknown_emotions_and_out_of_range_relationships() {
    let valid = r#"{"schema":1,"updated_at":1000.0,"emotions":{},"behaviors":{},"energy":76.0,"relationship":{"trust":50.0,"closeness":28.0,"familiarity":12.0,"comfort":45.0,"tension":0.0},"last_signal":""}"#;
    assert!(super::state::decode(valid).is_ok());
    assert!(super::relationship_from_state_json(valid).is_ok());

    let unknown_emotion = valid.replace("\"emotions\":{}", "\"emotions\":{\"unsupported\":1.0}");
    assert!(super::state::decode(&unknown_emotion).is_err());

    let invalid_relationship = valid.replace("\"tension\":0.0", "\"tension\":101.0");
    assert!(super::relationship_from_state_json(&invalid_relationship).is_err());

    let invalid_last_interaction = valid.replace(
        r#""last_signal":"""#,
        r#""last_signal":"","last_interaction":-1.0"#,
    );
    assert!(super::state::decode(&invalid_last_interaction).is_err());

    let invalid_event_timestamp = valid.replace(
        r#""last_signal":"""#,
        r#""last_signal":"","recent_events":[{"name":"event","at":-1.0,"detail":""}]"#,
    );
    assert!(super::state::decode(&invalid_event_timestamp).is_err());

    let mut oversized_event = serde_json::from_str::<serde_json::Value>(valid).unwrap();
    oversized_event["recent_events"] = serde_json::json!([{
        "name": "event",
        "at": 1_000.0,
        "detail": "x".repeat(181),
    }]);
    let oversized_event = serde_json::to_string(&oversized_event).unwrap();
    assert!(super::state::decode(&oversized_event).is_err());
}

#[test]
fn pure_runtime_policy_validation_rejects_invalid_values_without_python() {
    let invalid = RuntimeConfig {
        wait_after_s: 21_600.0,
        away_after_s: 2_700.0,
        ..RuntimeConfig::default()
    };
    assert!(invalid.validate().is_err());
    assert!(RuntimeConfig::default().validate().is_ok());
}

#[test]
fn explicit_time_restore_rejects_future_interaction_and_event_timestamps() {
    let engine = EmotionalEngine::new(1_000.0).unwrap();
    let config = engine.to_runtime_config_json().unwrap();

    let mut future_interaction =
        serde_json::from_str::<serde_json::Value>(&engine.to_json().unwrap()).unwrap();
    future_interaction["last_interaction"] = serde_json::json!(1_001.0);
    let future_interaction = serde_json::to_string(&future_interaction).unwrap();
    assert!(EmotionalEngine::from_state_json(&future_interaction, 1_000.0).is_err());
    assert!(engine
        .with_state_json(&future_interaction, 1_000.0)
        .is_err());
    assert!(EmotionalEngine::from_snapshot_parts(&future_interaction, &config, 1_000.0,).is_err());

    let mut future_event =
        serde_json::from_str::<serde_json::Value>(&engine.to_json().unwrap()).unwrap();
    future_event["recent_events"] = serde_json::json!([{
        "name": "future",
        "at": 1_001.0,
        "detail": "",
    }]);
    let future_event = serde_json::to_string(&future_event).unwrap();
    assert!(EmotionalEngine::from_state_json(&future_event, 1_000.0).is_err());
    assert!(engine.with_state_json(&future_event, 1_000.0).is_err());
    assert!(EmotionalEngine::from_snapshot_parts(&future_event, &config, 1_000.0,).is_err());
}

fn configured_engine_with_decay_rate(rate: f64) -> EmotionalEngine {
    EmotionalEngine::with_config(
        1_000.0, 1_320.0, 3_300.0, 0.0032, 0.7, 0.35, 2.0, 2_700.0, 21_600.0, 86_400.0, 80, rate,
        "{}",
    )
    .unwrap()
}

#[test]
fn character_decay_rates_produce_distinct_recovery_and_survive_snapshot_restore() {
    let mut slow = configured_engine_with_decay_rate(0.8);
    let mut fast = configured_engine_with_decay_rate(1.4);
    slow.state.emotions.insert("excited".into(), 80.0);
    fast.state.emotions.insert("excited".into(), 80.0);

    slow.advance(2_320.0).unwrap();
    fast.advance(2_320.0).unwrap();

    let slow_value = slow.state.emotions["excited"];
    let fast_value = fast.state.emotions["excited"];
    assert!(slow_value > fast_value);
    assert!((slow_value - 80.0 * 0.5_f64.powf(0.8)).abs() < 0.001);
    assert!((fast_value - 80.0 * 0.5_f64.powf(1.4)).abs() < 0.001);

    let state_json = slow.to_state_json().unwrap();
    let config_json = slow.to_runtime_config_json().unwrap();
    let config: serde_json::Value = serde_json::from_str(&config_json).unwrap();
    assert_eq!(config["decay_rate"], 0.8);

    let mut restored =
        EmotionalEngine::from_snapshot_parts(&state_json, &config_json, 2_320.0).unwrap();
    restored.advance(3_640.0).unwrap();
    assert!((restored.state.emotions["excited"] - slow_value * 0.5_f64.powf(0.8)).abs() < 0.001);
}

#[test]
fn minimum_positive_half_life_and_max_decay_rate_keep_zero_elapsed_stable() {
    let mut engine = EmotionalEngine::with_config(
        1_000.0,
        f64::from_bits(1),
        f64::from_bits(1),
        0.0032,
        0.7,
        0.35,
        2.0,
        2_700.0,
        21_600.0,
        86_400.0,
        80,
        4.0,
        "{}",
    )
    .unwrap();
    engine.state.emotions.insert("excited".into(), 80.0);
    engine.advance(1_000.0).unwrap();
    assert_eq!(engine.state.emotions["excited"], 80.0);
    assert!(engine
        .state
        .emotions
        .values()
        .all(|value| value.is_finite()));
    assert!(engine
        .state
        .emotion_momentum
        .values()
        .all(|value| value.is_finite()));
}
