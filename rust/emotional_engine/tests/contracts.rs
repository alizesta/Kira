use kira_emotional_engine::{
    CharacterId, CharacterProfile, CharacterRegistry, CharacterState, ReflectionHint,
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
