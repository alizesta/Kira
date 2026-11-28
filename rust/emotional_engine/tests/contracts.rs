use kira_emotional_engine::{
    CharacterId, CharacterProfile, CharacterRegistry, CharacterState, EmotionalMemory,
    MemoryCreateOutcome, MemoryError, MemoryKind, MemoryProvenance, ReflectionHint, UserSignal,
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
fn registry_keeps_character_state_isolated() {
    let mut registry = CharacterRegistry::default();
    registry.insert(CharacterState::new(profile("kira", "Kira")).unwrap());
    registry.insert(CharacterState::new(profile("mika", "Mika")).unwrap());

    registry.get_mut(&CharacterId::new("kira").unwrap()).unwrap()
        .self_model.uncertainty_count = 3;

    assert_eq!(
        registry.get(&CharacterId::new("mika").unwrap()).unwrap()
            .self_model.uncertainty_count,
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
    let mut kira = CharacterState::new(profile("kira", "Kira")).unwrap();
    let mut restored_kira = CharacterState::new(profile("kira", "Kira")).unwrap();
    let mut ren = CharacterState::new(profile("ren", "Ren")).unwrap();

    let memory = EmotionalMemory::new(
        kira_id.clone(),
        "kira-exam-1",
        MemoryKind::Interaction,
        "The user was stressed about an exam",
        16.0,
        1_000,
        Some(UserSignal::Stressed),
    ).unwrap();
    assert_eq!(
        memory.provenance,
        MemoryProvenance::UserInteraction { signal: Some(UserSignal::Stressed) }
    );
    assert_eq!(
        kira.create_emotional_memory(&kira_id, memory.clone(), 1_000).unwrap(),
        MemoryCreateOutcome::Created
    );
    assert_eq!(kira.emotional_memory_count(&kira_id, 1_000).unwrap(), 1);
    assert_eq!(kira.recall_emotional_memories(&kira_id, Some("exam"), 1_001, 4).unwrap().len(), 1);

    let payload = kira.serialize_emotional_memories(&kira_id, 1_001).unwrap();
    restored_kira.restore_emotional_memories(&kira_id, &payload, 1_001).unwrap();
    assert_eq!(restored_kira.emotional_memory_count(&kira_id, 1_001).unwrap(), 1);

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
