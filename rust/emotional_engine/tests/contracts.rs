use kira_emotional_engine::{
    CapabilityEstimate, CapabilityEvidence, CapabilityLimit, CharacterId, CharacterProfile,
    CharacterRegistry, CharacterSnapshot, CharacterState, EmotionalEngine, EmotionalMemory,
    EvidenceSource, EvidenceStatus, MemoryCreateOutcome, MemoryError, MemoryKind, MemoryProvenance,
    ReflectionHint, SelfModel, SelfModelError, SnapshotError, UserSignal,
};
use std::collections::BTreeMap;

fn profile(id: &str, name: &str) -> CharacterProfile {
    CharacterProfile {
        id: CharacterId::new(id).unwrap(),
        display_name: name.to_owned(),
        identity_version: 1,
        baseline_traits: BTreeMap::new(),
    }
}

#[test]
fn public_registry_rejects_duplicate_character_identity_without_replacing_state() {
    let kira_id = CharacterId::new("kira").unwrap();
    let mut registry = CharacterRegistry::default();
    let original = CharacterState::new(profile("kira", "AOne")).unwrap();
    registry.insert(original).unwrap();

    let replacement = CharacterState::new(profile("kira", "Different profile")).unwrap();
    assert_eq!(
        registry.insert(replacement),
        Err(SnapshotError::DuplicateCharacter)
    );
    assert_eq!(
        registry.get(&kira_id).unwrap().profile().display_name,
        "AOne"
    );
}

#[test]
fn registry_keeps_character_state_isolated() {
    let mut registry = CharacterRegistry::default();
    registry
        .insert(CharacterState::new(profile("kira", "AOne")).unwrap())
        .unwrap();
    registry
        .insert(CharacterState::new(profile("mika", "Mika")).unwrap())
        .unwrap();

    let kira_id = CharacterId::new("kira").unwrap();
    for _ in 0..3 {
        registry
            .get_mut(&kira_id)
            .unwrap()
            .record_uncertainty(&kira_id)
            .unwrap();
    }

    let mika_id = CharacterId::new("mika").unwrap();
    assert_eq!(
        registry
            .get(&mika_id)
            .unwrap()
            .self_model(&mika_id)
            .unwrap()
            .uncertainty_count,
        0
    );
}

#[test]
fn reflection_hint_must_have_provenance_and_short_lifetime() {
    let hint = ReflectionHint {
        text: "Verify a tool result before claiming completion".to_owned(),
        evidence_ids: vec!["tool-event-42".to_owned()],
        created_at: 100,
        expires_at: 200,
    };
    assert!(hint.validate(150));
    assert!(!hint.validate(201));
}

#[test]
fn public_emotional_memory_api_enforces_character_scope_and_round_trips() {
    let kira_id = CharacterId::new("kira").unwrap();
    let ren_id = CharacterId::new("ren").unwrap();
    let mut kira = CharacterState::new(profile("kira", "AOne")).unwrap();
    let mut restored_kira = CharacterState::new(profile("kira", "AOne")).unwrap();
    let mut ren = CharacterState::new(profile("ren", "Ren")).unwrap();

    let memory = EmotionalMemory::new(
        kira_id.clone(),
        "kira-exam-1",
        MemoryKind::Interaction,
        "The user was stressed about an exam",
        16.0,
        1_000,
        Some(UserSignal::Stressed),
    )
    .unwrap();
    assert_eq!(
        memory.provenance,
        MemoryProvenance::UserInteraction {
            signal: Some(UserSignal::Stressed)
        }
    );
    assert_eq!(
        kira.create_emotional_memory(&kira_id, memory.clone(), 1_000)
            .unwrap(),
        MemoryCreateOutcome::Created
    );
    assert_eq!(kira.emotional_memory_count(&kira_id, 1_000).unwrap(), 1);
    assert_eq!(
        kira.recall_emotional_memories(&kira_id, Some("exam"), 1_001, 4)
            .unwrap()
            .len(),
        1
    );

    let payload = kira.serialize_emotional_memories(&kira_id, 1_001).unwrap();
    restored_kira
        .restore_emotional_memories(&kira_id, &payload, 1_001)
        .unwrap();
    assert_eq!(
        restored_kira
            .emotional_memory_count(&kira_id, 1_001)
            .unwrap(),
        1
    );

    assert_eq!(
        kira.emotional_memory_count(&ren_id, 1_001),
        Err(MemoryError::ScopeMismatch)
    );
    assert_eq!(
        ren.create_emotional_memory(&ren_id, memory, 1_001),
        Err(MemoryError::ScopeMismatch)
    );
    assert_eq!(
        ren.restore_emotional_memories(&ren_id, &payload, 1_001),
        Err(MemoryError::ScopeMismatch)
    );
    assert_eq!(ren.emotional_memory_count(&ren_id, 1_001).unwrap(), 0);
}

