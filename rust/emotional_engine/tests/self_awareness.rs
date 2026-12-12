//! Public contracts for the KR-08 unified self-awareness facade.
use kira_emotional_engine::{
    AggregateSnapshotError, CapabilityEstimate, CapabilityEvidence, CapabilityLimit, CharacterId,
    CharacterProfile, EmotionEvent, EmotionEventPayload, EmotionalEngine, EmotionalMemory,
    EventProvenance, EvidenceSource, EvidenceStatus, FeedbackCategory, MemoryKind,
    ReplyObservation, SelfAwarenessError, SelfAwarenessRuntime, SelfModel, SelfModelError,
    UserSignal, UserTurn, DEFAULT_MODEL_SIGNAL_WEIGHT,
};
use std::collections::BTreeMap;

const T0: f64 = 1_000.0;

fn id(value: &str) -> CharacterId {
    CharacterId::new(value).unwrap()
}

fn profile(value: &str, name: &str) -> CharacterProfile {
    CharacterProfile {
        id: id(value),
        display_name: name.to_owned(),
        identity_version: 1,
        baseline_traits: BTreeMap::new(),
    }
}

fn trio() -> SelfAwarenessRuntime {
    let mut runtime = SelfAwarenessRuntime::new();
    for (key, name) in [("kira", "Kira"), ("ren", "Ren"), ("mika", "Mika")] {
        runtime.register(profile(key, name), T0).unwrap();
    }
    runtime
}

fn praise_turn() -> UserTurn {
    UserTurn {
        signals: vec![UserSignal::Praise],
        ..UserTurn::default()
    }
}

fn state_of(runtime: &mut SelfAwarenessRuntime, key: &str, now: f64) -> String {
    runtime.view(&id(key), now).unwrap().emotional_state_json
}

fn create_memory(
    runtime: &mut SelfAwarenessRuntime,
    owner: &CharacterId,
    memory: EmotionalMemory,
    occurred_at: f64,
) -> Result<bool, SelfAwarenessError> {
    runtime.apply_event(&EmotionEvent {
        event_id: format!("memory-create-{}-{}", owner.as_str(), memory.id),
        character_id: owner.as_str().to_owned(),
        occurred_at,
        confidence: 1.0,
        provenance: EventProvenance::System,
        payload: EmotionEventPayload::MemoryCreated { memory },
    })
}

#[test]
fn registration_never_replaces_or_invents_characters() {
    let mut runtime = trio();
    assert_eq!(runtime.len(), 3);
    assert!(runtime.contains(&id("kira")));
    assert_eq!(
        runtime.register(profile("kira", "Impostor"), T0),
        Err(SelfAwarenessError::DuplicateCharacter)
    );
    assert_eq!(runtime.view(&id("kira"), T0).unwrap().display_name, "Kira");
    assert_eq!(
        runtime.register(profile("zed", "Zed"), f64::NAN),
        Err(SelfAwarenessError::InvalidTimestamp)
    );
    assert!(!runtime.contains(&id("zed")));
    assert_eq!(
        runtime.observe_user_turn(&id("zed"), &praise_turn(), T0),
        Err(SelfAwarenessError::UnknownCharacter)
    );
    assert_eq!(
        runtime.view(&id("zed"), T0),
        Err(SelfAwarenessError::UnknownCharacter)
    );
}

