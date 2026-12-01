use kira_emotional_engine::{EmotionalEngine, FeedbackCategory, UserSignal};
use serde_json::Value;
use std::collections::BTreeMap;

const PYTHON_FIXTURE: &str = include_str!("fixtures/python_emotion_runtime.json");

fn fixture() -> Value {
    serde_json::from_str(PYTHON_FIXTURE).expect("Python parity fixture must be valid JSON")
}

fn snapshot(engine: &EmotionalEngine) -> Value {
    serde_json::from_str(&engine.to_json().expect("engine state must serialize"))
        .expect("serialized engine state must be valid JSON")
}

fn number_map(value: &Value) -> BTreeMap<String, f64> {
    if value.is_null() {
        return BTreeMap::new();
    }
    value
        .as_object()
        .expect("fixture/state value must be an object")
        .iter()
        .map(|(key, value)| {
            (
                key.clone(),
                value
                    .as_f64()
                    .expect("fixture/state values must be numeric"),
            )
        })
        .collect()
}

fn python_round_three(value: f64) -> f64 {
    format!("{value:.3}")
        .parse::<f64>()
        .expect("formatted numeric value must parse")
}

fn apply_effects(target: &mut BTreeMap<String, f64>, effects: &Value, scale: f64, round: bool) {
    for (name, amount) in number_map(effects) {
        let current = target.entry(name).or_insert(0.0);
        let next = (*current + amount * scale).clamp(0.0, 100.0);
        *current = if round {
            python_round_three(next)
        } else {
            next
        };
    }
}

fn default_behaviors() -> BTreeMap<String, f64> {
    BTreeMap::from([
        ("playful".to_string(), 15.0),
        ("affectionate".to_string(), 14.0),
        ("teasing".to_string(), 8.0),
        ("sarcastic".to_string(), 6.0),
    ])
}

fn assert_close(actual: f64, expected: f64, label: &str) {
    assert!(
        (actual - expected).abs() <= 0.000_001,
        "{label}: expected {expected}, got {actual}"
    );
}

#[test]
fn all_sixteen_python_user_signal_fixtures_match_emotions_behaviors_and_relationship() {
    let fixture = fixture();
    let signals = fixture["signals"].as_array().expect("signal fixtures");
    assert_eq!(signals.len(), 16);

    for case in signals {
        let signal = case["signal"].as_str().expect("signal name");
        let mut engine = EmotionalEngine::new(50_000.0).unwrap();
        engine
            .observe_signal(signal, 50_000.0)
            .expect("supported Python signal must be accepted");
        let state = snapshot(&engine);

        assert_eq!(
            number_map(&state["emotions"]),
            number_map(&case["emotions"]),
            "{signal}: emotion impulses"
        );

        let mut expected_behaviors = default_behaviors();
        apply_effects(&mut expected_behaviors, &case["behaviors"], 1.0, true);
        apply_effects(&mut expected_behaviors, &case["suppressions"], 1.0, false);
        assert_eq!(
            number_map(&state["behaviors"]),
            expected_behaviors,
            "{signal}: behavior impulses/suppressions"
        );
        assert_close(state["energy"].as_f64().unwrap(), 75.3, signal);
        assert_close(
            state["relationship"]["familiarity"].as_f64().unwrap(),
            12.025,
            signal,
        );
        let expected_closeness = if matches!(signal, "thanks" | "praise") {
            28.12
        } else {
            28.0
        };
        let expected_comfort = match signal {
            "thanks" | "praise" => 45.1,
            "hostile" => 44.88,
            _ => 45.0,
        };
        let expected_tension = if signal == "hostile" { 0.5 } else { 0.0 };
        let expected_trust = if signal == "apology" { 50.08 } else { 50.0 };
        assert_close(
            state["relationship"]["closeness"].as_f64().unwrap(),
            expected_closeness,
            signal,
        );
        assert_close(
            state["relationship"]["comfort"].as_f64().unwrap(),
            expected_comfort,
            signal,
        );
        assert_close(
            state["relationship"]["tension"].as_f64().unwrap(),
            expected_tension,
            signal,
        );
        assert_close(
            state["relationship"]["trust"].as_f64().unwrap(),
            expected_trust,
            signal,
        );
        assert_eq!(state["last_signal"].as_str(), Some(signal));
    }
}