#[test]
fn public_identity_contract_rejects_noncanonical_ids() {
    for payload in [
        r#""kira/path""#,
        r#""../kira""#,
        r#""""#,
        r#""aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa""#,
    ] {
        assert!(serde_json::from_str::<CharacterId>(payload).is_err());
    }
    let id = serde_json::from_str::<CharacterId>(r#""mika""#).unwrap();
    assert_eq!(id.as_str(), "mika");
    let profile_id = CharacterId::new("custom_character_01").unwrap();
    assert_eq!(profile_id.as_str(), "custom_character_01");
}

#[test]
fn public_profile_contract_validates_deserialization_and_runtime_construction() {
    let invalid_payloads = [
        r#"{"id":"kira","display_name":" ","identity_version":1,"baseline_traits":{}}"#,
        r#"{"id":"kira","display_name":"AOne","identity_version":0,"baseline_traits":{}}"#,
        r#"{"id":"kira","display_name":"AOne","identity_version":1,"baseline_traits":{"warmth":1.01}}"#,
        r#"{"id":"kira","display_name":"AOne","identity_version":1,"baseline_traits":{},"unknown":"field"}"#,
    ];
    for payload in invalid_payloads {
        assert!(serde_json::from_str::<CharacterProfile>(payload).is_err());
    }

    let invalid_profile = CharacterProfile {
        id: CharacterId::new("kira").unwrap(),
        display_name: "AOne".to_owned(),
        identity_version: 1,
        baseline_traits: BTreeMap::from([("warmth".to_owned(), f64::NAN)]),
    };
    assert!(CharacterState::new(invalid_profile).is_err());
}

#[test]
fn public_profile_contract_round_trips_valid_identity() {
    let original = profile("ren", "Ren");
    let payload = serde_json::to_string(&original).unwrap();
    let restored = serde_json::from_str::<CharacterProfile>(&payload).unwrap();
    assert_eq!(restored, original);
}

#[test]
fn character_state_exposes_identity_read_only_for_registry_key_stability() {
    let kira_id = CharacterId::new("kira").unwrap();
    let state = CharacterState::new(profile("kira", "AOne")).unwrap();

    assert_eq!(state.profile().id, kira_id);

    let mut registry = CharacterRegistry::default();
    registry.insert(state).unwrap();
    assert!(registry.get(&kira_id).is_some());
    assert_eq!(
        registry.get(&kira_id).unwrap().profile().display_name,
        "AOne"
    );
}

#[test]
fn public_emotional_engine_access_requires_matching_character_scope() {
    let kira_id = CharacterId::new("kira").unwrap();
    let ren_id = CharacterId::new("ren").unwrap();
    let mut kira = CharacterState::new(profile("kira", "AOne")).unwrap();

    assert!(kira.emotional_engine(&ren_id).is_err());
    assert!(kira.emotional_engine_mut(&ren_id).is_err());

    kira.observe_typed_user_message(
        &kira_id,
        &[kira_emotional_engine::events::UserSignal::Praise],
        100.0,
    )
    .unwrap();
    assert!(kira
        .emotional_state_json(&kira_id)
        .unwrap()
        .contains("\"praise\""));
}

#[test]
fn character_snapshot_round_trips_full_state_and_keeps_registry_scopes_isolated() {
    let kira_id = CharacterId::new("kira").unwrap();
    let ren_id = CharacterId::new("ren").unwrap();
    let mika_id = CharacterId::new("mika").unwrap();
    let mut kira = CharacterState::new(profile("kira", "AOne")).unwrap();
    let mut ren = CharacterState::new(profile("ren", "Ren")).unwrap();
    let mut mika = CharacterState::new(profile("mika", "Mika")).unwrap();

    for _ in 0..4 {
        kira.record_uncertainty(&kira_id).unwrap();
    }
    kira.observe_typed_user_message(
        &kira_id,
        &[kira_emotional_engine::events::UserSignal::Praise],
        100.0,
    )
    .unwrap();
    let memory = EmotionalMemory::new(
        kira_id.clone(),
        "snapshot-memory-1",
        MemoryKind::Interaction,
        "The user shared an important achievement",
        22.0,
        150,
        Some(UserSignal::Achievement),
    )
    .unwrap();
    kira.create_emotional_memory(&kira_id, memory, 150).unwrap();

    let payload = kira.snapshot_json(&kira_id, 200.0).unwrap();
    for _ in 0..9 {
        ren.record_uncertainty(&ren_id).unwrap();
    }
    for _ in 0..12 {
        mika.record_uncertainty(&mika_id).unwrap();
    }
    let mut registry = CharacterRegistry::default();
    registry.insert(ren).unwrap();
    registry.insert(mika).unwrap();
    registry
        .restore_snapshot_json(&kira_id, &payload, 300.0)
        .unwrap();

    let restored_kira = registry.get(&kira_id).unwrap();
    assert_eq!(
        restored_kira
            .self_model(&kira_id)
            .unwrap()
            .uncertainty_count,
        4
    );
    assert_eq!(restored_kira.schema_version(), 1);
    assert_eq!(
        restored_kira.emotional_memory_count(&kira_id, 300).unwrap(),
        1
    );
    assert!(restored_kira
        .emotional_state_json(&kira_id)
        .unwrap()
        .contains("\"praise\""));
    assert_eq!(
        registry
            .get(&ren_id)
            .unwrap()
            .self_model(&ren_id)
            .unwrap()
            .uncertainty_count,
        9
    );
    assert_eq!(
        registry
            .get(&mika_id)
            .unwrap()
            .self_model(&mika_id)
            .unwrap()
            .uncertainty_count,
        12
    );

    let wrong_scope = payload.replace("\"character_id\":\"kira\"", "\"character_id\":\"ren\"");
    assert!(registry
        .restore_snapshot_json(&kira_id, &wrong_scope, 300.0)
        .is_err());
    let mut future_snapshot: serde_json::Value = serde_json::from_str(&payload).unwrap();
    future_snapshot["captured_at"] = serde_json::json!(500.25);
    let future_capture = serde_json::to_string(&future_snapshot).unwrap();
    // A future capture time is repaired (clamped to now), not rejected.
    assert!(registry
        .restore_snapshot_json(&kira_id, &future_capture, 300.75)
        .is_ok());

    let before = registry
        .get(&kira_id)
        .unwrap()
        .self_model(&kira_id)
        .unwrap()
        .uncertainty_count;
    let mut corrupted: serde_json::Value = serde_json::from_str(&payload).unwrap();
    corrupted["emotional_engine_json"] = serde_json::Value::String("{}".to_string());
    let corrupted = serde_json::to_string(&corrupted).unwrap();
    assert!(registry
        .restore_snapshot_json(&kira_id, &corrupted, 300.0)
        .is_err());
    assert_eq!(
        registry
            .get(&kira_id)
            .unwrap()
            .self_model(&kira_id)
            .unwrap()
            .uncertainty_count,
        before
    );
}

#[test]
fn character_state_progression_rejects_wrong_scope_and_backwards_time() {
    let kira_id = CharacterId::new("kira").unwrap();
    let ren_id = CharacterId::new("ren").unwrap();
    let mut kira = CharacterState::new(profile("kira", "AOne")).unwrap();

    assert!(kira.advance(&ren_id, 100.0).is_err());
    kira.advance(&kira_id, 100.0).unwrap();
    assert!(kira.advance(&kira_id, 99.0).is_err());
    assert!(kira.advance(&kira_id, -1.0).is_err());
}

#[test]
fn character_snapshot_preserves_validated_runtime_policy_on_new_registry_restore() {
    let kira_id = CharacterId::new("kira").unwrap();
    let default_engine = EmotionalEngine::new(0.0).unwrap();
    let state_json = default_engine.to_state_json().unwrap();
    let mut policy: serde_json::Value =
        serde_json::from_str(&default_engine.to_runtime_config_json().unwrap()).unwrap();
    policy["emotion_half_life_s"] = serde_json::json!(900.0);
    policy["behavior_half_life_s"] = serde_json::json!(1800.0);
    let policy_json = serde_json::to_string(&policy).unwrap();
    let configured_engine =
        EmotionalEngine::from_snapshot_parts(&state_json, &policy_json, 0.0).unwrap();
    let expected_policy = configured_engine.to_runtime_config_json().unwrap();
    let mut state =
        CharacterState::new_with_engine(profile("kira", "AOne"), configured_engine).unwrap();

    let snapshot = state.snapshot_json(&kira_id, 100.0).unwrap();
    let mut registry = CharacterRegistry::default();
    registry
        .restore_snapshot_json(&kira_id, &snapshot, 200.0)
        .unwrap();

    let restored = registry.get(&kira_id).unwrap();
    assert_eq!(
        restored
            .emotional_engine(&kira_id)
            .unwrap()
            .to_runtime_config_json()
            .unwrap(),
        expected_policy
    );
}

#[test]
fn character_snapshot_rejects_invalid_or_unknown_runtime_policy_fields() {
    let kira_id = CharacterId::new("kira").unwrap();
    let mut state = CharacterState::new(profile("kira", "AOne")).unwrap();
    let payload = state.snapshot_json(&kira_id, 100.0).unwrap();
    let mut snapshot: serde_json::Value = serde_json::from_str(&payload).unwrap();

    snapshot["runtime_config_json"] =
        serde_json::Value::String("{\"emotion_half_life_s\":0}".to_string());
    let invalid_value = serde_json::to_string(&snapshot).unwrap();
    assert!(CharacterSnapshot::from_json(&invalid_value, &kira_id, 200.0).is_err());

    snapshot["runtime_config_json"] = serde_json::Value::String("{\"unexpected\":1}".to_string());
    let unknown_field = serde_json::to_string(&snapshot).unwrap();
    assert!(CharacterSnapshot::from_json(&unknown_field, &kira_id, 200.0).is_err());
}

#[test]
fn character_snapshot_never_trusts_future_self_model_evidence_and_reflection() {
    let kira_id = CharacterId::new("kira").unwrap();
    let mut state = CharacterState::new(profile("kira", "AOne")).unwrap();
    let payload = state.snapshot_json(&kira_id, 100.5).unwrap();
    let mut future_evidence: serde_json::Value = serde_json::from_str(&payload).unwrap();
    future_evidence["self_model"]["evidence"] = serde_json::json!([{
        "id": "future-tool-result",
        "source": "tool_result",
        "observed_at": 101
    }]);
    future_evidence["self_model"]["capabilities"] = serde_json::json!([{
        "capability":"tool_verification","confidence":0.9,"evidence_count":1,
        "evidence_status":"verified","evidence_ids":["future-tool-result"],"last_verified_at":101
    }]);
    // Future evidence is repaired (clamped or reset), never kept in the future.
    let repaired = CharacterSnapshot::from_json(
        &serde_json::to_string(&future_evidence).unwrap(),
        &kira_id,
        100.5,
    )
    .unwrap();
    assert!(repaired.self_model.evidence.iter().all(|e| e.observed_at <= 100));

    let mut future_hint: serde_json::Value = serde_json::from_str(&payload).unwrap();
    future_hint["self_model"]["active_hint"] = serde_json::json!({
        "text": "Check the latest tool result",
        "evidence_ids": ["event-2"],
        "created_at": 101,
        "expires_at": 200
    });
    let repaired = CharacterSnapshot::from_json(
        &serde_json::to_string(&future_hint).unwrap(),
        &kira_id,
        100.5,
    )
    .unwrap();
    assert!(repaired
        .self_model
        .active_hint
        .as_ref()
        .map_or(true, |hint| hint.created_at <= 100));
}

#[test]
fn rejected_backwards_progression_does_not_expire_self_model_state() {
    let kira_id = CharacterId::new("kira").unwrap();
    let mut state = CharacterState::new(profile("kira", "AOne")).unwrap();
    state.advance(&kira_id, 100.0).unwrap();
    let mut model = state.self_model(&kira_id).unwrap().clone();
    model
        .record_evidence(
            CapabilityEvidence {
                id: "event-3".to_owned(),
                source: EvidenceSource::ToolResult,
                observed_at: 50,
            },
            100,
        )
        .unwrap();
    model.active_hint = Some(ReflectionHint {
        text: "Retain this until a valid progression is accepted".to_owned(),
        evidence_ids: vec!["event-3".to_owned()],
        created_at: 50,
        expires_at: 200,
    });
    state.replace_self_model(&kira_id, model, 100.0).unwrap();

    assert!(state.advance(&kira_id, 90.0).is_err());
    assert!(state.self_model(&kira_id).unwrap().active_hint.is_some());
}

#[test]
fn character_snapshot_preserves_subsecond_time_across_new_registry_restore() {
    let kira_id = CharacterId::new("kira").unwrap();
    let mut state = CharacterState::new(profile("kira", "AOne")).unwrap();
    let payload = state.snapshot_json(&kira_id, 100.25).unwrap();
    let snapshot: serde_json::Value = serde_json::from_str(&payload).unwrap();
    assert_eq!(snapshot["captured_at"], serde_json::json!(100.25));

    let mut registry = CharacterRegistry::default();
    registry
        .restore_snapshot_json(&kira_id, &payload, 100.75)
        .unwrap();
    let restored = registry.get(&kira_id).unwrap();
    assert_eq!(restored.schema_version(), 1);
    let engine_state: serde_json::Value =
        serde_json::from_str(&restored.emotional_state_json(&kira_id).unwrap()).unwrap();
    assert_eq!(engine_state["updated_at"], serde_json::json!(100.75));
}

#[test]
fn failed_restore_preserves_all_existing_character_state_atomically() {
    let kira_id = CharacterId::new("kira").unwrap();
    let mut state = CharacterState::new(profile("kira", "AOne")).unwrap();

    state.advance(&kira_id, 100.0).unwrap();
    for _ in 0..4 {
        state.record_uncertainty(&kira_id).unwrap();
    }
    state
        .observe_typed_user_message(
            &kira_id,
            &[kira_emotional_engine::events::UserSignal::Praise],
            100.0,
        )
        .unwrap();
    let memory = EmotionalMemory::new(
        kira_id.clone(),
        "atomic-restore-memory",
        MemoryKind::Interaction,
        "Preserve this memory if restore fails",
        18.0,
        100,
        Some(UserSignal::Achievement),
    )
    .unwrap();
    state
        .create_emotional_memory(&kira_id, memory, 100)
        .unwrap();

    let mut invalid_engine_snapshot: serde_json::Value =
        serde_json::from_str(&state.snapshot_json(&kira_id, 100.0).unwrap()).unwrap();
    invalid_engine_snapshot["emotional_engine_json"] =
        serde_json::Value::String("not-json".to_owned());
    let invalid_engine_snapshot = serde_json::to_string(&invalid_engine_snapshot).unwrap();

    // Advance and mutate the live aggregate after the checkpoint. A rejected restore
    // must not roll back or partially replace any of these newer values.
    state.advance(&kira_id, 110.0).unwrap();
    for _ in 0..9 {
        state.record_uncertainty(&kira_id).unwrap();
    }
    state
        .observe_typed_user_message(
            &kira_id,
            &[kira_emotional_engine::events::UserSignal::Thanks],
            110.0,
        )
        .unwrap();
    let before_engine = state.emotional_state_json(&kira_id).unwrap();
    let before_self_model = serde_json::to_string(state.self_model(&kira_id).unwrap()).unwrap();
    let before_memories = state.serialize_emotional_memories(&kira_id, 110).unwrap();

    let invalid_snapshot: CharacterSnapshot =
        serde_json::from_str(&invalid_engine_snapshot).unwrap();
    assert!(state
        .restore_snapshot(&kira_id, invalid_snapshot, 120.0)
        .is_err());
    assert_eq!(state.emotional_state_json(&kira_id).unwrap(), before_engine);
    assert_eq!(
        serde_json::to_string(state.self_model(&kira_id).unwrap()).unwrap(),
        before_self_model
    );
    assert_eq!(
        state.serialize_emotional_memories(&kira_id, 110).unwrap(),
        before_memories
    );

    let mut changed_identity: serde_json::Value =
        serde_json::from_str(&state.snapshot_json(&kira_id, 120.0).unwrap()).unwrap();
    // Display name is mutable metadata; the stable identity is the id plus identity_version.
    changed_identity["profile"]["identity_version"] = serde_json::json!(
        changed_identity["profile"]["identity_version"].as_u64().unwrap_or(1) + 7
    );
    let changed_identity = serde_json::to_string(&changed_identity).unwrap();
    let before_identity_rejection = state.emotional_state_json(&kira_id).unwrap();
    let changed_identity =
        CharacterSnapshot::from_json(&changed_identity, &kira_id, 130.0).unwrap();
    assert!(state
        .restore_snapshot(&kira_id, changed_identity, 130.0)
        .is_err());
    assert_eq!(
        state.emotional_state_json(&kira_id).unwrap(),
        before_identity_rejection
    );
    assert_eq!(state.profile().display_name, "AOne");
}

#[test]
fn character_snapshot_repairs_engine_state_older_than_capture_time() {
    let kira_id = CharacterId::new("kira").unwrap();
    let mut state = CharacterState::new(profile("kira", "AOne")).unwrap();
    let payload = state.snapshot_json(&kira_id, 100.25).unwrap();
    let mut snapshot: serde_json::Value = serde_json::from_str(&payload).unwrap();
    let engine_json = snapshot["emotional_engine_json"].as_str().unwrap();
    let mut engine_state: serde_json::Value = serde_json::from_str(engine_json).unwrap();
    engine_state["updated_at"] = serde_json::json!(99.75);
    snapshot["emotional_engine_json"] =
        serde_json::Value::String(serde_json::to_string(&engine_state).unwrap());
    let inconsistent = serde_json::to_string(&snapshot).unwrap();

    let repaired = CharacterSnapshot::from_json(&inconsistent, &kira_id, 100.75).unwrap();
    assert!(repaired.captured_at >= 100.25);
}

#[test]
fn public_self_model_requires_character_scope_and_provenance_for_verified_capabilities() {
    let kira_id = CharacterId::new("kira").unwrap();
    let ren_id = CharacterId::new("ren").unwrap();
    let mut model = SelfModel::for_character(kira_id.clone());

    model
        .record_evidence(
            CapabilityEvidence {
                id: "tool-run-1".to_owned(),
                source: EvidenceSource::ToolResult,
                observed_at: 100,
            },
            100,
        )
        .unwrap();
    model
        .record_evidence(
            CapabilityEvidence {
                id: "runtime-observation-1".to_owned(),
                source: EvidenceSource::DirectObservation,
                observed_at: 105,
            },
            105,
        )
        .unwrap();

    model
        .set_capability(
            CapabilityEstimate {
                capability: "tool_execution".to_owned(),
                confidence: 0.98,
                evidence_count: 1,
                evidence_status: EvidenceStatus::Verified,
                evidence_ids: vec!["tool-run-1".to_owned()],
                last_verified_at: 100,
            },
            110.0,
        )
        .unwrap();
    model
        .set_capability(
            CapabilityEstimate {
                capability: "multi_step_planning".to_owned(),
                confidence: 0.65,
                evidence_count: 1,
                evidence_status: EvidenceStatus::Inferred,
                evidence_ids: vec!["runtime-observation-1".to_owned()],
                last_verified_at: 0,
            },
            110.0,
        )
        .unwrap();
    model
        .set_capability(
            CapabilityEstimate {
                capability: "offline_execution".to_owned(),
                confidence: 0.0,
                evidence_count: 0,
                evidence_status: EvidenceStatus::Unknown,
                evidence_ids: vec![],
                last_verified_at: 0,
            },
            110.0,
        )
        .unwrap();

    model
        .set_limit(
            CapabilityLimit {
                capability: "network_access".to_owned(),
                description: "Requires an explicitly available network route".to_owned(),
                confidence: 1.0,
                evidence_status: EvidenceStatus::Verified,
                evidence_ids: vec!["runtime-observation-1".to_owned()],
                last_verified_at: 105,
            },
            110.0,
        )
        .unwrap();

    assert!(model.validate_for(&kira_id, 110.0));
    assert!(!model.validate_for(&ren_id, 110.0));
    assert_eq!(
        model.capability_status("tool_execution", 120.0),
        Some(EvidenceStatus::Verified)
    );
    assert_eq!(
        model.capability_status("multi_step_planning", 120.0),
        Some(EvidenceStatus::Inferred)
    );
    assert_eq!(
        model.capability_status("offline_execution", 120.0),
        Some(EvidenceStatus::Unknown)
    );
    assert!(!model.is_capability_verified("multi_step_planning", 120.0));
    assert!(!model.is_capability_verified("offline_execution", 120.0));

    let mut kira = CharacterState::new(profile("kira", "AOne")).unwrap();
    kira.replace_self_model(&kira_id, model, 120.0).unwrap();
    let snapshot = kira.snapshot_json(&kira_id, 120.0).unwrap();
    let mut restored = CharacterState::new(profile("kira", "AOne")).unwrap();
    restored
        .restore_snapshot_json(&kira_id, &snapshot, 130.0)
        .unwrap();
    assert_eq!(restored.self_model(&kira_id).unwrap().capabilities.len(), 3);
    assert_eq!(restored.self_model(&kira_id).unwrap().limits.len(), 1);
    assert!(restored
        .self_model(&kira_id)
        .unwrap()
        .is_capability_verified("tool_execution", 130.0));
}

#[test]
fn public_self_model_rejects_cross_character_reuse_and_unlinked_verified_evidence() {
    let kira_id = CharacterId::new("kira").unwrap();
    let ren_id = CharacterId::new("ren").unwrap();
    let mut model = SelfModel::for_character(kira_id.clone());
    model
        .record_evidence(
            CapabilityEvidence {
                id: "proof-1".to_owned(),
                source: EvidenceSource::DirectObservation,
                observed_at: 20,
            },
            20,
        )
        .unwrap();
    assert_eq!(
        model.record_evidence(
            CapabilityEvidence {
                id: "proof-1".to_owned(),
                source: EvidenceSource::DirectObservation,
                observed_at: 20,
            },
            20
        ),
        Err(SelfModelError::DuplicateEvidence)
    );
    assert_eq!(
        model.record_evidence(
            CapabilityEvidence {
                id: "future-proof".to_owned(),
                source: EvidenceSource::ToolResult,
                observed_at: 21,
            },
            20
        ),
        Err(SelfModelError::InvalidEvidence)
    );
    model
        .set_capability(
            CapabilityEstimate {
                capability: "voice_output".to_owned(),
                confidence: 0.9,
                evidence_count: 1,
                evidence_status: EvidenceStatus::Verified,
                evidence_ids: vec!["proof-1".to_owned()],
                last_verified_at: 20,
            },
            20.0,
        )
        .unwrap();

    let mut ren = CharacterState::new(profile("ren", "Ren")).unwrap();
    assert_eq!(
        ren.replace_self_model(&ren_id, model, 30.0),
        Err(SelfModelError::ScopeMismatch)
    );
    assert!(ren.self_model(&kira_id).is_err());
    assert!(ren.advance(&ren_id, 30.0).is_ok());
    assert!(ren.self_model(&ren_id).unwrap().capabilities.is_empty());

    let mut invalid = SelfModel::for_character(kira_id.clone());
    let missing_evidence = CapabilityEstimate {
        capability: "file_access".to_owned(),
        confidence: 0.95,
        evidence_count: 1,
        evidence_status: EvidenceStatus::Verified,
        evidence_ids: vec!["missing-proof".to_owned()],
        last_verified_at: 10,
    };
    assert_eq!(
        invalid.set_capability(missing_evidence.clone(), 20.0),
        Err(SelfModelError::InvalidCapability)
    );
    invalid.evidence = vec![CapabilityEvidence {
        id: "actual-proof".to_owned(),
        source: EvidenceSource::ToolResult,
        observed_at: 10,
    }];
    invalid.capabilities = vec![missing_evidence];
    assert!(!invalid.validate_at_time(20.0));
    assert_eq!(
        invalid.capability_status("file_access", 20.0),
        Some(EvidenceStatus::Unknown)
    );
    assert!(!invalid.is_capability_verified("file_access", 20.0));
}

#[test]
fn legacy_self_model_without_evidence_is_downgraded_and_bound_on_restore() {
    let kira_id = CharacterId::new("kira").unwrap();
    let legacy = r#"{
        "capabilities":[{
            "capability":"tool_execution",
            "confidence":0.99,
            "evidence_count":3,
            "evidence_status":"verified",
            "last_verified_at":100
        }],
        "active_hint":null,
        "uncertainty_count":0,
        "verified_corrections":0
    }"#;
    let mut model: SelfModel = serde_json::from_str(legacy).unwrap();
    assert!(model.bind_to(&kira_id));
    assert!(model.validate_at_time(120.0));
    assert_eq!(
        model.capability_status("tool_execution", 120.0),
        Some(EvidenceStatus::Unknown)
    );
    assert!(!model.is_capability_verified("tool_execution", 130.0));
    assert!(!model.bind_to(&CharacterId::new("ren").unwrap()));
}