#[test]
fn interleaved_characters_never_share_private_state() {
    let mut runtime = trio();
    let ren_before = state_of(&mut runtime, "ren", T0 + 10.0);
    let mika_before = state_of(&mut runtime, "mika", T0 + 10.0);
    let kira = id("kira");

    runtime
        .observe_user_turn(&kira, &praise_turn(), T0 + 10.0)
        .unwrap();
    runtime
        .observe_reply(
            &kira,
            &ReplyObservation {
                emotions: vec!["happy".into()],
                intensity: 60.0,
            },
            T0 + 11.0,
        )
        .unwrap();
    runtime
        .observe_feedback(&kira, FeedbackCategory::LikedSupport, T0 + 12.0)
        .unwrap();
    runtime.record_uncertainty(&kira).unwrap();
    let memory = EmotionalMemory::new(
        kira.clone(),
        "kira-memory-1",
        MemoryKind::Interaction,
        "Shared exam stress",
        16.0,
        T0 as i64,
        None,
    )
    .unwrap();
    create_memory(&mut runtime, &kira, memory.clone(), T0 + 12.0).unwrap();

    assert_ne!(state_of(&mut runtime, "kira", T0 + 12.0), ren_before);
    assert_eq!(state_of(&mut runtime, "ren", T0 + 10.0), ren_before);
    assert_eq!(state_of(&mut runtime, "mika", T0 + 10.0), mika_before);
    assert_eq!(runtime.view(&kira, T0 + 12.0).unwrap().memory_count, 1);
    assert_eq!(runtime.view(&id("ren"), T0 + 12.0).unwrap().memory_count, 0);
    assert!(create_memory(&mut runtime, &id("ren"), memory, T0 + 12.0).is_err());
    assert_eq!(runtime.view(&id("ren"), T0 + 12.0).unwrap().memory_count, 0);
    assert!(runtime
        .recall_memories(&id("mika"), None, T0 as i64, 4)
        .unwrap()
        .is_empty());
}

#[test]
fn aggregate_memory_restore_recall_and_snapshot_are_character_scoped() {
    let mut runtime = trio();
    let kira = id("kira");
    let memory = EmotionalMemory::new(
        kira.clone(),
        "kira-memory-aggregate",
        MemoryKind::Interaction,
        "A difficult exam",
        22.0,
        T0 as i64,
        Some(UserSignal::Stressed),
    )
    .unwrap();
    create_memory(&mut runtime, &kira, memory, T0).unwrap();
    let serialized = runtime.memories_json(&kira, T0 as i64).unwrap();
    assert!(serialized.contains("A difficult exam"));
    assert_eq!(
        runtime
            .recall_memories(&kira, Some("exam"), T0 as i64, 4)
            .unwrap()
            .len(),
        1
    );
    assert!(runtime
        .memories_json(&id("ren"), T0 as i64)
        .unwrap()
        .contains("[]"));
    let aggregate = runtime.aggregate_snapshot_json(&kira, T0 + 1.0).unwrap();
    assert!(aggregate.contains("kira-memory-aggregate"));

    let mut restored = trio();
    restored
        .restore_aggregate_json(&kira, &aggregate, T0 + 1.0)
        .unwrap();
    assert_eq!(
        restored.memories_json(&kira, T0 as i64).unwrap(),
        serialized
    );
    assert_eq!(
        restored
            .recall_memories(&kira, Some("exam"), T0 as i64, 4)
            .unwrap()
            .len(),
        1
    );
}

#[test]
fn typed_memory_events_are_atomic_deduplicated_and_character_scoped() {
    let mut runtime = trio();
    let kira = id("kira");
    let memory = EmotionalMemory::new(
        kira.clone(),
        "typed-memory-1",
        MemoryKind::Interaction,
        "Typed memory event",
        16.0,
        T0 as i64,
        Some(UserSignal::Stressed),
    )
    .unwrap();
    let created = EmotionEvent {
        event_id: "memory-create-1".into(),
        character_id: "kira".into(),
        occurred_at: T0,
        confidence: 1.0,
        provenance: EventProvenance::System,
        payload: EmotionEventPayload::MemoryCreated { memory },
    };
    assert!(runtime.apply_event(&created).unwrap());
    assert!(!runtime.apply_event(&created).unwrap());
    let before = runtime.recall_memories(&kira, None, T0 as i64, 4).unwrap();
    assert_eq!(before.len(), 1);
    assert_eq!(before[0].impact, 16.0);

    let reinforced = EmotionEvent {
        event_id: "memory-reinforce-1".into(),
        character_id: "kira".into(),
        occurred_at: T0 + 1.0,
        confidence: 1.0,
        provenance: EventProvenance::System,
        payload: EmotionEventPayload::MemoryReinforced {
            memory_id: "typed-memory-1".into(),
            impact_delta: 4.0,
        },
    };
    assert!(runtime.apply_event(&reinforced).unwrap());
    let after = runtime
        .recall_memories(&kira, None, T0 as i64 + 1, 4)
        .unwrap();
    assert_eq!(after[0].impact, 20.0);
    assert_eq!(after[0].reinforcements, 1);
    assert!(runtime
        .recall_memories(&id("ren"), None, T0 as i64 + 1, 4)
        .unwrap()
        .is_empty());
}

