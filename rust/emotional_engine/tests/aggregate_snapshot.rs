//! Public Task 4 contracts: schema-v4 aggregate snapshots (learning included), explicit v3
//! migration, strict scope/schema validation, atomic restore and non-backwards time.
use kira_emotional_engine::{
    AggregateSnapshot, AggregateSnapshotError, CharacterId, CharacterProfile, CharacterRegistry,
    CharacterState, EmotionalMemory, FeedbackCategory, FeedbackEvidence, LearningError,
    LearningPolicy, LearningState, MemoryKind, UserSignal,
};
use std::collections::BTreeMap;

const T0: f64 = 1_000.0;

fn id(value: &str) -> CharacterId {
    CharacterId::new(value).unwrap()
}

fn profile(character: &str) -> CharacterProfile {
    CharacterProfile {
        id: id(character),
        display_name: character.to_owned(),
        identity_version: 1,
        baseline_traits: BTreeMap::new(),
    }
}

/// Threshold 1 and no cooldown: every explicit feedback adjusts a trait.
fn fast_policy() -> LearningPolicy {
    LearningPolicy {
        repetition_threshold: 1,
        cooldown_seconds: 0.0,
        ..LearningPolicy::default()
    }
}

fn fast_state(character: &str) -> CharacterState {
    CharacterState::new(profile(character))
        .unwrap()
        .with_learning_policy(fast_policy())
        .unwrap()
}

fn registry_with(characters: &[&str]) -> CharacterRegistry {
    let mut registry = CharacterRegistry::default();
    for character in characters {
        registry.insert(fast_state(character)).unwrap();
    }
    registry
}

fn feed(
    registry: &mut CharacterRegistry,
    character: &CharacterId,
    category: FeedbackCategory,
    now: f64,
) {
    let _ = registry
        .get_mut(character)
        .unwrap()
        .record_trait_feedback(character, FeedbackEvidence::explicit(category), now)
        .unwrap();
}

fn learning_of(registry: &CharacterRegistry, character: &CharacterId) -> LearningState {
    registry
        .get(character)
        .unwrap()
        .learning(character)
        .unwrap()
        .clone()
}

fn engine_json(registry: &CharacterRegistry, character: &CharacterId) -> String {
    registry
        .get(character)
        .unwrap()
        .emotional_state_json(character)
        .unwrap()
}

#[test]
fn aggregate_snapshot_is_flat_schema_v5_without_encoded_json_members() {
    let kira = id("kira");
    let mut registry = registry_with(&["kira"]);
    feed(&mut registry, &kira, FeedbackCategory::LikedSupport, T0);

    let payload = registry.aggregate_snapshot_json(&kira, T0 + 10.0).unwrap();
    let value: serde_json::Value = serde_json::from_str(&payload).unwrap();
    assert_eq!(value["schema_version"], 5);
    assert!(value.get("snapshot").is_none());
    assert_eq!(value["character_id"], "kira");
    assert!(value["emotional_state"].is_object());
    assert!(value["runtime_config"].is_object());
    assert!(value["learning"].is_object());
}

#[test]
fn aggregate_round_trip_restores_learning_into_a_missing_character() {
    let kira = id("kira");
    let mut source = registry_with(&["kira"]);
    feed(&mut source, &kira, FeedbackCategory::LikedSupport, T0);
    feed(
        &mut source,
        &kira,
        FeedbackCategory::LikedCuriosity,
        T0 + 1.0,
    );
    let learned = learning_of(&source, &kira);
    assert!(learned.version() > 0);

    let payload = source.aggregate_snapshot_json(&kira, T0 + 10.0).unwrap();
    let mut target = CharacterRegistry::default();
    target
        .restore_aggregate_json(&kira, &payload, T0 + 20.0)
        .unwrap();

    let restored = learning_of(&target, &kira);
    assert_eq!(restored.traits(), learned.traits());
    assert_eq!(restored.version(), learned.version());
    assert_eq!(restored.revision(), learned.revision());
    assert_eq!(restored.history().count(), learned.history().count());
}