#[test]
fn identity_baseline_traits_remain_separate_from_mutable_capability_estimates() {
    let mut traits = BTreeMap::new();
    traits.insert("warmth".to_owned(), 0.72);
    let character_profile = CharacterProfile {
        id: CharacterId::new("mika").unwrap(),
        display_name: "Mika".to_owned(),
        identity_version: 2,
        baseline_traits: traits,
    };
    let mut state = CharacterState::new(character_profile).unwrap();
    let mut model = SelfModel::for_character(CharacterId::new("mika").unwrap());
    model
        .set_capability(
            CapabilityEstimate {
                capability: "voice_output".to_owned(),
                confidence: 0.0,
                evidence_count: 0,
                evidence_status: EvidenceStatus::Unknown,
                evidence_ids: vec![],
                last_verified_at: 0,
            },
            10.0,
        )
        .unwrap();
    let mika_id = CharacterId::new("mika").unwrap();
    state.replace_self_model(&mika_id, model, 10.0).unwrap();
    assert_eq!(state.profile().baseline_traits.get("warmth"), Some(&0.72));
    assert_eq!(
        state.self_model(&mika_id).unwrap().capabilities[0].evidence_status,
        EvidenceStatus::Unknown
    );
}

#[test]
fn reflection_public_contract_requires_owned_evidence_and_blocks_recursion() {
    let kira_id = CharacterId::new("kira").unwrap();
    let mut kira = CharacterState::new(profile("kira", "AOne")).unwrap();
    let hint = ReflectionHint {
        text: "Verify tool outcomes before reporting completion".into(),
        evidence_ids: vec!["tool-result-1".into()],
        created_at: 100,
        expires_at: 700,
    };

    assert_eq!(
        kira.publish_reflection(&kira_id, hint.clone(), 100),
        Err(SelfModelError::InvalidEvidence)
    );
    assert!(kira.self_model(&kira_id).unwrap().active_hint.is_none());

    kira.record_evidence(
        &kira_id,
        CapabilityEvidence {
            id: "tool-result-1".into(),
            source: EvidenceSource::ToolResult,
            observed_at: 100,
        },
        100,
    )
    .unwrap();
    kira.publish_reflection(&kira_id, hint, 100).unwrap();
    assert!(kira.self_model(&kira_id).unwrap().active_hint.is_some());

    let repeated = ReflectionHint {
        text: "Repeat the same reflection".into(),
        evidence_ids: vec!["tool-result-1".into()],
        created_at: 400,
        expires_at: 900,
    };
    assert_eq!(
        kira.publish_reflection(&kira_id, repeated, 400),
        Err(SelfModelError::RecursiveReflection)
    );
    assert_eq!(
        kira.self_model(&kira_id).unwrap().reflection_window_count,
        1
    );
}