#[test]
fn aggregate_memory_restore_rejects_cross_character_records_atomically() {
    let mut runtime = trio();
    let kira = id("kira");
    let ren_memory = EmotionalMemory::new(
        id("ren"),
        "ren-memory",
        MemoryKind::Interaction,
        "Private memory",
        10.0,
        T0 as i64,
        None,
    )
    .unwrap();
    let payload = serde_json::to_string(&vec![ren_memory]).unwrap();
    assert!(runtime
        .restore_memories(&kira, &payload, T0 as i64)
        .is_err());
    assert!(runtime
        .memories_json(&kira, T0 as i64)
        .unwrap()
        .contains("[]"));
}

#[test]
fn user_turn_matches_direct_engine_calls_and_defaults_mirror_python() {
    assert_eq!(DEFAULT_MODEL_SIGNAL_WEIGHT, 0.6);
    let mut runtime = SelfAwarenessRuntime::new();
    runtime.register(profile("kira", "Kira"), T0).unwrap();
    let turn = UserTurn {
        signals: vec![UserSignal::Praise, UserSignal::Joke],
        model_signals: vec![UserSignal::Thanks],
        model_weight: 0.6,
    };
    runtime
        .observe_user_turn(&id("kira"), &turn, T0 + 30.0)
        .unwrap();

    let mut engine = EmotionalEngine::new(T0).unwrap();
    engine
        .observe_typed_user_message(&turn.signals, T0 + 30.0)
        .unwrap();
    engine
        .observe_typed_model_signals(&turn.model_signals, T0 + 30.0, 0.6)
        .unwrap();
    let expected = engine.to_state_json().unwrap();
    assert_eq!(state_of(&mut runtime, "kira", T0 + 30.0), expected);
}

#[test]
fn rejected_turns_reply_feedback_and_events_leave_state_unchanged() {
    let mut runtime = trio();
    let kira = id("kira");
    runtime
        .observe_user_turn(&kira, &praise_turn(), T0 + 5.0)
        .unwrap();
    let before = state_of(&mut runtime, "kira", T0 + 5.0);

    let bad_weight = UserTurn {
        signals: vec![UserSignal::Hostile],
        model_signals: vec![UserSignal::Down],
        model_weight: f64::NAN,
    };
    assert!(matches!(
        runtime.observe_user_turn(&kira, &bad_weight, T0 + 6.0),
        Err(SelfAwarenessError::Emotion(_))
    ));
    assert_eq!(state_of(&mut runtime, "kira", T0 + 5.0), before);

    assert!(matches!(
        runtime.observe_user_turn(&kira, &praise_turn(), -1.0),
        Err(SelfAwarenessError::InvalidTimestamp)
    ));
    assert!(matches!(
        runtime.observe_reply(
            &kira,
            &ReplyObservation {
                emotions: vec!["happy".into()],
                intensity: 50.0
            },
            f64::INFINITY
        ),
        Err(SelfAwarenessError::InvalidTimestamp)
    ));
    assert!(matches!(
        runtime.observe_feedback(&kira, FeedbackCategory::DislikedTeasing, f64::NAN),
        Err(SelfAwarenessError::InvalidTimestamp)
    ));
    assert_eq!(state_of(&mut runtime, "kira", T0 + 5.0), before);
}