#[test]
fn all_sixteen_python_signals_batch_once_and_preserve_order_and_relationship_count() {
    let fixture = fixture();
    let cases = fixture["signals"].as_array().expect("signal fixtures");
    let signals: Vec<String> = cases
        .iter()
        .map(|case| case["signal"].as_str().unwrap().to_string())
        .collect();
    let mut expected_emotions = BTreeMap::new();
    let mut expected_behaviors = default_behaviors();
    for case in cases {
        apply_effects(&mut expected_emotions, &case["emotions"], 1.0, true);
        apply_effects(&mut expected_behaviors, &case["behaviors"], 1.0, true);
        apply_effects(&mut expected_behaviors, &case["suppressions"], 1.0, false);
    }

    let mut engine = EmotionalEngine::new(50_000.0).unwrap();
    engine
        .observe_user_message(signals.clone(), 50_000.0)
        .expect("all supported signals must batch");
    let state = snapshot(&engine);

    assert_eq!(number_map(&state["emotions"]), expected_emotions);
    assert_eq!(number_map(&state["behaviors"]), expected_behaviors);
    assert_close(
        state["energy"].as_f64().unwrap(),
        75.3,
        "single message energy charge",
    );
    let mut actual_signals: Vec<String> =
        serde_json::from_value(state["last_user_signals"].clone()).unwrap();
    let mut expected_signals = signals.clone();
    actual_signals.sort();
    expected_signals.sort();
    assert_eq!(actual_signals, expected_signals);
    assert_eq!(state["last_signal"].as_str(), Some("gaming"));
    assert_eq!(state["recent_events"].as_array().unwrap().len(), 1);
    let expected_detail = signals.join(",");
    assert_eq!(
        state["recent_events"][0]["detail"].as_str(),
        Some(expected_detail.as_str())
    );
    assert_close(
        state["relationship"]["closeness"].as_f64().unwrap(),
        28.12,
        "closeness",
    );
    assert_close(
        state["relationship"]["comfort"].as_f64().unwrap(),
        44.98,
        "comfort",
    );
    assert_close(
        state["relationship"]["tension"].as_f64().unwrap(),
        0.5,
        "tension",
    );
    assert_close(
        state["relationship"]["trust"].as_f64().unwrap(),
        50.08,
        "trust",
    );
    assert_close(
        state["relationship"]["familiarity"].as_f64().unwrap(),
        12.025,
        "familiarity",
    );
}

#[test]
fn all_sixteen_python_model_inferred_signals_use_reduced_effects_without_message_charge() {
    let fixture = fixture();
    let cases = fixture["signals"].as_array().expect("signal fixtures");
    let signals: Vec<String> = cases
        .iter()
        .map(|case| case["signal"].as_str().unwrap().to_string())
        .collect();
    let mut expected_emotions = BTreeMap::new();
    let mut expected_behaviors = default_behaviors();
    for case in cases {
        apply_effects(&mut expected_emotions, &case["emotions"], 0.6, true);
        apply_effects(&mut expected_behaviors, &case["behaviors"], 0.6, true);
        apply_effects(&mut expected_behaviors, &case["suppressions"], 0.6, false);
    }

    let mut engine = EmotionalEngine::new(50_000.0).unwrap();
    engine
        .on_model_signals(signals.clone(), 50_000.0, 0.6)
        .expect("all supported inferred signals must be accepted");
    let state = snapshot(&engine);

    assert_eq!(number_map(&state["emotions"]), expected_emotions);
    assert_eq!(number_map(&state["behaviors"]), expected_behaviors);
    assert_close(
        state["energy"].as_f64().unwrap(),
        76.0,
        "model signal energy",
    );
    assert_eq!(state["last_signal"].as_str(), Some(""));
    assert_eq!(
        state["last_user_signals"],
        serde_json::to_value(&signals).unwrap()
    );
    assert_close(
        state["relationship"]["closeness"].as_f64().unwrap(),
        28.12,
        "closeness",
    );
    assert_close(
        state["relationship"]["comfort"].as_f64().unwrap(),
        44.98,
        "comfort",
    );
    assert_close(
        state["relationship"]["tension"].as_f64().unwrap(),
        0.5,
        "tension",
    );
    assert_close(
        state["relationship"]["trust"].as_f64().unwrap(),
        50.08,
        "trust",
    );
    assert_close(
        state["relationship"]["familiarity"].as_f64().unwrap(),
        12.0,
        "familiarity",
    );
}