#[test]
fn reflection_daily_budget_and_cooldown_are_enforced_without_partial_mutation() {
    let kira_id = CharacterId::new("kira").unwrap();
    let mut kira = CharacterState::new(profile("kira", "AOne")).unwrap();
    for index in 0..13 {
        kira.record_evidence(
            &kira_id,
            CapabilityEvidence {
                id: format!("evidence-{index}"),
                source: EvidenceSource::DirectObservation,
                observed_at: 100,
            },
            100,
        )
        .unwrap();
    }

    for index in 0..12 {
        let now = 100 + index * 300;
        let hint = ReflectionHint {
            text: format!("Bounded reflection number {index}"),
            evidence_ids: vec![format!("evidence-{index}")],
            created_at: now,
            expires_at: now + 600,
        };
        kira.publish_reflection(&kira_id, hint, now).unwrap();
    }

    let before = kira.self_model(&kira_id).unwrap().clone();
    let final_hint = ReflectionHint {
        text: "This must exceed the daily budget".into(),
        evidence_ids: vec!["evidence-12".into()],
        created_at: 3_700,
        expires_at: 4_300,
    };
    assert_eq!(
        kira.publish_reflection(&kira_id, final_hint, 3_700),
        Err(SelfModelError::RateLimited)
    );
    let after = kira.self_model(&kira_id).unwrap();
    assert_eq!(
        after.reflection_window_count,
        before.reflection_window_count
    );
    assert_eq!(after.last_reflection_at, before.last_reflection_at);
}