#[test]
fn view_never_exposes_inferred_or_unknown_capabilities_as_verified() {
    let mut runtime = trio();
    let kira = id("kira");
    let mut model = SelfModel::for_character(kira.clone());
    model
        .record_evidence(
            CapabilityEvidence {
                id: "tool-run-1".into(),
                source: EvidenceSource::ToolResult,
                observed_at: 1_100,
            },
            1_100,
        )
        .unwrap();
    model
        .record_evidence(
            CapabilityEvidence {
                id: "obs-1".into(),
                source: EvidenceSource::DirectObservation,
                observed_at: 1_105,
            },
            1_105,
        )
        .unwrap();
    for (name, confidence, status, ids, verified_at) in [
        (
            "tool_execution",
            0.98,
            EvidenceStatus::Verified,
            vec!["tool-run-1"],
            1_100,
        ),
        (
            "multi_step_planning",
            0.65,
            EvidenceStatus::Inferred,
            vec!["obs-1"],
            0,
        ),
        ("offline_execution", 0.0, EvidenceStatus::Unknown, vec![], 0),
    ] {
        model
            .set_capability(
                CapabilityEstimate {
                    capability: name.into(),
                    confidence,
                    evidence_count: ids.len() as u32,
                    evidence_status: status,
                    evidence_ids: ids.into_iter().map(String::from).collect(),
                    last_verified_at: verified_at,
                },
                1_110.0,
            )
            .unwrap();
    }
    model
        .set_limit(
            CapabilityLimit {
                capability: "network_access".into(),
                description: "Requires an explicit network route".into(),
                confidence: 1.0,
                evidence_status: EvidenceStatus::Verified,
                evidence_ids: vec!["obs-1".into()],
                last_verified_at: 1_105,
            },
            1_110.0,
        )
        .unwrap();

    runtime
        .replace_self_model(&kira, model.clone(), 1_110.0)
        .unwrap();
    let view = runtime.view(&kira, 1_120.0).unwrap();
    assert_eq!(view.verified_capabilities, vec!["tool_execution"]);
    assert_eq!(view.inferred_capabilities, vec!["multi_step_planning"]);
    assert_eq!(view.unknown_capabilities, vec!["offline_execution"]);
    assert_eq!(view.limits, vec!["network_access"]);
    assert!(runtime
        .view(&id("ren"), 1_120.0)
        .unwrap()
        .verified_capabilities
        .is_empty());
    assert_eq!(
        runtime.replace_self_model(&id("ren"), model, 1_120.0),
        Err(SelfAwarenessError::SelfModel(SelfModelError::ScopeMismatch))
    );
}

#[test]
fn snapshot_round_trip_recovers_into_a_fresh_runtime_and_rejects_foreign_scope() {
    let mut runtime = trio();
    let kira = id("kira");
    runtime
        .observe_user_turn(&kira, &praise_turn(), T0 + 20.0)
        .unwrap();
    runtime.record_uncertainty(&kira).unwrap();
    let payload = runtime.snapshot_json(&kira, T0 + 40.0).unwrap();
    let expected = runtime.view(&kira, T0 + 50.0).unwrap();

    let mut recovered = SelfAwarenessRuntime::new();
    recovered
        .restore_snapshot_json(&kira, &payload, T0 + 50.0)
        .unwrap();
    assert_eq!(recovered.len(), 1);
    assert_eq!(recovered.view(&kira, T0 + 50.0).unwrap(), expected);

    let ren_before = state_of(&mut runtime, "ren", T0 + 60.0);
    assert_eq!(
        runtime.restore_snapshot_json(&id("ren"), &payload, T0 + 60.0),
        Err(SelfAwarenessError::AggregateSnapshot(
            AggregateSnapshotError::ScopeMismatch
        ))
    );
    assert_eq!(state_of(&mut runtime, "ren", T0 + 60.0), ren_before);
    // An earlier restore clock is clamped to the progression reference, not rejected.
    assert!(recovered
        .restore_snapshot_json(&kira, &payload, T0 + 1.0)
        .is_ok());
}

