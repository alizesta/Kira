//! Public KR-07 contracts: bounded explicit-feedback learning, isolation and rollback.
use kira_emotional_engine::{
    ChangeCause, CharacterId, CharacterProfile, CharacterState, EmotionEvent, EmotionEventPayload,
    EventApplyOutcome, EventProvenance, FeedbackCategory, FeedbackEvidence, LearningError,
    LearningOutcome, LearningPolicy,
};
use std::collections::BTreeMap;

const COOLDOWN: f64 = 8.0 * 3600.0;
const T0: f64 = 1_000.0;

/// `(trait, python default baseline, python delta)`.
type Rule = (&'static str, f64, f64);
type PayloadMutation = Box<dyn Fn(&mut serde_json::Value)>;

fn id(value: &str) -> CharacterId {
    CharacterId::new(value).unwrap()
}

fn profile(character: &str, baseline: &[(&str, f64)]) -> CharacterProfile {
    CharacterProfile {
        id: id(character),
        display_name: character.to_owned(),
        identity_version: 1,
        baseline_traits: baseline
            .iter()
            .map(|(k, v)| ((*k).to_owned(), *v))
            .collect(),
    }
}

fn state(character: &str) -> CharacterState {
    CharacterState::new(profile(character, &[])).unwrap()
}

/// Threshold 1 and no cooldown: every explicit feedback adjusts, so bounds are easy to exercise.
fn fast_policy() -> LearningPolicy {
    LearningPolicy {
        repetition_threshold: 1,
        cooldown_seconds: 0.0,
        ..LearningPolicy::default()
    }
}

fn fast_state(character: &str, baseline: &[(&str, f64)]) -> CharacterState {
    CharacterState::new(profile(character, baseline))
        .unwrap()
        .with_learning_policy(fast_policy())
        .unwrap()
}

fn feed(
    state: &mut CharacterState,
    character: &CharacterId,
    category: FeedbackCategory,
    now: f64,
) -> LearningOutcome {
    state
        .record_trait_feedback(character, FeedbackEvidence::explicit(category), now)
        .unwrap()
}

fn traits(state: &CharacterState, character: &CharacterId) -> BTreeMap<String, f64> {
    state.learning(character).unwrap().traits().clone()
}

fn close(left: f64, right: f64) {
    assert!((left - right).abs() < 1e-9, "{left} != {right}");
}

#[test]
fn every_category_matches_the_python_learning_rules() {
    // (category, [(trait, python default baseline, python delta)])
    let table: [(FeedbackCategory, &[Rule]); 6] = [
        (
            FeedbackCategory::LikedTeasing,
            &[("teasing", 0.68, 0.010), ("playfulness", 0.78, 0.006)],
        ),
        (
            FeedbackCategory::DislikedTeasing,
            &[
                ("teasing", 0.68, -0.012),
                ("playfulness", 0.78, -0.006),
                ("patience", 0.70, 0.004),
            ],
        ),
        (
            FeedbackCategory::LikedSupport,
            &[("warmth", 0.76, 0.008), ("empathy", 0.84, 0.010)],
        ),
        (
            FeedbackCategory::DislikedFormality,
            &[("warmth", 0.76, 0.004), ("playfulness", 0.78, 0.004)],
        ),
        (
            FeedbackCategory::LikedCuriosity,
            &[("curiosity", 0.72, 0.010)],
        ),
        (
            FeedbackCategory::AccuracyCorrection,
            &[("carefulness", 0.76, 0.012), ("confidence", 0.78, -0.004)],
        ),
    ];
    for (category, expected) in table {
        let kira = id("kira");
        let mut state = state("kira");
        let before = traits(&state, &kira);

        assert_eq!(
            feed(&mut state, &kira, category, T0),
            LearningOutcome::Observed { count: 1 }
        );
        assert_eq!(
            traits(&state, &kira),
            before,
            "one observation must not change traits"
        );

        let outcome = feed(&mut state, &kira, category, T0 + COOLDOWN);
        let LearningOutcome::Adjusted { version, changes } = outcome else {
            panic!("second observation must adjust {category:?}");
        };
        assert_eq!(version, 1);
        assert_eq!(changes.len(), expected.len());
        for (name, base, delta) in expected {
            close(
                state.learning(&kira).unwrap().trait_value(name).unwrap(),
                base + delta,
            );
        }
        // Every trait outside the rule stays untouched.
        let after = traits(&state, &kira);
        for (name, value) in &before {
            if !expected.iter().any(|(rule, _, _)| rule == name) {
                assert_eq!(after[name], *value, "{name} must not move for {category:?}");
            }
        }
    }
}

#[test]
fn cooldown_is_eight_hours_and_strict() {
    let kira = id("kira");
    let mut state = state("kira");
    let category = FeedbackCategory::LikedSupport;

    assert_eq!(
        feed(&mut state, &kira, category, T0),
        LearningOutcome::Observed { count: 1 }
    );
    assert_eq!(
        feed(&mut state, &kira, category, T0 + 1.0),
        LearningOutcome::CooldownActive
    );
    assert_eq!(
        feed(&mut state, &kira, category, T0 + COOLDOWN - 0.5),
        LearningOutcome::CooldownActive
    );
    assert_eq!(
        state
            .learning(&kira)
            .unwrap()
            .evidence(category)
            .unwrap()
            .count,
        1
    );

    // A different category has its own cooldown.
    assert_eq!(
        feed(
            &mut state,
            &kira,
            FeedbackCategory::LikedCuriosity,
            T0 + 2.0
        ),
        LearningOutcome::Observed { count: 1 }
    );
    // Exactly eight hours after the counted observation the category is accepted again.
    assert!(matches!(
        feed(&mut state, &kira, category, T0 + COOLDOWN),
        LearningOutcome::Adjusted { .. }
    ));
}

#[test]
fn repetition_threshold_is_an_explicit_policy() {
    let kira = id("kira");
    let policy = LearningPolicy {
        repetition_threshold: 3,
        cooldown_seconds: 0.0,
        ..LearningPolicy::default()
    };
    let mut state = CharacterState::new(profile("kira", &[]))
        .unwrap()
        .with_learning_policy(policy)
        .unwrap();
    let category = FeedbackCategory::LikedCuriosity;
    assert_eq!(
        feed(&mut state, &kira, category, T0),
        LearningOutcome::Observed { count: 1 }
    );
    assert_eq!(
        feed(&mut state, &kira, category, T0 + 1.0),
        LearningOutcome::Observed { count: 2 }
    );
    assert!(matches!(
        feed(&mut state, &kira, category, T0 + 2.0),
        LearningOutcome::Adjusted { version: 1, .. }
    ));
    assert_eq!(state.learning(&kira).unwrap().version(), 1);
}

#[test]
fn learned_traits_never_leave_the_baseline_band() {
    let kira = id("kira");
    let mut state = fast_state("kira", &[("teasing", 0.05), ("confidence", 0.97)]);
    for step in 0..400 {
        let now = T0 + f64::from(step);
        feed(&mut state, &kira, FeedbackCategory::DislikedTeasing, now);
        feed(&mut state, &kira, FeedbackCategory::LikedTeasing, now);
        feed(&mut state, &kira, FeedbackCategory::LikedCuriosity, now);
        let learning = state.learning(&kira).unwrap();
        for (name, value) in learning.traits() {
            let (low, high) = learning.trait_bounds(name).unwrap();
            assert!(
                *value >= low && *value <= high,
                "{name}={value} outside [{low}, {high}]"
            );
        }
    }

    // Ordinary baseline: ±0.12 offset reached exactly, never exceeded.
    let mut ordinary = fast_state("ren", &[]);
    let ren = id("ren");
    for step in 0..400 {
        feed(
            &mut ordinary,
            &ren,
            FeedbackCategory::DislikedTeasing,
            T0 + f64::from(step),
        );
    }
    close(
        ordinary
            .learning(&ren)
            .unwrap()
            .trait_value("teasing")
            .unwrap(),
        0.68 - 0.12,
    );
    close(
        ordinary
            .learning(&ren)
            .unwrap()
            .trait_value("patience")
            .unwrap(),
        0.70 + 0.12,
    );

    // Baselines near the ends of [0, 1] are clamped by the absolute range as well.
    let learning = state.learning(&kira).unwrap();
    assert_eq!(learning.trait_bounds("teasing").unwrap().0, 0.0);
    assert_eq!(learning.trait_bounds("confidence").unwrap().1, 1.0);
}

#[test]
fn per_update_delta_is_capped_by_policy() {
    let kira = id("kira");
    let policy = LearningPolicy {
        max_step_delta: 0.005,
        ..fast_policy()
    };
    let mut state = CharacterState::new(profile("kira", &[]))
        .unwrap()
        .with_learning_policy(policy)
        .unwrap();
    let LearningOutcome::Adjusted { changes, .. } =
        feed(&mut state, &kira, FeedbackCategory::DislikedTeasing, T0)
    else {
        panic!("threshold 1 must adjust immediately");
    };
    for change in &changes {
        assert!(
            (change.after - change.before).abs() <= 0.005 + 1e-12,
            "{change:?}"
        );
    }
    let learning = state.learning(&kira).unwrap();
    close(learning.trait_value("teasing").unwrap(), 0.68 - 0.005);
    close(learning.trait_value("playfulness").unwrap(), 0.78 - 0.005);
    close(learning.trait_value("patience").unwrap(), 0.70 + 0.004);
}

#[test]
fn evidence_must_be_confident_and_valid() {
    let kira = id("kira");
    let mut state = state("kira");
    let pristine = state.learning(&kira).unwrap().clone();

    let weak = FeedbackEvidence {
        category: FeedbackCategory::LikedSupport,
        confidence: 0.5,
    };
    assert_eq!(
        state.record_trait_feedback(&kira, weak, T0),
        Ok(LearningOutcome::BelowConfidence)
    );
    assert_eq!(
        state.learning(&kira).unwrap(),
        &pristine,
        "weak evidence must not be recorded"
    );

    for confidence in [f64::NAN, f64::INFINITY, -0.1, 1.5] {
        let bad = FeedbackEvidence {
            category: FeedbackCategory::LikedSupport,
            confidence,
        };
        assert_eq!(
            state.record_trait_feedback(&kira, bad, T0),
            Err(LearningError::InvalidEvidence)
        );
    }
    assert_eq!(state.learning(&kira).unwrap(), &pristine);
}

#[test]
fn invalid_or_backwards_time_is_rejected_without_mutation() {
    let kira = id("kira");
    let mut state = state("kira");
    let evidence = FeedbackEvidence::explicit(FeedbackCategory::LikedSupport);
    let pristine = state.learning(&kira).unwrap().clone();
    for now in [f64::NAN, f64::INFINITY, -1.0] {
        assert_eq!(
            state.record_trait_feedback(&kira, evidence, now),
            Err(LearningError::InvalidTimestamp)
        );
    }
    assert_eq!(state.learning(&kira).unwrap(), &pristine);

    state.record_trait_feedback(&kira, evidence, T0).unwrap();
    let recorded = state.learning(&kira).unwrap().clone();
    assert_eq!(
        state.record_trait_feedback(&kira, evidence, T0 - 1.0),
        Err(LearningError::InvalidTimestamp)
    );
    assert_eq!(
        state.rollback_learning(&kira, 0, T0 - 1.0),
        Err(LearningError::InvalidTimestamp)
    );
    assert_eq!(state.learning(&kira).unwrap(), &recorded);
}

#[test]
fn learning_is_scoped_to_one_character() {
    let kira = id("kira");
    let ren = id("ren");
    let mut kira_state = fast_state("kira", &[]);
    let mut ren_state = fast_state("ren", &[]);
    let ren_pristine = ren_state.learning(&ren).unwrap().clone();
    let identity = kira_state.profile().clone();

    let evidence = FeedbackEvidence::explicit(FeedbackCategory::LikedSupport);
    assert_eq!(
        kira_state.record_trait_feedback(&ren, evidence, T0),
        Err(LearningError::ScopeMismatch)
    );
    assert_eq!(
        kira_state.rollback_learning(&ren, 0, T0),
        Err(LearningError::ScopeMismatch)
    );
    assert_eq!(
        kira_state.serialize_learning(&ren),
        Err(LearningError::ScopeMismatch)
    );
    assert_eq!(
        kira_state.learning(&ren).map(|_| ()),
        Err(LearningError::ScopeMismatch)
    );

    // Interleaved feedback: each character learns only from its own evidence.
    feed(&mut kira_state, &kira, FeedbackCategory::LikedSupport, T0);
    feed(
        &mut ren_state,
        &ren,
        FeedbackCategory::AccuracyCorrection,
        T0,
    );
    feed(
        &mut kira_state,
        &kira,
        FeedbackCategory::LikedSupport,
        T0 + 1.0,
    );
    assert_eq!(kira_state.learning(&kira).unwrap().version(), 2);
    assert_eq!(ren_state.learning(&ren).unwrap().version(), 1);
    assert_ne!(
        kira_state.learning(&kira).unwrap().traits(),
        ren_state.learning(&ren).unwrap().traits()
    );
    assert!(ren_state
        .learning(&ren)
        .unwrap()
        .evidence(FeedbackCategory::LikedSupport)
        .is_none());
    assert_ne!(ren_state.learning(&ren).unwrap(), &ren_pristine);

    // A profile exported by one character can never be installed into another.
    let kira_json = kira_state.serialize_learning(&kira).unwrap();
    let before = ren_state.learning(&ren).unwrap().clone();
    assert_eq!(
        ren_state.restore_learning(&ren, &kira_json, T0 + 10.0),
        Err(LearningError::ScopeMismatch)
    );
    assert_eq!(
        ren_state.restore_learning(&kira, &kira_json, T0 + 10.0),
        Err(LearningError::ScopeMismatch)
    );
    assert_eq!(ren_state.learning(&ren).unwrap(), &before);

    // Learning never rewrites identity.
    assert_eq!(kira_state.profile(), &identity);
}

#[test]
fn rollback_restores_a_prior_version_for_that_character_only() {
    let kira = id("kira");
    let ren = id("ren");
    let mut kira_state = fast_state("kira", &[]);
    let mut ren_state = fast_state("ren", &[]);

    let mut seen = vec![(0_u64, traits(&kira_state, &kira))];
    for step in 0..3 {
        let outcome = feed(
            &mut kira_state,
            &kira,
            FeedbackCategory::LikedSupport,
            T0 + f64::from(step),
        );
        let LearningOutcome::Adjusted { version, .. } = outcome else {
            panic!("must adjust")
        };
        seen.push((version, traits(&kira_state, &kira)));
    }
    feed(&mut ren_state, &ren, FeedbackCategory::LikedCuriosity, T0);
    let ren_before = ren_state.learning(&ren).unwrap().clone();
    let pre_rollback = traits(&kira_state, &kira);

    let restored = kira_state.rollback_learning(&kira, 1, T0 + 10.0).unwrap();
    assert_eq!(restored, 4, "rollback creates a new, higher version");
    assert_eq!(traits(&kira_state, &kira), seen[1].1);
    let learning = kira_state.learning(&kira).unwrap();
    assert_eq!(
        learning.revision().cause,
        ChangeCause::Rollback {
            restored_version: 1
        }
    );
    assert_eq!(
        learning
            .evidence(FeedbackCategory::LikedSupport)
            .unwrap()
            .count,
        1
    );
    assert_eq!(
        ren_state.learning(&ren).unwrap(),
        &ren_before,
        "other characters are untouched"
    );

    // The pre-rollback profile is kept, so the rollback itself can be undone.
    kira_state.rollback_learning(&kira, 3, T0 + 11.0).unwrap();
    assert_eq!(traits(&kira_state, &kira), pre_rollback);

    // Unknown, current and never-created versions are refused without changes.
    let current = kira_state.learning(&kira).unwrap().clone();
    let live = current.version();
    for version in [live, live + 5, 99] {
        assert_eq!(
            kira_state.rollback_learning(&kira, version, T0 + 12.0),
            Err(LearningError::UnknownVersion(version))
        );
    }
    assert_eq!(kira_state.learning(&kira).unwrap(), &current);
}

#[test]
fn history_is_bounded() {
    let kira = id("kira");
    let policy = LearningPolicy {
        max_history: 2,
        ..fast_policy()
    };
    let mut state = CharacterState::new(profile("kira", &[]))
        .unwrap()
        .with_learning_policy(policy)
        .unwrap();
    for step in 0..5 {
        feed(
            &mut state,
            &kira,
            FeedbackCategory::LikedCuriosity,
            T0 + f64::from(step),
        );
    }
    let learning = state.learning(&kira).unwrap();
    let versions: Vec<u64> = learning
        .history()
        .map(|snapshot| snapshot.revision.version)
        .collect();
    assert_eq!(versions, vec![3, 4]);
    assert_eq!(learning.version(), 5);
    assert_eq!(
        state.rollback_learning(&kira, 0, T0 + 10.0),
        Err(LearningError::UnknownVersion(0))
    );
}

#[test]
fn profile_json_round_trips_exactly() {
    let kira = id("kira");
    let mut source = fast_state("kira", &[]);
    for step in 0..4 {
        feed(
            &mut source,
            &kira,
            FeedbackCategory::AccuracyCorrection,
            T0 + f64::from(step),
        );
    }
    source.rollback_learning(&kira, 2, T0 + 10.0).unwrap();
    let payload = source.serialize_learning(&kira).unwrap();

    let mut target = fast_state("kira", &[]);
    target.restore_learning(&kira, &payload, T0 + 20.0).unwrap();
    assert_eq!(
        target.learning(&kira).unwrap(),
        source.learning(&kira).unwrap()
    );
    assert_eq!(target.serialize_learning(&kira).unwrap(), payload);
}

#[test]
fn invalid_payloads_are_rejected_and_leave_state_unchanged() {
    let kira = id("kira");
    let mut source = fast_state("kira", &[]);
    for step in 0..3 {
        feed(
            &mut source,
            &kira,
            FeedbackCategory::LikedSupport,
            T0 + f64::from(step),
        );
    }
    let valid: serde_json::Value =
        serde_json::from_str(&source.serialize_learning(&kira).unwrap()).unwrap();

    let mutations: Vec<(&str, PayloadMutation)> = vec![
        (
            "unknown field",
            Box::new(|v| {
                v["extra"] = serde_json::json!(1);
            }),
        ),
        (
            "unsupported schema",
            Box::new(|v| {
                v["schema_version"] = serde_json::json!(99);
            }),
        ),
        (
            "trait above band",
            Box::new(|v| {
                v["profile"]["traits"]["warmth"] = serde_json::json!(0.99);
            }),
        ),
        (
            "trait below band",
            Box::new(|v| {
                v["profile"]["traits"]["warmth"] = serde_json::json!(0.0);
            }),
        ),
        (
            "unknown trait",
            Box::new(|v| {
                v["profile"]["traits"]["mood"] = serde_json::json!(0.5);
            }),
        ),
        (
            "missing trait",
            Box::new(|v| {
                v["profile"]["traits"]
                    .as_object_mut()
                    .unwrap()
                    .remove("warmth");
            }),
        ),
        (
            "unknown category",
            Box::new(|v| {
                v["profile"]["evidence"]["flattery"] =
                    serde_json::json!({"count":1,"applied":0,"last_at":5.0});
            }),
        ),
        (
            "applied exceeds count",
            Box::new(|v| {
                v["profile"]["evidence"]["liked_support"]["applied"] = serde_json::json!(50);
            }),
        ),
        (
            "future revision",
            Box::new(|v| {
                v["revision"]["created_at"] = serde_json::json!(1.0e9);
            }),
        ),
        (
            "future evidence",
            Box::new(|v| {
                v["profile"]["evidence"]["liked_support"]["last_at"] = serde_json::json!(1.0e9);
            }),
        ),
        (
            "baseline cause with a version",
            Box::new(|v| {
                v["revision"]["cause"] = serde_json::json!({"kind":"baseline"});
            }),
        ),
        (
            "history out of order",
            Box::new(|v| {
                v["history"].as_array_mut().unwrap().reverse();
            }),
        ),
        (
            "history newer than live",
            Box::new(|v| {
                v["revision"]["version"] = serde_json::json!(1);
            }),
        ),
        (
            "too much history",
            Box::new(|v| {
                let first = v["history"][0].clone();
                let list = v["history"].as_array_mut().unwrap();
                for _ in 0..20 {
                    list.push(first.clone());
                }
            }),
        ),
    ];

    let mut target = fast_state("kira", &[]);
    feed(&mut target, &kira, FeedbackCategory::LikedCuriosity, T0);
    let before = target.learning(&kira).unwrap().clone();
    for (label, mutate) in mutations {
        let mut broken = valid.clone();
        mutate(&mut broken);
        let result = target.restore_learning(&kira, &broken.to_string(), T0 + 100.0);
        assert!(
            matches!(result, Err(LearningError::InvalidPayload(_))),
            "{label}: {result:?}"
        );
        assert_eq!(
            target.learning(&kira).unwrap(),
            &before,
            "{label} must not partially apply"
        );
    }
    assert!(matches!(
        target.restore_learning(&kira, "not json", T0 + 100.0),
        Err(LearningError::InvalidPayload(_))
    ));
    assert_eq!(target.learning(&kira).unwrap(), &before);
}

#[test]
fn policy_must_be_safe() {
    let base = LearningPolicy::default();
    let invalid = [
        LearningPolicy {
            max_offset: 0.0,
            ..base
        },
        LearningPolicy {
            max_offset: 1.5,
            ..base
        },
        LearningPolicy {
            max_offset: f64::NAN,
            ..base
        },
        LearningPolicy {
            max_step_delta: 0.0,
            ..base
        },
        LearningPolicy {
            max_step_delta: 0.2,
            ..base
        },
        LearningPolicy {
            repetition_threshold: 0,
            ..base
        },
        LearningPolicy {
            min_confidence: -0.1,
            ..base
        },
        LearningPolicy {
            min_confidence: 1.1,
            ..base
        },
        LearningPolicy {
            cooldown_seconds: -1.0,
            ..base
        },
        LearningPolicy {
            cooldown_seconds: f64::INFINITY,
            ..base
        },
        LearningPolicy {
            max_history: 0,
            ..base
        },
        LearningPolicy {
            max_history: 65,
            ..base
        },
    ];
    for policy in invalid {
        let result = CharacterState::new(profile("kira", &[]))
            .unwrap()
            .with_learning_policy(policy);
        assert_eq!(
            result.map(|_| ()),
            Err(LearningError::InvalidPolicy),
            "{policy:?}"
        );
    }
    assert!(base.validate().is_ok());
    // The default policy is the Python baseline.
    assert_eq!(base.max_offset, 0.12);
    assert_eq!(base.repetition_threshold, 2);
    assert_eq!(base.cooldown_seconds, COOLDOWN);
}

#[test]
fn baseline_follows_the_profile_and_ignores_unknown_traits() {
    let kira = id("kira");
    let state =
        CharacterState::new(profile("kira", &[("warmth", 0.5), ("not-a-trait", 0.9)])).unwrap();
    let learning = state.learning(&kira).unwrap();
    assert_eq!(learning.traits().len(), 10);
    assert_eq!(learning.baseline()["warmth"], 0.5);
    assert_eq!(learning.baseline()["empathy"], 0.84);
    assert!(learning.traits().get("not-a-trait").is_none());
    assert_eq!(learning.traits(), learning.baseline());
    assert_eq!(learning.version(), 0);
    assert_eq!(learning.revision().cause, ChangeCause::Baseline);
}

#[test]
fn snapshot_schema_v3_leaves_learning_untouched() {
    let kira = id("kira");
    let mut state = fast_state("kira", &[]);
    feed(&mut state, &kira, FeedbackCategory::LikedSupport, T0);
    let learned = state.learning(&kira).unwrap().clone();

    let snapshot = state.snapshot(&kira, T0 + 5.0).unwrap();
    state
        .restore_snapshot(&kira, snapshot.clone(), T0 + 6.0)
        .unwrap();
    assert_eq!(
        state.learning(&kira).unwrap(),
        &learned,
        "restore keeps the live learning profile"
    );

    // A character rebuilt from a snapshot has no persisted learning yet and starts at baseline.
    let rebuilt = CharacterState::from_snapshot(&kira, snapshot, T0 + 6.0).unwrap();
    assert_eq!(rebuilt.learning(&kira).unwrap().version(), 0);
    assert_eq!(
        rebuilt.learning(&kira).unwrap().traits(),
        rebuilt.learning(&kira).unwrap().baseline()
    );
}

#[test]
fn canonical_feedback_event_updates_learning_and_emotion_once() {
    let kira = id("kira");
    let mut state = state("kira");
    let event = EmotionEvent {
        event_id: "feedback-001".to_owned(),
        character_id: "kira".to_owned(),
        occurred_at: T0,
        confidence: 1.0,
        provenance: EventProvenance::Classifier,
        payload: EmotionEventPayload::Feedback {
            category: FeedbackCategory::LikedSupport,
            evidence_confidence: 1.0,
        },
    };

    assert_eq!(
        state.apply_event(&kira, event.clone()).unwrap(),
        EventApplyOutcome::Applied
    );
    assert_eq!(
        state
            .learning(&kira)
            .unwrap()
            .evidence(FeedbackCategory::LikedSupport)
            .unwrap()
            .count,
        1
    );
    let emotional: serde_json::Value = serde_json::from_str(
        &state
            .emotional_engine(&kira)
            .unwrap()
            .to_state_json()
            .unwrap(),
    )
    .unwrap();
    assert_eq!(emotional["emotions"]["content"], 14.0);
    assert_eq!(emotional["emotions"]["affectionate"], 6.0);

    // The same ID is idempotent even when a retry carries an older timestamp.
    let mut retry = event;
    retry.occurred_at = T0 - 10.0;
    assert_eq!(
        state.apply_event(&kira, retry).unwrap(),
        EventApplyOutcome::Duplicate
    );
    assert_eq!(
        state
            .learning(&kira)
            .unwrap()
            .evidence(FeedbackCategory::LikedSupport)
            .unwrap()
            .count,
        1
    );
}

#[test]
fn feedback_event_confidence_scales_effects_and_learning_threshold() {
    let kira = id("kira");
    let mut state = state("kira");
    let event = EmotionEvent {
        event_id: "feedback-low-confidence".to_owned(),
        character_id: "kira".to_owned(),
        occurred_at: T0,
        confidence: 1.0,
        provenance: EventProvenance::Classifier,
        payload: EmotionEventPayload::Feedback {
            category: FeedbackCategory::LikedSupport,
            evidence_confidence: 0.5,
        },
    };
    assert_eq!(
        state.apply_event(&kira, event).unwrap(),
        EventApplyOutcome::Applied
    );
    assert!(state
        .learning(&kira)
        .unwrap()
        .evidence(FeedbackCategory::LikedSupport)
        .is_none());
    let emotional: serde_json::Value = serde_json::from_str(
        &state
            .emotional_engine(&kira)
            .unwrap()
            .to_state_json()
            .unwrap(),
    )
    .unwrap();
    assert_eq!(emotional["emotions"]["content"], 7.0);
    assert_eq!(emotional["emotions"]["affectionate"], 3.0);
}

#[test]
fn feedback_events_reject_invalid_confidence_and_cross_character_scope() {
    let kira = id("kira");
    let ren = id("ren");
    let mut kira_state = state("kira");
    let mut ren_state = state("ren");
    let event = EmotionEvent {
        event_id: "scoped-feedback".to_owned(),
        character_id: "kira".to_owned(),
        occurred_at: T0,
        confidence: 1.0,
        provenance: EventProvenance::Classifier,
        payload: EmotionEventPayload::Feedback {
            category: FeedbackCategory::LikedTeasing,
            evidence_confidence: 1.0,
        },
    };

    assert!(kira_state.apply_event(&ren, event.clone()).is_err());
    assert_eq!(kira_state.learning(&kira).unwrap().version(), 0);
    assert!(kira_state
        .learning(&kira)
        .unwrap()
        .evidence(FeedbackCategory::LikedTeasing)
        .is_none());

    let mut invalid = event.clone();
    invalid.event_id = "invalid-confidence".to_owned();
    invalid.payload = EmotionEventPayload::Feedback {
        category: FeedbackCategory::LikedTeasing,
        evidence_confidence: f64::NAN,
    };
    assert!(kira_state.apply_event(&kira, invalid).is_err());
    assert_eq!(kira_state.learning(&kira).unwrap().version(), 0);

    assert_eq!(
        kira_state.apply_event(&kira, event.clone()).unwrap(),
        EventApplyOutcome::Applied
    );
    let ren_event = EmotionEvent {
        character_id: "ren".to_owned(),
        ..event
    };
    assert_eq!(
        ren_state.apply_event(&ren, ren_event).unwrap(),
        EventApplyOutcome::Applied
    );
    assert_eq!(
        kira_state
            .learning(&kira)
            .unwrap()
            .evidence(FeedbackCategory::LikedTeasing)
            .unwrap()
            .count,
        1
    );
    assert_eq!(
        ren_state
            .learning(&ren)
            .unwrap()
            .evidence(FeedbackCategory::LikedTeasing)
            .unwrap()
            .count,
        1
    );
}