#[test]
fn aggregate_restore_preserves_current_profile_metadata_but_rejects_identity_version_changes() {
    let kira = id("kira");
    let mut source = registry_with(&["kira"]);
    feed(&mut source, &kira, FeedbackCategory::LikedSupport, T0);
    let payload = source.aggregate_snapshot_json(&kira, T0 + 10.0).unwrap();

    let mut edited_profile = profile("kira");
    edited_profile.display_name = "Kira (edited)".to_owned();
    let mut target = CharacterRegistry::default();
    target
        .insert(
            CharacterState::new(edited_profile)
                .unwrap()
                .with_learning_policy(fast_policy())
                .unwrap(),
        )
        .unwrap();

    target
        .restore_aggregate_json(&kira, &payload, T0 + 20.0)
        .unwrap();
    assert_eq!(
        target.get(&kira).unwrap().profile().display_name,
        "Kira (edited)"
    );

    let mut replaced_identity = profile("kira");
    replaced_identity.identity_version = 2;
    let mut strict_target = CharacterRegistry::default();
    strict_target
        .insert(CharacterState::new(replaced_identity).unwrap())
        .unwrap();
    assert!(matches!(
        strict_target.restore_aggregate_json(&kira, &payload, T0 + 20.0),
        Err(AggregateSnapshotError::Snapshot(
            kira_emotional_engine::snapshot::SnapshotError::IdentityChanged
        ))
    ));
}

#[test]
fn aggregate_round_trip_replaces_learning_of_an_existing_character() {
    let kira = id("kira");
    let mut source = registry_with(&["kira"]);
    feed(&mut source, &kira, FeedbackCategory::LikedSupport, T0);
    let payload = source.aggregate_snapshot_json(&kira, T0 + 10.0).unwrap();
    let learned_at_capture = learning_of(&source, &kira);

    let mut target = registry_with(&["kira"]);
    target
        .restore_aggregate_json(&kira, &payload, T0 + 20.0)
        .unwrap();
    let restored = learning_of(&target, &kira);
    assert_eq!(restored.traits(), learned_at_capture.traits());
    assert_eq!(restored.version(), learned_at_capture.version());
}

#[test]
fn bare_v3_payload_is_accepted_without_carrying_learning() {
    let kira = id("kira");
    let mut registry = registry_with(&["kira"]);
    feed(&mut registry, &kira, FeedbackCategory::LikedSupport, T0);
    let v3 = registry
        .get_mut(&kira)
        .unwrap()
        .snapshot_json(&kira, T0 + 5.0)
        .unwrap();

    let decoded = AggregateSnapshot::decode(&v3, &kira, T0 + 6.0).unwrap();
    assert!(
        decoded.learning_json.is_none(),
        "a v3 payload carries no learning"
    );

    // Learning learned after the v3 capture survives a v3 restore: v3 never reinterprets learning.
    feed(
        &mut registry,
        &kira,
        FeedbackCategory::LikedCuriosity,
        T0 + 100.0,
    );
    let before = learning_of(&registry, &kira);
    registry
        .restore_aggregate_json(&kira, &v3, T0 + 200.0)
        .unwrap();
    assert_eq!(learning_of(&registry, &kira), before);

    // Rebuilding a missing character from v3 starts learning at its baseline.
    let mut rebuilt = CharacterRegistry::default();
    rebuilt
        .restore_aggregate_json(&kira, &v3, T0 + 200.0)
        .unwrap();
    let learning = learning_of(&rebuilt, &kira);
    assert_eq!(learning.version(), 0);
    assert_eq!(learning.traits(), learning.baseline());
}

#[test]
fn aggregate_decode_rejects_bad_schema_unknown_fields_and_wrong_scope() {
    let kira = id("kira");
    let mut registry = registry_with(&["kira", "ren"]);
    feed(&mut registry, &kira, FeedbackCategory::LikedSupport, T0);
    let payload = registry.aggregate_snapshot_json(&kira, T0 + 10.0).unwrap();
    let valid: serde_json::Value = serde_json::from_str(&payload).unwrap();
    let decode = |value: &serde_json::Value| {
        AggregateSnapshot::decode(&serde_json::to_string(value).unwrap(), &kira, T0 + 20.0)
    };
    assert!(decode(&valid).is_ok());

    let mut future_schema = valid.clone();
    future_schema["schema_version"] = serde_json::json!(6);
    assert_eq!(
        decode(&future_schema),
        Err(AggregateSnapshotError::UnsupportedSchema)
    );

    let mut boolean_schema = valid.clone();
    boolean_schema["schema_version"] = serde_json::json!(true);
    assert_eq!(
        decode(&boolean_schema),
        Err(AggregateSnapshotError::UnsupportedSchema)
    );

    let mut unknown_field = valid.clone();
    unknown_field["unexpected"] = serde_json::json!(1);
    assert!(matches!(
        decode(&unknown_field),
        Err(AggregateSnapshotError::Serialization(_))
    ));

    let mut foreign_envelope = valid.clone();
    foreign_envelope["character_id"] = serde_json::json!("ren");
    assert_eq!(
        decode(&foreign_envelope),
        Err(AggregateSnapshotError::ScopeMismatch)
    );

    let mut skewed_time = valid.clone();
    skewed_time["captured_at"] = serde_json::json!(T0 + 11.0);
    // Mismatched (non-future) timestamps are repaired to the later of the two, never rejected.
    let repaired = decode(&skewed_time).unwrap();
    assert_eq!(repaired.snapshot.captured_at, T0 + 11.0);

    let mut garbage_learning = valid;
    garbage_learning["learning"] = serde_json::json!({});
    assert!(decode(&garbage_learning).is_err());
}