#[test]
fn feedback_learning_is_owned_by_facade_and_survives_aggregate_restore() {
    let mut runtime = trio();
    let kira = id("kira");
    let ren = id("ren");

    runtime
        .observe_feedback(&kira, FeedbackCategory::LikedSupport, T0)
        .unwrap();
    runtime
        .observe_feedback(
            &kira,
            FeedbackCategory::LikedSupport,
            T0 + 8.0 * 60.0 * 60.0,
        )
        .unwrap();

    let kira_learning: serde_json::Value =
        serde_json::from_str(&runtime.learning_json(&kira).unwrap()).unwrap();
    let ren_learning: serde_json::Value =
        serde_json::from_str(&runtime.learning_json(&ren).unwrap()).unwrap();
    assert_eq!(kira_learning["revision"]["version"], 1);
    assert_eq!(ren_learning["revision"]["version"], 0);
    assert_ne!(
        kira_learning["profile"]["traits"]["warmth"],
        ren_learning["profile"]["traits"]["warmth"]
    );

    let captured_at = T0 + 8.0 * 60.0 * 60.0 + 1.0;
    let aggregate = runtime.aggregate_snapshot_json(&kira, captured_at).unwrap();
    let mut restored = SelfAwarenessRuntime::new();
    restored
        .restore_aggregate_json(&kira, &aggregate, captured_at)
        .unwrap();
    assert_eq!(
        restored.learning_json(&kira).unwrap(),
        runtime.learning_json(&kira).unwrap()
    );

    let before_rollback = restored.learning_json(&kira).unwrap();
    let restored_version = restored
        .rollback_learning(&kira, 0, captured_at + 1.0)
        .unwrap();
    assert_eq!(restored_version, 2);
    assert_ne!(restored.learning_json(&kira).unwrap(), before_rollback);
    assert!(matches!(
        restored.learning_json(&ren),
        Err(SelfAwarenessError::UnknownCharacter)
    ));
}

#[test]
fn aggregate_restore_rejects_bad_learning_without_mutating_character() {
    let mut runtime = trio();
    let kira = id("kira");
    runtime
        .observe_feedback(&kira, FeedbackCategory::LikedSupport, T0)
        .unwrap();
    let mut aggregate: serde_json::Value =
        serde_json::from_str(&runtime.aggregate_snapshot_json(&kira, T0 + 1.0).unwrap()).unwrap();
    aggregate["learning_json"] = serde_json::json!("{malformed");
    let before = runtime.learning_json(&kira).unwrap();
    assert!(runtime
        .restore_aggregate_json(&kira, &aggregate.to_string(), T0 + 2.0)
        .is_err());
    assert_eq!(runtime.learning_json(&kira).unwrap(), before);
}

#[test]
fn v5_restore_preserves_live_learning_and_rebuilds_learning_in_a_fresh_runtime() {
    let mut runtime = trio();
    let kira = id("kira");
    runtime
        .observe_feedback(&kira, FeedbackCategory::LikedSupport, T0)
        .unwrap();
    runtime
        .observe_feedback(
            &kira,
            FeedbackCategory::LikedSupport,
            T0 + 8.0 * 60.0 * 60.0,
        )
        .unwrap();
    let aggregate: serde_json::Value = serde_json::from_str(
        &runtime
            .snapshot_json(&kira, T0 + 8.0 * 60.0 * 60.0 + 2.0)
            .unwrap(),
    )
    .unwrap();
    let legacy_v3 = aggregate.to_string();
    let learning_before = runtime.learning_json(&kira).unwrap();

    runtime
        .restore_snapshot_json(&kira, &legacy_v3, T0 + 8.0 * 60.0 * 60.0 + 3.0)
        .unwrap();
    assert_eq!(runtime.learning_json(&kira).unwrap(), learning_before);

    let mut rebuilt = SelfAwarenessRuntime::new();
    rebuilt
        .restore_snapshot_json(&kira, &legacy_v3, T0 + 8.0 * 60.0 * 60.0 + 3.0)
        .unwrap();
    let rebuilt_learning: serde_json::Value =
        serde_json::from_str(&rebuilt.learning_json(&kira).unwrap()).unwrap();
    let live_learning: serde_json::Value = serde_json::from_str(&learning_before).unwrap();
    assert_eq!(rebuilt_learning["revision"], live_learning["revision"]);
}

