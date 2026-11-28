//! Character runtime registry: the hard isolation boundary for Kira, Ren and Mika.
use crate::identity::{CharacterId, CharacterProfile};
use crate::introspection::SelfModel;
use crate::memory::{
    EmotionalMemory, EmotionalMemoryStore, MemoryCreateOutcome, MemoryError,
};
use crate::EmotionalEngine;
use std::collections::HashMap;

pub struct CharacterState {
    profile: CharacterProfile,
    pub emotional_engine: EmotionalEngine,
    pub self_model: SelfModel,
    emotional_memories: EmotionalMemoryStore,
    pub schema_version: u32,
}

impl CharacterState {
    /// Read the immutable identity associated with this character state.
    pub fn profile(&self) -> &CharacterProfile {
        &self.profile
    }

    pub fn new(profile: CharacterProfile) -> Result<Self, &'static str> {
        profile.validate().map_err(|_| "invalid character profile")?;
        Ok(Self {
            emotional_memories: EmotionalMemoryStore::new(profile.id.clone()),
            profile,
            emotional_engine: EmotionalEngine::new(0.0),
            self_model: SelfModel::default(),
            schema_version: 1,
        })
    }

    pub fn create_emotional_memory(
        &mut self,
        character_id: &CharacterId,
        memory: EmotionalMemory,
        now: i64,
    ) -> Result<MemoryCreateOutcome, MemoryError> {
        self.emotional_memories.create(character_id, memory, now)
    }

    pub fn reinforce_emotional_memory(
        &mut self,
        character_id: &CharacterId,
        memory_id: &str,
        impact_delta: f64,
        now: i64,
    ) -> Result<(), MemoryError> {
        self.emotional_memories
            .reinforce(character_id, memory_id, impact_delta, now)
    }

    pub fn recall_emotional_memories(
        &mut self,
        character_id: &CharacterId,
        query: Option<&str>,
        now: i64,
        limit: usize,
    ) -> Result<Vec<EmotionalMemory>, MemoryError> {
        self.emotional_memories
            .recall(character_id, query, now, limit)
    }

    pub fn prune_expired_memories(
        &mut self,
        character_id: &CharacterId,
        now: i64,
    ) -> Result<usize, MemoryError> {
        self.emotional_memories.prune_expired(character_id, now)
    }

    pub fn emotional_memory_count(
        &self,
        character_id: &CharacterId,
        now: i64,
    ) -> Result<usize, MemoryError> {
        self.emotional_memories.count(character_id, now)
    }

    pub fn serialize_emotional_memories(
        &self,
        character_id: &CharacterId,
        now: i64,
    ) -> Result<String, MemoryError> {
        self.emotional_memories.to_json(character_id, now)
    }

    pub fn restore_emotional_memories(
        &mut self,
        character_id: &CharacterId,
        payload: &str,
        now: i64,
    ) -> Result<(), MemoryError> {
        self.emotional_memories
            .restore_json(character_id, payload, now)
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
    use crate::memory::MemoryKind;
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

    #[test]
    fn emotional_memory_operations_are_character_scoped() {
        let kira_id = CharacterId::new("kira").unwrap();
        let ren_id = CharacterId::new("ren").unwrap();
        let mut kira = CharacterState::new(profile("kira", "Kira")).unwrap();
        let mut ren = CharacterState::new(profile("ren", "Ren")).unwrap();
        let item = EmotionalMemory::new(
            kira_id.clone(),
            "kira-memory-1",
            MemoryKind::Interaction,
            "The user shared exam stress",
            16.0,
            100,
            None,
        )
        .unwrap();

        assert_eq!(
            kira.create_emotional_memory(&kira_id, item.clone(), 100).unwrap(),
            MemoryCreateOutcome::Created
        );
        assert_eq!(kira.emotional_memory_count(&kira_id, 100).unwrap(), 1);
        assert_eq!(kira.recall_emotional_memories(&kira_id, None, 100, 4).unwrap().len(), 1);

        assert_eq!(
            kira.emotional_memory_count(&ren_id, 100),
            Err(MemoryError::ScopeMismatch)
        );
        assert_eq!(
            ren.create_emotional_memory(&ren_id, item, 100),
            Err(MemoryError::ScopeMismatch)
        );
        assert_eq!(ren.emotional_memory_count(&ren_id, 100).unwrap(), 0);

        let kira_json = kira.serialize_emotional_memories(&kira_id, 100).unwrap();
        assert_eq!(
            ren.restore_emotional_memories(&ren_id, &kira_json, 100),
            Err(MemoryError::ScopeMismatch)
        );
        assert_eq!(ren.emotional_memory_count(&ren_id, 100).unwrap(), 0);
    }
}