#[test]
fn verified_corrections_require_existing_evidence_and_character_scope() {
    let kira_id = CharacterId::new("kira").unwrap();
    let ren_id = CharacterId::new("ren").unwrap();
    let mut kira = CharacterState::new(profile("kira", "AOne")).unwrap();
    assert_eq!(
        kira.record_verified_correction(&kira_id, &["missing".to_owned()], 100),
        Err(SelfModelError::InvalidEvidence)
    );
    kira.record_evidence(
        &kira_id,
        CapabilityEvidence {
            id: "confirmed-correction".into(),
            source: EvidenceSource::UserConfirmation,
            observed_at: 100,
        },
        100,
    )
    .unwrap();
    assert_eq!(
        kira.record_verified_correction(&kira_id, &["confirmed-correction".to_owned()], 101)
            .unwrap(),
        1
    );
    assert_eq!(
        kira.record_verified_correction(&ren_id, &["confirmed-correction".to_owned()], 101),
        Err(SelfModelError::ScopeMismatch)
    );
}

#[test]
fn reflection_rate_limits_and_evidence_survive_snapshot_restore() {
    let kira_id = CharacterId::new("kira").unwrap();
    let mut kira = CharacterState::new(profile("kira", "AOne")).unwrap();
    kira.record_evidence(
        &kira_id,
        CapabilityEvidence {
            id: "snapshot-evidence".into(),
            source: EvidenceSource::ToolResult,
            observed_at: 100,
        },
        100,
    )
    .unwrap();
    kira.record_error(&kira_id, &["snapshot-evidence".to_owned()], 100)
        .unwrap();
    kira.record_uncertainty(&kira_id).unwrap();
    kira.publish_reflection(
        &kira_id,
        ReflectionHint {
            text: "Keep tool claims evidence-based".into(),
            evidence_ids: vec!["snapshot-evidence".into()],
            created_at: 100,
            expires_at: 500,
        },
        100,
    )
    .unwrap();

    let payload = kira.snapshot_json(&kira_id, 200.0).unwrap();
    let restored = CharacterSnapshot::from_json(&payload, &kira_id, 300.0).unwrap();
    let restored_state = CharacterState::from_snapshot(&kira_id, restored, 300.0).unwrap();
    let model = restored_state.self_model(&kira_id).unwrap();
    assert_eq!(model.error_count, 1);
    assert_eq!(model.uncertainty_count, 1);
    assert_eq!(model.last_reflection_at, 100);
    assert_eq!(model.reflection_window_count, 1);
    assert_eq!(
        model.last_reflection_evidence_ids,
        vec!["snapshot-evidence"]
    );
    assert!(model.active_hint.is_some());
}