#[test]
fn aggregate_restore_clamps_backward_time_without_regressing_any_domain() {
    let mut runtime = trio();
    let kira = id("kira");
    runtime
        .observe_feedback(&kira, FeedbackCategory::LikedSupport, T0 + 100.0)
        .unwrap();
    let learning_before = runtime.learning_json(&kira).unwrap();
    let emotion_before = state_of(&mut runtime, "kira", T0 + 100.0);
    let payload = runtime.aggregate_snapshot_json(&kira, T0 + 100.0).unwrap();

    // A restore clock behind the progression reference is clamped forward, not rejected.
    runtime
        .restore_aggregate_json(&kira, &payload, T0 + 99.0)
        .unwrap();
    assert_eq!(runtime.learning_json(&kira).unwrap(), learning_before);
    assert_eq!(state_of(&mut runtime, "kira", T0 + 100.0), emotion_before);
}

#[test]
fn canonical_events_are_character_scoped_deduplicated_and_persisted() {
    let mut runtime = trio();
    let event = EmotionEvent {
        event_id: "turn-001".into(),
        character_id: "kira".into(),
        occurred_at: T0 + 1.0,
        confidence: 0.5,
        provenance: EventProvenance::Classifier,
        payload: EmotionEventPayload::UserMessage {
            signals: vec![UserSignal::Praise],
        },
    };
    assert!(runtime.apply_event(&event).unwrap());
    let after_first = state_of(&mut runtime, "kira", T0 + 1.0);
    let projected: serde_json::Value = serde_json::from_str(&after_first).unwrap();
    assert_eq!(projected["emotions"]["proud"], 9.0);
    assert_eq!(projected["emotions"]["happy"], 5.0);
    assert!(!runtime.apply_event(&event).unwrap());
    assert_eq!(state_of(&mut runtime, "kira", T0 + 1.0), after_first);

    let ren_event = EmotionEvent {
        character_id: "ren".into(),
        occurred_at: T0 + 1.0,
        ..event.clone()
    };
    assert!(runtime.apply_event(&ren_event).unwrap());

    let snapshot = runtime.snapshot_json(&id("kira"), T0 + 2.0).unwrap();
    let mut restored = SelfAwarenessRuntime::new();
    restored
        .restore_snapshot_json(&id("kira"), &snapshot, T0 + 2.0)
        .unwrap();
    assert!(!restored.apply_event(&event).unwrap());
}

#[test]
fn canonical_event_rejection_is_atomic_and_does_not_consume_event_id() {
    let mut runtime = trio();
    let mut event = EmotionEvent {
        event_id: "turn-retry".into(),
        character_id: "kira".into(),
        occurred_at: T0 + 1.0,
        confidence: 0.7,
        provenance: EventProvenance::ModelInference,
        payload: EmotionEventPayload::ModelSignals {
            signals: vec![UserSignal::Praise],
            weight: 0.6,
        },
    };
    let before = state_of(&mut runtime, "kira", T0);
    event.occurred_at = -1.0;
    assert!(runtime.apply_event(&event).is_err());
    assert_eq!(state_of(&mut runtime, "kira", T0), before);

    event.occurred_at = T0 + 1.0;
    assert!(runtime.apply_event(&event).unwrap());
    assert!(!runtime.apply_event(&event).unwrap());
}