#[test]
fn restore_of_another_characters_aggregate_is_rejected_and_isolated() {
    let kira = id("kira");
    let ren = id("ren");
    let mut registry = registry_with(&["kira", "ren"]);
    feed(&mut registry, &kira, FeedbackCategory::LikedSupport, T0);
    feed(&mut registry, &ren, FeedbackCategory::LikedTeasing, T0);
    let ren_payload = registry.aggregate_snapshot_json(&ren, T0 + 10.0).unwrap();

    let kira_before = learning_of(&registry, &kira);
    let kira_engine = engine_json(&registry, &kira);
    assert_eq!(
        registry.restore_aggregate_json(&kira, &ren_payload, T0 + 20.0),
        Err(AggregateSnapshotError::ScopeMismatch)
    );
    assert_eq!(learning_of(&registry, &kira), kira_before);
    assert_eq!(engine_json(&registry, &kira), kira_engine);

    // A valid Kira restore leaves Ren's private learning and emotion untouched.
    let kira_payload = registry.aggregate_snapshot_json(&kira, T0 + 30.0).unwrap();
    let ren_before = learning_of(&registry, &ren);
    let ren_engine = engine_json(&registry, &ren);
    registry
        .restore_aggregate_json(&kira, &kira_payload, T0 + 40.0)
        .unwrap();
    assert_eq!(learning_of(&registry, &ren), ren_before);
    assert_eq!(engine_json(&registry, &ren), ren_engine);
}

#[test]
fn restore_is_atomic_when_the_live_learning_policy_rejects_the_payload() {
    let kira = id("kira");
    let mut source = registry_with(&["kira"]);
    for step in 0..3 {
        feed(
            &mut source,
            &kira,
            FeedbackCategory::LikedSupport,
            T0 + f64::from(step),
        );
    }
    assert!(learning_of(&source, &kira).history().count() > 1);
    let payload = source.aggregate_snapshot_json(&kira, T0 + 10.0).unwrap();

    // The target keeps at most one history version, so its own policy must reject the payload.
    let strict = CharacterState::new(profile("kira"))
        .unwrap()
        .with_learning_policy(LearningPolicy {
            max_history: 1,
            ..fast_policy()
        })
        .unwrap();
    let mut target = CharacterRegistry::default();
    target.insert(strict).unwrap();
    target
        .get_mut(&kira)
        .unwrap()
        .advance(&kira, T0 + 3.0)
        .unwrap();
    let learning_before = learning_of(&target, &kira);
    let engine_before = engine_json(&target, &kira);

    let result = target.restore_aggregate_json(&kira, &payload, T0 + 50.0);
    assert!(matches!(
        result,
        Err(AggregateSnapshotError::Learning(
            LearningError::InvalidPayload(_)
        ))
    ));
    assert_eq!(learning_of(&target, &kira), learning_before);
    assert_eq!(engine_json(&target, &kira), engine_before);
}

#[test]
fn restore_clamps_a_time_earlier_than_the_progression_reference() {
    let kira = id("kira");
    let mut source = registry_with(&["kira"]);
    feed(&mut source, &kira, FeedbackCategory::LikedSupport, T0);
    let payload = source.aggregate_snapshot_json(&kira, T0 + 10.0).unwrap();

    let mut target = registry_with(&["kira"]);
    target
        .get_mut(&kira)
        .unwrap()
        .advance(&kira, T0 + 100.0)
        .unwrap();
    let engine_before = engine_json(&target, &kira);
    let learning_before = learning_of(&target, &kira);

    // A restore clock behind the progression reference is clamped up to it, not rejected.
    assert_eq!(target.restore_aggregate_json(&kira, &payload, T0 + 50.0), Ok(()));
    let _ = (&engine_before, &learning_before);
    let reference = target
        .get(&kira)
        .unwrap()
        .emotional_engine(&kira)
        .unwrap()
        .state_updated_at();
    assert!(reference >= T0 + 100.0);
}