#[test]
fn all_twenty_python_reply_emotions_match_behavior_effects_and_reply_events() {
    let fixture = fixture();
    let cases = fixture["reply_behaviors"]
        .as_object()
        .expect("reply behavior fixtures");
    assert_eq!(cases.len(), 20);

    for (emotion, effects) in cases {
        let mut engine = EmotionalEngine::new(50_000.0).unwrap();
        engine
            .observe_reply(vec![emotion.clone()], 60.0, 50_000.0)
            .expect("supported reply emotion must be accepted");
        engine
            .observe_relationship_reply(vec![emotion.clone()])
            .expect("relationship reply must be accepted");
        let state = snapshot(&engine);

        assert_eq!(
            number_map(&state["emotions"]),
            BTreeMap::from([(emotion.clone(), 52.8)]),
            "{emotion}: reply intensity"
        );
        let mut expected_behaviors = default_behaviors();
        apply_effects(&mut expected_behaviors, effects, 1.0, true);
        assert_eq!(
            number_map(&state["behaviors"]),
            expected_behaviors,
            "{emotion}: reply behavior"
        );
        assert_close(state["energy"].as_f64().unwrap(), 75.65, emotion);
        assert_eq!(state["recent_events"].as_array().unwrap().len(), 1);
        assert_eq!(
            state["recent_events"][0]["name"].as_str(),
            Some("kira_reply")
        );
        assert_eq!(
            state["recent_events"][0]["detail"].as_str(),
            Some(emotion.as_str())
        );

        let expected_closeness = if matches!(
            emotion.as_str(),
            "happy" | "affectionate" | "grateful" | "relieved"
        ) {
            28.025
        } else {
            28.0
        };
        assert_close(
            state["relationship"]["closeness"].as_f64().unwrap(),
            expected_closeness,
            emotion,
        );
    }
}

#[test]
fn all_seventeen_configured_library_events_apply_runtime_impulses() {
    let fixture = fixture();
    let events = fixture["trigger_events"]
        .as_object()
        .expect("trigger event fixtures");
    assert_eq!(events.len(), 17);

    for (event, effects) in events {
        let mut engine = EmotionalEngine::new(50_000.0).unwrap();
        let encoded_effects = serde_json::to_string(effects).unwrap();
        let detail = format!("fixture detail for {event}");
        engine
            .trigger_event(event, 50_000.0, &encoded_effects, Some(&detail))
            .expect("configured event effects must apply");
        let state = snapshot(&engine);

        let expected_emotions = number_map(&effects["runtime_emotions"]);
        assert_eq!(number_map(&state["emotions"]), expected_emotions, "{event}");
        let mut expected_behaviors = default_behaviors();
        apply_effects(
            &mut expected_behaviors,
            &effects["runtime_behaviors"],
            1.0,
            true,
        );
        assert_eq!(
            number_map(&state["behaviors"]),
            expected_behaviors,
            "{event}: behavior impulses"
        );
        assert_eq!(state["recent_events"].as_array().unwrap().len(), 1);
        assert_eq!(
            state["recent_events"][0]["name"].as_str(),
            Some(event.as_str())
        );
        assert_eq!(
            state["recent_events"][0]["detail"].as_str(),
            Some(detail.as_str())
        );
    }
}

#[test]
fn configured_event_effects_reject_unknown_keys_and_invalid_input_atomically() {
    let mut engine = EmotionalEngine::new(50_000.0).unwrap();
    let before = engine.to_json().unwrap();

    for (event, at, effects) in [
        (
            "bad_json",
            50_001.0,
            r#"{"runtime_emotions":{"happy":"not-a-number"}}"#,
        ),
        (
            "unknown_emotion",
            50_001.0,
            r#"{"runtime_emotions":{"not_an_emotion":20}}"#,
        ),
        (
            "unknown_behavior",
            50_001.0,
            r#"{"runtime_behaviors":{"not_a_behavior":20}}"#,
        ),
        (
            "out_of_bounds",
            50_001.0,
            r#"{"runtime_emotions":{"happy":100.1}}"#,
        ),
    ] {
        assert!(
            engine.trigger_event(event, at, effects, None).is_err(),
            "{event}"
        );
        assert_eq!(engine.to_json().unwrap(), before, "{event} must be atomic");
    }
    assert!(engine.trigger_event("bad_time", -1.0, "{}", None).is_err());
    assert_eq!(engine.to_json().unwrap(), before);
}