#[test]
fn canonical_absence_return_initiative_and_reset_events_use_one_boundary() {
    let mut runtime = trio();
    let absence = EmotionEvent {
        event_id: "away-1".into(),
        character_id: "mika".into(),
        occurred_at: T0 + 100.0,
        confidence: 1.0,
        provenance: EventProvenance::System,
        payload: EmotionEventPayload::Absence {
            elapsed_seconds: 80.0,
        },
    };
    assert!(runtime.apply_event(&absence).unwrap());

    let returned = EmotionEvent {
        event_id: "return-1".into(),
        occurred_at: T0 + 100.0 + 21_600.0,
        payload: EmotionEventPayload::Return,
        ..absence.clone()
    };
    assert!(runtime.apply_event(&returned).unwrap());
    let state: serde_json::Value =
        serde_json::from_str(&state_of(&mut runtime, "mika", returned.occurred_at)).unwrap();
    assert_eq!(state["emotions"]["affectionate"], 12.0);
    assert_eq!(state["emotions"]["lonely"], 5.0);
    assert!(state["emotions"].get("nostalgic").is_none());

    let initiative = EmotionEvent {
        event_id: "initiative-1".into(),
        occurred_at: returned.occurred_at + 1.0,
        payload: EmotionEventPayload::Initiative {
            kind: "check_in".into(),
            intensity: 40.0,
            detail: None,
        },
        ..returned.clone()
    };
    assert!(runtime.apply_event(&initiative).unwrap());

    let reset = EmotionEvent {
        event_id: "reset-1".into(),
        occurred_at: initiative.occurred_at + 1.0,
        payload: EmotionEventPayload::Reset,
        ..initiative.clone()
    };
    assert!(runtime.apply_event(&reset).unwrap());
    let reset_state: serde_json::Value =
        serde_json::from_str(&state_of(&mut runtime, "mika", reset.occurred_at)).unwrap();
    assert!(reset_state["emotions"].as_object().unwrap().is_empty());
    assert!(!runtime.apply_event(&absence).unwrap());
}

#[test]
fn emotion_momentum_decays_and_hysteresis_prevents_near_tie_flapping() {
    let mut runtime = trio();
    let praise = EmotionEvent {
        event_id: "momentum-praise".into(),
        character_id: "kira".into(),
        occurred_at: T0 + 1.0,
        confidence: 0.5,
        provenance: EventProvenance::Classifier,
        payload: EmotionEventPayload::UserMessage {
            signals: vec![UserSignal::Praise],
        },
    };
    assert!(runtime.apply_event(&praise).unwrap());
    let first: serde_json::Value =
        serde_json::from_str(&state_of(&mut runtime, "kira", T0 + 1.0)).unwrap();
    assert_eq!(first["active_emotion"], "proud");
    assert!(first["emotion_momentum"]["proud"].as_f64().unwrap() > 0.0);

    let down = EmotionEvent {
        event_id: "momentum-down-1".into(),
        occurred_at: T0 + 2.0,
        confidence: 0.5,
        payload: EmotionEventPayload::UserMessage {
            signals: vec![UserSignal::Down],
        },
        ..praise.clone()
    };
    assert!(runtime.apply_event(&down).unwrap());
    let near_tie: serde_json::Value =
        serde_json::from_str(&state_of(&mut runtime, "kira", T0 + 2.0)).unwrap();
    assert_eq!(near_tie["active_emotion"], "proud");

    let stronger_down = EmotionEvent {
        event_id: "momentum-down-2".into(),
        occurred_at: T0 + 3.0,
        confidence: 1.0,
        ..down
    };
    assert!(runtime.apply_event(&stronger_down).unwrap());
    let switched: serde_json::Value =
        serde_json::from_str(&state_of(&mut runtime, "kira", T0 + 3.0)).unwrap();
    assert_eq!(switched["active_emotion"], "affectionate");
    assert!(switched["emotion_momentum"]["sad"].as_f64().unwrap() > 0.0);

    let before_decay = switched["emotion_momentum"]["sad"].as_f64().unwrap();
    let after: serde_json::Value =
        serde_json::from_str(&state_of(&mut runtime, "kira", T0 + 1_323.0)).unwrap();
    assert!(after["emotion_momentum"]["sad"].as_f64().unwrap() < before_decay);
}

