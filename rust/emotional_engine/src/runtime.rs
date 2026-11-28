//! Character runtime registry: the hard isolation boundary for Kira, Ren and Mika.
use crate::identity::{CharacterId, CharacterProfile};
use crate::introspection::SelfModel;
use crate::memory::EmotionalMemory;
use crate::EmotionalEngine;
use std::collections::HashMap;

pub struct CharacterState {
    pub profile: CharacterProfile,
    pub emotional_engine: EmotionalEngine,
    pub self_model: SelfModel,
    pub emotional_memories: Vec<EmotionalMemory>,
    pub schema_version: u32,
}

impl CharacterState {
    pub fn new(profile: CharacterProfile) -> Result<Self, &'static str> {
        profile.validate().map_err(|_| "invalid character profile")?;
        Ok(Self {
            profile,
            emotional_engine: EmotionalEngine::new(0.0),
            self_model: SelfModel::default(),
            emotional_memories: Vec::new(),
            schema_version: 1,
        })
    }
}

#[derive(Default)]
pub struct CharacterRegistry {
    states: HashMap<CharacterId, CharacterState>,
}

impl CharacterRegistry {
    pub fn insert(&mut self, state: CharacterState) -> Option<CharacterState> {
        self.states.insert(state.profile.id.clone(), state)
    }
    pub fn get(&self, id: &CharacterId) -> Option<&CharacterState> {
        self.states.get(id)
    }
    pub fn get_mut(&mut self, id: &CharacterId) -> Option<&mut CharacterState> {
        self.states.get_mut(id)
    }
    pub fn len(&self) -> usize {
        self.states.len()
    }
    pub fn is_empty(&self) -> bool {
        self.states.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;

    fn profile(id: &str, name: &str) -> CharacterProfile {
        CharacterProfile {
            id: CharacterId::new(id).unwrap(),
            display_name: name.into(),
            identity_version: 1,
            baseline_traits: BTreeMap::new(),
        }
    }

    #[test]
    fn character_state_is_never_shared_by_registry() {
        let mut registry = CharacterRegistry::default();
        registry.insert(CharacterState::new(profile("kira", "Kira")).unwrap());
        registry.insert(CharacterState::new(profile("ren", "Ren")).unwrap());
        registry
            .get_mut(&CharacterId::new("kira").unwrap())
            .unwrap()
            .self_model
            .uncertainty_count = 7;
        assert_eq!(
            registry
                .get(&CharacterId::new("ren").unwrap())
                .unwrap()
                .self_model
                .uncertainty_count,
            0
        );
        assert_eq!(registry.len(), 2);
    }

    #[test]
    fn emotional_engines_are_isolated_per_character() {
        let mut registry = CharacterRegistry::default();
        registry.insert(CharacterState::new(profile("kira", "Kira")).unwrap());
        registry.insert(CharacterState::new(profile("mika", "Mika")).unwrap());
        registry
            .get_mut(&CharacterId::new("kira").unwrap())
            .unwrap()
            .emotional_engine
            .observe_signal("praise", 100.0)
            .unwrap();
        registry
            .get_mut(&CharacterId::new("kira").unwrap())
            .unwrap()
            .emotional_engine
            .observe_relationship_signals(vec!["thanks".into()], true)
            .unwrap();

        let mika = &registry
            .get(&CharacterId::new("mika").unwrap())
            .unwrap()
            .emotional_engine;
        let mika_json = mika.to_json().unwrap();
        assert!(mika_json.contains("\"emotions\":{}"));
        assert!(mika_json.contains("\"closeness\":28.0"));
        assert!(mika_json.contains("\"familiarity\":12.0"));
    }
}