#[test]
fn python_decimal_rounding_fixtures_match_runtime_event_impulses() {
    let fixture = fixture();
    for case in fixture["python_rounding"].as_array().unwrap() {
        let input = case[0].as_f64().unwrap();
        let expected = case[1].as_f64().unwrap();
        let effects = serde_json::json!({
            "runtime_emotions": {"happy": input}
        });
        let mut engine = EmotionalEngine::new(50_000.0).unwrap();
        engine
            .trigger_event(
                "rounding_fixture",
                50_000.0,
                &serde_json::to_string(&effects).unwrap(),
                None,
            )
            .unwrap();
        let state = snapshot(&engine);
        assert_close(
            state["emotions"]["happy"].as_f64().unwrap(),
            expected,
            "Python decimal rounding",
        );
    }
}

#[test]
fn backward_timestamps_are_rejected_without_mutating_state() {
    let mut engine = EmotionalEngine::new(2_000.0).unwrap();
    let before = engine.to_json().unwrap();
    assert!(engine.observe_signal("down", 1_000.0).is_err());
    assert_eq!(engine.to_json().unwrap(), before);
    assert!(engine.advance(1_999.0).is_err());
    assert_eq!(engine.to_json().unwrap(), before);
    engine.observe_signal("down", 2_000.0).unwrap();
    assert_eq!(snapshot(&engine)["updated_at"].as_f64().unwrap(), 2_000.0);
}

#[test]
fn all_six_python_feedback_fixtures_match_emotion_and_relationship_effects() {
    let fixture = fixture();
    let cases = fixture["feedback_emotions"]
        .as_object()
        .expect("feedback emotion fixtures");
    assert_eq!(cases.len(), 6);

    for (category, effects) in cases {
        let mut engine = EmotionalEngine::new(50_000.0).unwrap();
        engine
            .observe_relationship_feedback(category)
            .expect("supported Python feedback category must be accepted");
        let state = snapshot(&engine);
        assert_eq!(
            number_map(&state["emotions"]),
            number_map(effects),
            "{category}: feedback emotion effects"
        );

        let (expected_comfort, expected_trust, expected_tension) = match category.as_str() {
            "disliked_teasing" => (45.10, 50.06, 0.0),
            "liked_teasing" | "liked_support" | "disliked_formality" | "liked_curiosity" => {
                (45.08, 50.04, 0.0)
            }
            "accuracy_correction" => (45.0, 49.88, 0.0),
            _ => panic!("fixture contains an unsupported feedback category: {category}"),
        };
        assert_close(
            state["relationship"]["comfort"].as_f64().unwrap(),
            expected_comfort,
            category,
        );
        assert_close(
            state["relationship"]["trust"].as_f64().unwrap(),
            expected_trust,
            category,
        );
        assert_close(
            state["relationship"]["tension"].as_f64().unwrap(),
            expected_tension,
            category,
        );
    }
}