#[test]
fn initiative_effects_are_scaled_by_each_characters_approved_profile_traits() {
    let mut runtime = SelfAwarenessRuntime::new();
    let mut warm = profile("kira", "Kira");
    warm.baseline_traits.insert("warmth".into(), 0.9);
    let mut reserved = profile("ren", "Ren");
    reserved.baseline_traits.insert("warmth".into(), 0.1);
    runtime.register(warm, T0).unwrap();
    runtime.register(reserved, T0).unwrap();

    let event = EmotionEvent {
        event_id: "initiative-check-in".into(),
        character_id: "kira".into(),
        occurred_at: T0 + 1.0,
        confidence: 1.0,
        provenance: EventProvenance::System,
        payload: EmotionEventPayload::Initiative {
            kind: "check_in".into(),
            intensity: 100.0,
            detail: None,
        },
    };
    let encoded = serde_json::to_value(&event).unwrap();
    assert_eq!(encoded["payload"]["kind"], "initiative");
    assert_eq!(encoded["payload"]["initiative_kind"], "check_in");
    assert!(runtime.apply_event(&event).unwrap());
    let ren_event = EmotionEvent {
        character_id: "ren".into(),
        ..event
    };
    assert!(runtime.apply_event(&ren_event).unwrap());

    let kira: serde_json::Value =
        serde_json::from_str(&state_of(&mut runtime, "kira", T0 + 1.0)).unwrap();
    let ren: serde_json::Value =
        serde_json::from_str(&state_of(&mut runtime, "ren", T0 + 1.0)).unwrap();
    assert!(
        kira["emotions"]["affectionate"].as_f64().unwrap()
            > ren["emotions"]["affectionate"].as_f64().unwrap()
    );
    assert!(
        kira["behaviors"]["gentle"].as_f64().unwrap()
            > ren["behaviors"]["gentle"].as_f64().unwrap()
    );
}

#[test]
fn unsupported_initiative_kinds_are_rejected_before_character_mutation() {
    let mut runtime = trio();
    let before = state_of(&mut runtime, "kira", T0);
    let event = EmotionEvent {
        event_id: "initiative-unsupported".into(),
        character_id: "kira".into(),
        occurred_at: T0 + 1.0,
        confidence: 1.0,
        provenance: EventProvenance::System,
        payload: EmotionEventPayload::Initiative {
            kind: "invented_behavior".into(),
            intensity: 90.0,
            detail: None,
        },
    };
    assert!(runtime.apply_event(&event).is_err());
    assert_eq!(state_of(&mut runtime, "kira", T0), before);
}

#[test]
fn zero_strength_checkin_records_initiative_metadata_without_emotion_impulses() {
    let mut runtime = trio();
    let before: serde_json::Value =
        serde_json::from_str(&state_of(&mut runtime, "kira", T0 + 1.0)).unwrap();
    let event = EmotionEvent {
        event_id: "checkin-meta-1".into(),
        character_id: "kira".into(),
        occurred_at: T0 + 1.0,
        confidence: 1.0,
        provenance: EventProvenance::System,
        payload: EmotionEventPayload::Initiative {
            kind: "check_in".into(),
            intensity: 0.0,
            detail: Some("exam-memory".into()),
        },
    };
    assert!(runtime.apply_event(&event).unwrap());
    let after: serde_json::Value =
        serde_json::from_str(&state_of(&mut runtime, "kira", T0 + 1.0)).unwrap();
    assert_eq!(after["emotions"], before["emotions"]);
    assert_eq!(after["behaviors"], before["behaviors"]);
    assert_eq!(
        after["recent_events"].as_array().unwrap().last().unwrap()["name"],
        "proactive_check_in"
    );
    assert_eq!(
        after["recent_events"].as_array().unwrap().last().unwrap()["detail"],
        "exam-memory"
    );
}