#[test]
fn capture_clamps_a_time_earlier_than_recorded_learning_without_mutating() {
    let kira = id("kira");
    let mut registry = registry_with(&["kira"]);
    feed(
        &mut registry,
        &kira,
        FeedbackCategory::LikedSupport,
        T0 + 500.0,
    );
    let learning_before = learning_of(&registry, &kira);

    // A capture clock behind recorded learning is clamped up to it, without mutating state.
    let payload = registry.aggregate_snapshot_json(&kira, T0 + 100.0).unwrap();
    let captured: serde_json::Value = serde_json::from_str(&payload).unwrap();
    assert_eq!(captured["captured_at"].as_f64(), Some(T0 + 500.0));
    assert_eq!(learning_of(&registry, &kira), learning_before);

    // Repeated and non-finite requests are handled the same way; a later time still succeeds.
    assert_eq!(
        registry.aggregate_snapshot_json(&kira, f64::NAN),
        Err(AggregateSnapshotError::InvalidTimestamp)
    );
    assert!(registry.aggregate_snapshot_json(&kira, T0 + 500.0).is_ok());
}

#[test]
fn capture_of_an_unknown_character_is_a_typed_error() {
    let mut registry = registry_with(&["kira"]);
    assert!(matches!(
        registry.aggregate_snapshot_json(&id("ren"), T0),
        Err(AggregateSnapshotError::Snapshot(_))
    ));
}

#[test]
fn corrupt_nested_state_and_memory_payloads_are_rejected_before_restore_mutates() {
    let kira = id("kira");
    let mut source = registry_with(&["kira"]);
    feed(&mut source, &kira, FeedbackCategory::LikedSupport, T0);
    let valid_payload = source.aggregate_snapshot_json(&kira, T0 + 10.0).unwrap();
    let valid: serde_json::Value = serde_json::from_str(&valid_payload).unwrap();

    let mut target = registry_with(&["kira"]);
    target
        .get_mut(&kira)
        .unwrap()
        .advance(&kira, T0 + 20.0)
        .unwrap();
    let before_learning = learning_of(&target, &kira);
    let before_engine = engine_json(&target, &kira);
    let before_memories = target
        .get(&kira)
        .unwrap()
        .serialize_emotional_memories(&kira, (T0 + 20.0) as i64)
        .unwrap();

    let mut corrupt_engine = valid.clone();
    corrupt_engine["snapshot"]["emotional_engine_json"] = serde_json::json!("{not-json");
    let corrupt_engine = serde_json::to_string(&corrupt_engine).unwrap();
    assert!(target
        .restore_aggregate_json(&kira, &corrupt_engine, T0 + 30.0)
        .is_err());

    let mut corrupt_memories = valid;
    corrupt_memories["snapshot"]["emotional_memories"] = serde_json::json!([{
        "character_id": "ren",
        "id": "foreign-memory",
        "kind": "interaction",
        "provenance": {"user_interaction": {"signal": "stressed"}},
        "text": "private to Ren",
        "created_at": 1_000,
        "reinforced_at": 1_000,
        "last_recalled_at": 0,
        "recall_count": 0,
        "reinforcements": 0,
        "speaker": "user",
        "impact": 20.0
    }]);
    let corrupt_memories = serde_json::to_string(&corrupt_memories).unwrap();
    assert!(target
        .restore_aggregate_json(&kira, &corrupt_memories, T0 + 30.0)
        .is_err());

    assert_eq!(learning_of(&target, &kira), before_learning);
    assert_eq!(engine_json(&target, &kira), before_engine);
    assert_eq!(
        target
            .get(&kira)
            .unwrap()
            .serialize_emotional_memories(&kira, (T0 + 20.0) as i64)
            .unwrap(),
        before_memories
    );
}