#[test]
fn reflection_history_blocks_non_consecutive_recursion_and_expires_at_boundary() {
    let kira_id = CharacterId::new("kira").unwrap();
    let mut kira = CharacterState::new(profile("kira", "AOne")).unwrap();
    for id in ["evidence-a", "evidence-b"] {
        kira.record_evidence(
            &kira_id,
            CapabilityEvidence {
                id: id.into(),
                source: EvidenceSource::ToolResult,
                observed_at: 100,
            },
            100,
        )
        .unwrap();
    }
    let publish = |id: &str, now: i64| ReflectionHint {
        text: format!("Reflection from {id}"),
        evidence_ids: vec![id.to_owned()],
        created_at: now,
        expires_at: now + 600,
    };
    kira.publish_reflection(&kira_id, publish("evidence-a", 100), 100)
        .unwrap();
    kira.publish_reflection(&kira_id, publish("evidence-b", 400), 400)
        .unwrap();
    assert_eq!(
        kira.publish_reflection(&kira_id, publish("evidence-a", 700), 700),
        Err(SelfModelError::RecursiveReflection)
    );

    kira.advance(&kira_id, 1_000.0).unwrap();
    let model = kira.self_model(&kira_id).unwrap();
    assert!(model.active_hint.is_none());
    assert_eq!(model.reflection_window_count, 2);
}