#[test]
fn configured_decay_energy_and_absence_boundaries_match_python_defaults() {
    let fixture = fixture();
    let emotion_half_life = fixture["policy"]["emotion_half_life_s"].as_f64().unwrap();
    let behavior_half_life = fixture["policy"]["behavior_half_life_s"].as_f64().unwrap();
    let energy_recovery = fixture["policy"]["energy_recovery_per_second"]
        .as_f64()
        .unwrap();
    let wait_after = fixture["policy"]["wait_after_s"].as_f64().unwrap();
    let away_after = fixture["policy"]["away_after_s"].as_f64().unwrap();
    let very_long_away = fixture["policy"]["very_long_away_s"].as_f64().unwrap();

    assert_eq!(emotion_half_life, 1_320.0);
    assert_eq!(behavior_half_life, 3_300.0);
    assert_eq!(
        fixture["policy"]["decay_visibility_threshold"]
            .as_f64()
            .unwrap(),
        0.8
    );
    assert_eq!(
        fixture["policy"]["user_message_energy_cost"]
            .as_f64()
            .unwrap(),
        0.7
    );
    assert_eq!(
        fixture["policy"]["reply_energy_cost"].as_f64().unwrap(),
        0.35
    );
    assert_eq!(
        fixture["reply_weights"],
        serde_json::json!([0.88, 0.58, 0.40])
    );
    assert_eq!(wait_after, 2_700.0);
    assert_eq!(away_after, 21_600.0);
    assert_eq!(very_long_away, 86_400.0);

    let start = 50_000.0;
    let mut engine = EmotionalEngine::new(start).unwrap();
    engine.observe_signal("excited", start).unwrap();
    engine.advance(start + emotion_half_life).unwrap();
    let state = snapshot(&engine);
    assert_close(
        state["emotions"]["excited"].as_f64().unwrap(),
        11.0,
        "emotion half-life",
    );
    assert_close(
        state["energy"].as_f64().unwrap(),
        75.3 + emotion_half_life * energy_recovery,
        "energy recovery",
    );

    let mut behavior_engine = EmotionalEngine::new(start).unwrap();
    behavior_engine
        .trigger_event(
            "behavior_half_life",
            start,
            r#"{"runtime_behaviors":{"focused":20.0}}"#,
            None,
        )
        .unwrap();
    behavior_engine.advance(start + behavior_half_life).unwrap();
    assert_close(
        snapshot(&behavior_engine)["behaviors"]["focused"]
            .as_f64()
            .unwrap(),
        10.0,
        "behavior half-life",
    );

    let mut waiting = EmotionalEngine::new(start).unwrap();
    waiting.observe_user_message(Vec::new(), start).unwrap();
    waiting
        .observe_user_message(Vec::new(), start + wait_after)
        .unwrap();
    let waiting_state = snapshot(&waiting);
    assert_eq!(waiting_state["emotions"]["bored"].as_f64().unwrap(), 6.0);
    assert!(!waiting_state["emotions"]
        .as_object()
        .unwrap()
        .contains_key("lonely"));

    let mut reunion = EmotionalEngine::new(start).unwrap();
    reunion.observe_user_message(Vec::new(), start).unwrap();
    reunion
        .observe_user_message(Vec::new(), start + away_after)
        .unwrap();
    let reunion_state = snapshot(&reunion);
    assert_eq!(
        reunion_state["emotions"]["affectionate"].as_f64().unwrap(),
        12.0
    );
    assert_eq!(reunion_state["emotions"]["lonely"].as_f64().unwrap(), 5.0);
    assert!(!reunion_state["emotions"]
        .as_object()
        .unwrap()
        .contains_key("nostalgic"));

    let mut very_long = EmotionalEngine::new(start).unwrap();
    very_long.observe_user_message(Vec::new(), start).unwrap();
    very_long
        .observe_user_message(Vec::new(), start + very_long_away)
        .unwrap();
    assert_eq!(
        snapshot(&very_long)["emotions"]["nostalgic"]
            .as_f64()
            .unwrap(),
        10.0
    );
}

#[test]
fn public_typed_signal_apis_are_consumable_without_string_reparsing() {
    let now = 50_000.0;
    let mut user_engine = EmotionalEngine::new(now).unwrap();
    user_engine
        .observe_typed_user_message(&[UserSignal::Thanks, UserSignal::Praise], now)
        .expect("typed user signals must apply");
    let user_state = snapshot(&user_engine);
    assert_eq!(user_state["emotions"]["grateful"].as_f64().unwrap(), 12.0);
    assert_eq!(user_state["emotions"]["proud"].as_f64().unwrap(), 18.0);
    assert_eq!(
        user_state["last_user_signals"],
        serde_json::json!(["thanks", "praise"])
    );
    assert_close(
        user_state["energy"].as_f64().unwrap(),
        75.3,
        "typed user energy",
    );
    assert_close(
        user_state["relationship"]["familiarity"].as_f64().unwrap(),
        12.025,
        "typed user familiarity",
    );

    let mut model_engine = EmotionalEngine::new(now).unwrap();
    model_engine
        .observe_typed_model_signals(&[UserSignal::Down], now, 0.6)
        .expect("typed model signals must apply");
    let model_state = snapshot(&model_engine);
    assert_close(
        model_state["emotions"]["sad"].as_f64().unwrap(),
        9.0,
        "typed model emotion weight",
    );
    assert_close(
        model_state["energy"].as_f64().unwrap(),
        76.0,
        "typed model energy",
    );
}