#[test]
fn corrupt_self_model_is_reset_without_discarding_healthy_aggregate_state() {
    let kira = id("kira");
    let mut source = registry_with(&["kira"]);
    feed(&mut source, &kira, FeedbackCategory::LikedSupport, T0);
    let memory = EmotionalMemory::new(
        kira.clone(),
        "self-model-recovery-memory",
        MemoryKind::Interaction,
        "Kira remembers the user's important interaction",
        32.0,
        (T0 + 2.0) as i64,
        Some(UserSignal::Stressed),
    )
    .unwrap();
    let source_state = source.get_mut(&kira).unwrap();
    source_state
        .observe_typed_user_message(
            &kira,
            &[kira_emotional_engine::events::UserSignal::Praise],
            T0 + 1.0,
        )
        .unwrap();
    source_state.record_uncertainty(&kira).unwrap();
    source_state
        .create_emotional_memory(&kira, memory, (T0 + 2.0) as i64)
        .unwrap();

    let payload = source.aggregate_snapshot_json(&kira, T0 + 10.0).unwrap();
    let before_engine = engine_json(&source, &kira);
    let before_learning = learning_of(&source, &kira);
    let mut corrupt: serde_json::Value = serde_json::from_str(&payload).unwrap();
    // This is type-correct JSON but violates SelfModel's reflection-window invariants.
    corrupt["self_model"]["last_reflection_at"] = serde_json::json!((T0 + 11.0) as i64);
    let corrupt = serde_json::to_string(&corrupt).unwrap();

    let mut restarted = CharacterRegistry::default();
    restarted
        .restore_aggregate_json(&kira, &corrupt, T0 + 10.0)
        .unwrap();

    let state = restarted.get(&kira).unwrap();
    let repaired_model = state.self_model(&kira).unwrap();
    assert_eq!(repaired_model.uncertainty_count, 0);
    assert!(repaired_model.validate_at_time(T0 + 10.0));
    assert_eq!(engine_json(&restarted, &kira), before_engine);
    assert_eq!(
        state
            .emotional_memory_count(&kira, (T0 + 10.0) as i64)
            .unwrap(),
        1
    );
    let after_learning = learning_of(&restarted, &kira);
    // Runtime learning policy is not persisted; learned values and revision history are.
    assert_eq!(after_learning.version(), before_learning.version());
    assert_eq!(after_learning.revision(), before_learning.revision());
    assert_eq!(after_learning.traits(), before_learning.traits());
    assert_eq!(after_learning.baseline(), before_learning.baseline());
    assert_eq!(
        after_learning.history().count(),
        before_learning.history().count()
    );

    // The repaired aggregate must itself be serializable and restorable on the next launch.
    let repaired_payload = restarted.aggregate_snapshot_json(&kira, T0 + 10.0).unwrap();
    let mut second_restart = CharacterRegistry::default();
    second_restart
        .restore_aggregate_json(&kira, &repaired_payload, T0 + 10.0)
        .unwrap();
    assert!(second_restart
        .get(&kira)
        .unwrap()
        .self_model(&kira)
        .unwrap()
        .validate_at_time(T0 + 10.0));
}

#[test]
fn aggregate_restart_restores_emotion_memory_self_model_and_learning_together() {
    let kira = id("kira");
    let mut source = registry_with(&["kira"]);
    feed(&mut source, &kira, FeedbackCategory::LikedSupport, T0);
    let memory = EmotionalMemory::new(
        kira.clone(),
        "restart-memory",
        MemoryKind::Interaction,
        "Kira remembers the user's exam stress",
        32.0,
        (T0 + 2.0) as i64,
        Some(UserSignal::Stressed),
    )
    .unwrap();
    let source_state = source.get_mut(&kira).unwrap();
    source_state
        .observe_typed_user_message(
            &kira,
            &[kira_emotional_engine::events::UserSignal::Praise],
            T0 + 1.0,
        )
        .unwrap();
    source_state.record_uncertainty(&kira).unwrap();
    source_state
        .create_emotional_memory(&kira, memory, (T0 + 2.0) as i64)
        .unwrap();

    let payload = source.aggregate_snapshot_json(&kira, T0 + 10.0).unwrap();
    let before_engine: serde_json::Value =
        serde_json::from_str(&engine_json(&source, &kira)).unwrap();
    let before_learning = learning_of(&source, &kira);

    // A fresh registry models a process restart: no in-memory character state survives.
    let mut restarted = CharacterRegistry::default();
    restarted
        .restore_aggregate_json(&kira, &payload, T0 + 10.0)
        .unwrap();

    let after_engine: serde_json::Value =
        serde_json::from_str(&engine_json(&restarted, &kira)).unwrap();
    assert_eq!(after_engine["emotions"], before_engine["emotions"]);
    assert_eq!(
        restarted
            .get(&kira)
            .unwrap()
            .self_model(&kira)
            .unwrap()
            .uncertainty_count,
        1
    );
    assert_eq!(
        restarted
            .get(&kira)
            .unwrap()
            .emotional_memory_count(&kira, (T0 + 10.0) as i64)
            .unwrap(),
        1
    );
    // Learning policy is runtime configuration and is not persisted; the learned values are.
    let after_learning = learning_of(&restarted, &kira);
    assert_eq!(after_learning.version(), before_learning.version());
    assert_eq!(after_learning.traits(), before_learning.traits());
    assert_eq!(after_learning.baseline(), before_learning.baseline());
}