#[test]
fn error_and_uncertainty_observations_are_scoped_and_evidence_safe() {
    let kira_id = CharacterId::new("kira").unwrap();
    let ren_id = CharacterId::new("ren").unwrap();
    let mut kira = CharacterState::new(profile("kira", "AOne")).unwrap();
    let ren = CharacterState::new(profile("ren", "Ren")).unwrap();

    assert_eq!(
        kira.record_error(&kira_id, &["missing-event".to_owned()], 100),
        Err(SelfModelError::InvalidEvidence)
    );
    kira.record_evidence(
        &kira_id,
        CapabilityEvidence {
            id: "failed-tool-call".into(),
            source: EvidenceSource::ToolResult,
            observed_at: 100,
        },
        100,
    )
    .unwrap();
    assert_eq!(
        kira.record_error(&kira_id, &["failed-tool-call".to_owned()], 101)
            .unwrap(),
        1
    );
    assert_eq!(kira.record_uncertainty(&kira_id).unwrap(), 1);
    assert_eq!(
        kira.record_error(&ren_id, &["failed-tool-call".to_owned()], 101),
        Err(SelfModelError::ScopeMismatch)
    );
    assert_eq!(ren.self_model(&ren_id).unwrap().error_count, 0);
    assert_eq!(kira.self_model(&kira_id).unwrap().error_count, 1);
    assert_eq!(kira.self_model(&kira_id).unwrap().uncertainty_count, 1);
}

