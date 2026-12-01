use kira_emotional_engine::{
    EmotionEvent, EmotionEventPayload, EmotionalEngine, EventProvenance, RuntimeEventEffects,
    UserSignal,
};
use serde_json::Value;
use std::collections::BTreeMap;

const T0: f64 = 50_000.0;

fn state(engine: &EmotionalEngine) -> Value {
    serde_json::from_str(&engine.to_json().unwrap()).unwrap()
}

fn event(
    event_id: &str,
    occurred_at: f64,
    confidence: f64,
    provenance: EventProvenance,
    payload: EmotionEventPayload,
) -> EmotionEvent {
    EmotionEvent {
        event_id: event_id.to_owned(),
        character_id: "kira".to_owned(),
        occurred_at,
        confidence,
        provenance,
        payload,
    }
}

fn impulse_event(event_id: &str, emotion: &str, amount: f64) -> EmotionEvent {
    EmotionEvent {
        event_id: event_id.to_owned(),
        character_id: "kira".to_owned(),
        occurred_at: T0,
        confidence: 1.0,
        provenance: EventProvenance::EmotionLibrary,
        payload: EmotionEventPayload::LibraryEvent {
            name: "parity_fixture".to_owned(),
            detail: None,
            effects: RuntimeEventEffects {
                runtime_emotions: BTreeMap::from([(emotion.to_owned(), amount)]),
                runtime_behaviors: BTreeMap::new(),
            },
        },
    }
}

#[test]
fn canonical_classifier_confidence_scales_impulses_but_not_message_accounting() {
    let mut engine = EmotionalEngine::new(T0).unwrap();
    let classified = event(
        "confidence-half",
        T0,
        0.5,
        EventProvenance::Classifier,
        EmotionEventPayload::UserMessage {
            signals: vec![UserSignal::Down],
        },
    );
    assert!(engine.apply_event(&classified).unwrap());

    let snapshot = state(&engine);
    assert_eq!(snapshot["emotions"]["sad"], 7.5);
    assert_eq!(snapshot["emotion_momentum"]["sad"], 1.875);
    assert_eq!(snapshot["active_emotion"], "affectionate");
    assert_eq!(snapshot["energy"], 75.3);
    assert_eq!(snapshot["relationship"]["familiarity"], 12.025);

    let rejected = event(
        "confidence-invalid",
        T0,
        1.01,
        EventProvenance::Classifier,
        EmotionEventPayload::UserMessage {
            signals: vec![UserSignal::Down],
        },
    );
    let before = engine.to_json().unwrap();
    assert!(engine.apply_event(&rejected).is_err());
    assert_eq!(engine.to_json().unwrap(), before);
}

#[test]
fn hysteresis_holds_near_ties_then_switches_at_the_eight_point_margin() {
    let mut engine = EmotionalEngine::new(T0).unwrap();
    assert!(engine
        .apply_event(&impulse_event("sad-lead", "sad", 20.0))
        .unwrap());
    assert_eq!(state(&engine)["active_emotion"], "sad");

    assert!(engine
        .apply_event(&impulse_event("happy-near-tie", "happy", 27.0))
        .unwrap());
    assert_eq!(state(&engine)["active_emotion"], "sad");

    assert!(engine
        .apply_event(&impulse_event("happy-crosses-margin", "happy", 1.0))
        .unwrap());
    let after_switch = state(&engine);
    assert_eq!(after_switch["active_emotion"], "happy");
    assert_eq!(after_switch["emotions"]["happy"], 28.0);
    assert!((after_switch["emotion_momentum"]["happy"].as_f64().unwrap() - 5.3125).abs() < 0.001);

    engine.advance_native(T0 + 1_320.0).unwrap();
    let after_decay = state(&engine);
    assert_eq!(after_decay["active_emotion"], "happy");
    assert!((after_decay["emotion_momentum"]["happy"].as_f64().unwrap() - 2.65625).abs() < 0.001);
}

#[test]
fn initiative_uses_profile_specific_traits_and_event_confidence() {
    let initiative = |event_id: &str, confidence: f64| {
        event(
            event_id,
            T0,
            confidence,
            EventProvenance::System,
            EmotionEventPayload::Initiative {
                kind: "check_in".to_owned(),
                intensity: 40.0,
                detail: None,
            },
        )
    };

    let mut warm = EmotionalEngine::new(T0).unwrap();
    warm.apply_event_with_profile(
        &initiative("warm-check-in", 1.0),
        &BTreeMap::from([("warmth".to_owned(), 1.0)]),
    )
    .unwrap();

    let mut reserved = EmotionalEngine::new(T0).unwrap();
    reserved
        .apply_event_with_profile(
            &initiative("reserved-check-in", 1.0),
            &BTreeMap::from([("warmth".to_owned(), 0.0)]),
        )
        .unwrap();

    let mut uncertain = EmotionalEngine::new(T0).unwrap();
    uncertain
        .apply_event_with_profile(
            &initiative("uncertain-check-in", 0.5),
            &BTreeMap::from([("warmth".to_owned(), 1.0)]),
        )
        .unwrap();

    assert_eq!(state(&warm)["emotions"]["affectionate"], 15.0);
    assert_eq!(state(&reserved)["emotions"]["affectionate"], 5.0);
    assert_eq!(state(&uncertain)["emotions"]["affectionate"], 7.5);
    assert_eq!(state(&warm)["behaviors"]["gentle"], 9.0);
    assert_eq!(state(&reserved)["behaviors"]["gentle"], 3.0);
    assert_eq!(state(&uncertain)["behaviors"]["gentle"], 4.5);
}

#[test]
fn stale_and_non_finite_event_timestamps_are_rejected_atomically() {
    let mut engine = EmotionalEngine::new(T0).unwrap();
    engine
        .apply_event(&impulse_event("seed-time", "sad", 12.0))
        .unwrap();
    let before = engine.to_json().unwrap();

    let stale = event(
        "stale-event",
        T0 - 1.0,
        1.0,
        EventProvenance::Classifier,
        EmotionEventPayload::UserMessage {
            signals: vec![UserSignal::Thanks],
        },
    );
    assert!(engine.apply_event(&stale).is_err());
    assert_eq!(engine.to_json().unwrap(), before);

    let non_finite = event(
        "nan-event",
        f64::NAN,
        1.0,
        EventProvenance::Classifier,
        EmotionEventPayload::UserMessage {
            signals: vec![UserSignal::Thanks],
        },
    );
    assert!(engine.apply_event(&non_finite).is_err());
    assert_eq!(engine.to_json().unwrap(), before);
}
