//! core operations for the character-scoped aggregate.
use super::*;

impl CharacterState {
    /// Read the immutable identity associated with this character state.
    pub fn profile(&self) -> &CharacterProfile {
        &self.profile
    }

    /// Read the aggregate schema version without allowing external mutation.
    pub fn schema_version(&self) -> u32 {
        self.schema_version
    }

    /// Access this character's emotional engine only after validating its identity scope.
    pub fn emotional_engine(
        &self,
        character_id: &CharacterId,
    ) -> Result<&EmotionalEngine, SnapshotError> {
        if &self.profile.id != character_id {
            return Err(SnapshotError::ScopeMismatch);
        }
        Ok(&self.emotional_engine)
    }

    /// Mutably access this character's emotional engine only after validating its identity scope.
    pub fn emotional_engine_mut(
        &mut self,
        character_id: &CharacterId,
    ) -> Result<&mut EmotionalEngine, SnapshotError> {
        if &self.profile.id != character_id {
            return Err(SnapshotError::ScopeMismatch);
        }
        Ok(&mut self.emotional_engine)
    }

    /// Access this character's self-model only after checking the caller's character scope.
    /// Read the aggregate-owned relationship state after verifying character scope.
    pub fn relationship(
        &self,
        character_id: &CharacterId,
    ) -> Result<&RelationshipState, SnapshotError> {
        if &self.profile.id != character_id {
            return Err(SnapshotError::ScopeMismatch);
        }
        Ok(&self.relationship)
    }

    /// Serialize the historical emotional-state DTO without moving relationship ownership back
    /// into EmotionalEngine or changing the persisted schema-v3 JSON shape.
    pub fn emotional_state_json(
        &self,
        character_id: &CharacterId,
    ) -> Result<String, SnapshotError> {
        if &self.profile.id != character_id {
            return Err(SnapshotError::ScopeMismatch);
        }
        self.emotional_engine
            .to_state_json_with_relationship(&self.relationship)
            .map_err(SnapshotError::InvalidEmotionalState)
    }

    pub fn new(profile: CharacterProfile) -> Result<Self, &'static str> {
        let engine = EmotionalEngine::new(0.0).map_err(|_| "invalid default engine timestamp")?;
        Self::new_with_engine(profile, engine)
    }

    pub fn new_with_engine(
        profile: CharacterProfile,
        emotional_engine: EmotionalEngine,
    ) -> Result<Self, &'static str> {
        profile
            .validate()
            .map_err(|_| "invalid character profile")?;
        let character_id = profile.id.clone();
        let learning = LearningState::with_defaults(character_id.clone(), &profile.baseline_traits);
        let mut emotional_engine = emotional_engine;
        let relationship = emotional_engine
            .take_relationship_for_aggregate()
            .map_err(|_| "relationship state has already been transferred")?;
        Ok(Self {
            learning,
            emotional_memories: EmotionalMemoryStore::new(character_id.clone()),
            profile,
            emotional_engine,
            relationship,
            self_model: SelfModel::for_character(character_id),
            schema_version: CHARACTER_STATE_SCHEMA,
            processed_event_ids: Vec::new(),
        })
    }
}