#[test]
fn legacy_snapshot_drops_reflection_hints_without_matching_evidence() {
    let kira_id = CharacterId::new("kira").unwrap();
    let mut kira = CharacterState::new(profile("kira", "AOne")).unwrap();
    let payload = kira.snapshot_json(&kira_id, 100.0).unwrap();
    let mut legacy: serde_json::Value = serde_json::from_str(&payload).unwrap();
    legacy["self_model"]["active_hint"] = serde_json::json!({
        "text": "Legacy hint without a retained evidence record",
        "evidence_ids": ["missing-legacy-evidence"],
        "created_at": 50,
        "expires_at": 200
    });
    let legacy_payload = serde_json::to_string(&legacy).unwrap();

    let snapshot = CharacterSnapshot::from_json(&legacy_payload, &kira_id, 100.0).unwrap();
    let restored = CharacterState::from_snapshot(&kira_id, snapshot, 100.0).unwrap();
    let model = restored.self_model(&kira_id).unwrap();
    assert!(model.active_hint.is_none());
    assert_eq!(model.reflection_window_count, 0);
    assert_eq!(model.error_count, 0);
}

#[test]
fn verified_and_inferred_self_model_claims_require_positive_confidence() {
    let kira_id = CharacterId::new("kira").unwrap();
    let mut model = SelfModel::for_character(kira_id);

    for (id, observed_at) in [
        ("verified-estimate-proof", 10),
        ("inferred-estimate-proof", 11),
        ("verified-limit-proof", 12),
        ("inferred-limit-proof", 13),
    ] {
        model
            .record_evidence(
                CapabilityEvidence {
                    id: id.to_owned(),
                    source: EvidenceSource::DirectObservation,
                    observed_at,
                },
                20,
            )
            .unwrap();
    }

    let verified_estimate = CapabilityEstimate {
        capability: "verified_zero_confidence".to_owned(),
        confidence: 0.0,
        evidence_count: 1,
        evidence_status: EvidenceStatus::Verified,
        evidence_ids: vec!["verified-estimate-proof".to_owned()],
        last_verified_at: 10,
    };
    assert!(!verified_estimate.validate_at_time(20.0));
    assert_eq!(
        model.set_capability(verified_estimate, 20.0),
        Err(SelfModelError::InvalidCapability)
    );

    let inferred_estimate = CapabilityEstimate {
        capability: "inferred_zero_confidence".to_owned(),
        confidence: 0.0,
        evidence_count: 1,
        evidence_status: EvidenceStatus::Inferred,
        evidence_ids: vec!["inferred-estimate-proof".to_owned()],
        last_verified_at: 0,
    };
    assert!(!inferred_estimate.validate_at_time(20.0));
    assert_eq!(
        model.set_capability(inferred_estimate, 20.0),
        Err(SelfModelError::InvalidCapability)
    );

    let verified_limit = CapabilityLimit {
        capability: "network".to_owned(),
        description: "Zero-confidence verified network limit".to_owned(),
        confidence: 0.0,
        evidence_status: EvidenceStatus::Verified,
        evidence_ids: vec!["verified-limit-proof".to_owned()],
        last_verified_at: 12,
    };
    assert!(!verified_limit.validate_at_time(20.0));
    assert_eq!(
        model.set_limit(verified_limit, 20.0),
        Err(SelfModelError::InvalidLimit)
    );

    let inferred_limit = CapabilityLimit {
        capability: "filesystem".to_owned(),
        description: "Zero-confidence inferred filesystem limit".to_owned(),
        confidence: 0.0,
        evidence_status: EvidenceStatus::Inferred,
        evidence_ids: vec!["inferred-limit-proof".to_owned()],
        last_verified_at: 0,
    };
    assert!(!inferred_limit.validate_at_time(20.0));
    assert_eq!(
        model.set_limit(inferred_limit, 20.0),
        Err(SelfModelError::InvalidLimit)
    );

    model
        .set_capability(
            CapabilityEstimate {
                capability: "unknown_capability".to_owned(),
                confidence: 0.0,
                evidence_count: 0,
                evidence_status: EvidenceStatus::Unknown,
                evidence_ids: vec![],
                last_verified_at: 0,
            },
            20.0,
        )
        .unwrap();
}

#[test]
fn character_progression_expires_reflection_at_the_exact_boundary() {
    let kira_id = CharacterId::new("kira").unwrap();
    let mut state = CharacterState::new(profile("kira", "AOne")).unwrap();
    state
        .record_evidence(
            &kira_id,
            CapabilityEvidence {
                id: "exact-expiry-proof".to_owned(),
                source: EvidenceSource::ToolResult,
                observed_at: 100,
            },
            100,
        )
        .unwrap();

    let mut model = state.self_model(&kira_id).unwrap().clone();
    model
        .publish_reflection(
            &kira_id,
            ReflectionHint {
                text: "Expire at the exact timestamp boundary".to_owned(),
                evidence_ids: vec!["exact-expiry-proof".to_owned()],
                created_at: 100,
                expires_at: 200,
            },
            100,
        )
        .unwrap();
    state.replace_self_model(&kira_id, model, 100.0).unwrap();

    state.advance(&kira_id, 200.0).unwrap();
    assert!(state.self_model(&kira_id).unwrap().active_hint.is_none());
}