#[test]
fn public_typed_turn_deduplicates_model_signals_and_counts_the_user_message_once() {
    let now = 50_000.0;
    let mut engine = EmotionalEngine::new(now).unwrap();

    engine
        .observe_typed_turn(
            &[UserSignal::Thanks],
            &[UserSignal::Down, UserSignal::Thanks],
            0.6,
            now,
        )
        .expect("typed turn should combine classified and model-inferred signals");

    let state = snapshot(&engine);
    assert_eq!(
        state["last_user_signals"],
        serde_json::json!(["thanks", "down"])
    );
    assert_eq!(state["last_signal"].as_str(), Some("thanks"));
    assert_eq!(state["recent_events"].as_array().unwrap().len(), 2);
    assert_eq!(
        state["recent_events"][0]["name"].as_str(),
        Some("user_message")
    );
    assert_eq!(
        state["recent_events"][1]["name"].as_str(),
        Some("model_user_signal")
    );

    assert_close(
        state["emotions"]["grateful"].as_f64().unwrap(),
        12.0,
        "classified thanks",
    );
    assert_close(
        state["emotions"]["sad"].as_f64().unwrap(),
        9.0,
        "inferred down",
    );
    assert_close(
        state["emotions"]["affectionate"].as_f64().unwrap(),
        14.4,
        "inferred down affectionate",
    );
    assert_close(
        state["emotions"]["protective"].as_f64().unwrap(),
        10.8,
        "inferred down protective",
    );
    assert_close(
        state["energy"].as_f64().unwrap(),
        75.3,
        "single user-message energy charge",
    );
    assert_close(
        state["relationship"]["familiarity"].as_f64().unwrap(),
        12.025,
        "single relationship message count",
    );
    assert_close(
        state["relationship"]["closeness"].as_f64().unwrap(),
        28.12,
        "classified thanks relationship effect",
    );
    assert_close(
        state["relationship"]["comfort"].as_f64().unwrap(),
        45.10,
        "classified thanks comfort effect",
    );
}

#[test]
fn public_typed_turn_rejects_invalid_model_weight_without_partial_user_mutation() {
    let now = 50_000.0;
    let mut engine = EmotionalEngine::new(now).unwrap();
    let before = engine.to_json().unwrap();

    assert!(engine
        .observe_typed_turn(
            &[UserSignal::Thanks],
            &[UserSignal::Down],
            f64::NAN,
            now + 1.0,
        )
        .is_err());

    assert_eq!(
        engine.to_json().unwrap(),
        before,
        "a rejected mixed typed turn must not retain its user-message half"
    );
}

#[test]
fn public_typed_reply_and_feedback_apis_match_python_emotion_and_relationship_effects() {
    let now = 50_000.0;

    let mut reply_engine = EmotionalEngine::new(now).unwrap();
    reply_engine
        .observe_typed_reply(
            &["happy".to_string(), "affectionate".to_string()],
            60.0,
            now,
        )
        .expect("typed reply should apply emotion, behavior, energy and relationship effects");
    let reply = snapshot(&reply_engine);

    assert_eq!(reply["emotions"]["happy"].as_f64().unwrap(), 52.8);
    assert_eq!(reply["emotions"]["affectionate"].as_f64().unwrap(), 34.8);
    assert_eq!(reply["behaviors"]["cheerful"].as_f64().unwrap(), 8.0);
    assert_eq!(reply["behaviors"]["affectionate"].as_f64().unwrap(), 24.0);
    assert_eq!(reply["behaviors"]["gentle"].as_f64().unwrap(), 6.0);
    assert_close(
        reply["energy"].as_f64().unwrap(),
        75.65,
        "typed reply energy",
    );
    assert_close(
        reply["relationship"]["closeness"].as_f64().unwrap(),
        28.025,
        "typed reply relationship",
    );

    let mut feedback_engine = EmotionalEngine::new(now).unwrap();
    feedback_engine
        .observe_typed_feedback(FeedbackCategory::LikedSupport, now, 1.0)
        .expect("typed feedback should apply emotion and relationship effects");
    let feedback = snapshot(&feedback_engine);

    assert_eq!(feedback["emotions"]["content"].as_f64().unwrap(), 14.0);
    assert_eq!(feedback["emotions"]["affectionate"].as_f64().unwrap(), 6.0);
    assert_close(
        feedback["relationship"]["comfort"].as_f64().unwrap(),
        45.08,
        "typed feedback comfort",
    );
    assert_close(
        feedback["relationship"]["trust"].as_f64().unwrap(),
        50.04,
        "typed feedback trust",
    );
    assert_close(
        feedback["energy"].as_f64().unwrap(),
        76.0,
        "typed feedback energy",
    );
}

#[test]
fn model_weight_and_reply_intensity_are_bounded_and_rejections_are_atomic() {
    let mut engine = EmotionalEngine::new(50_000.0).unwrap();
    let before = engine.to_json().unwrap();
    for weight in [-0.01, 1.01, f64::NAN, f64::INFINITY] {
        assert!(engine
            .on_model_signals(vec!["praise".into()], 50_001.0, weight)
            .is_err());
        assert_eq!(engine.to_json().unwrap(), before);
    }
    for intensity in [-0.01, 100.01, f64::NAN, f64::INFINITY] {
        assert!(engine
            .observe_reply(vec!["happy".into()], intensity, 50_001.0)
            .is_err());
        assert_eq!(engine.to_json().unwrap(), before);
    }
}
