//! snapshot operations for the character-scoped aggregate.
use super::*;

impl CharacterState {
    /// Capture a consistent, versioned snapshot after applying elapsed-time transitions.
    pub fn snapshot(
        &mut self,
        character_id: &CharacterId,
        now: f64,
    ) -> Result<CharacterSnapshot, SnapshotError> {
        self.advance(character_id, now)?;
        let emotional_engine_json = with_snapshot_event_ledger(
            &self
                .emotional_engine
                .to_state_json_with_relationship(&self.relationship)
                .map_err(SnapshotError::InvalidEmotionalState)?,
            &self.processed_event_ids,
        )?;
        let runtime_config_json = self
            .emotional_engine
            .to_runtime_config_json()
            .map_err(SnapshotError::InvalidEmotionalState)?;
        let emotional_memories = self
            .emotional_memories
            .all(character_id, now.floor() as i64)
            .map_err(|error| SnapshotError::InvalidMemories(error.to_string()))?;
        Ok(CharacterSnapshot {
            schema_version: crate::snapshot::CHARACTER_SNAPSHOT_SCHEMA,
            character_id: character_id.clone(),
            profile: self.profile.clone(),
            captured_at: now,
            emotional_engine_json,
            runtime_config_json,
            self_model: self.self_model.clone(),
            emotional_memories,
        })
    }

    pub fn snapshot_json(
        &mut self,
        character_id: &CharacterId,
        now: f64,
    ) -> Result<String, SnapshotError> {
        self.snapshot(character_id, now)?.to_json()
    }

    /// Atomically restore a snapshot without permitting identity replacement.
    pub fn restore_snapshot(
        &mut self,
        expected_id: &CharacterId,
        mut snapshot: CharacterSnapshot,
        now: f64,
    ) -> Result<(), SnapshotError> {
        snapshot.repair_invalid_self_model(expected_id);
        snapshot.validate_for(expected_id, now)?;
        // Display name and baseline traits are mutable profile metadata. A persisted
        // emotion aggregate must not roll those edits back or fail recovery because they
        // changed after the last checkpoint. The stable identity is the character ID plus
        // its explicit identity version; the live profile remains authoritative below.
        if snapshot.profile.id != self.profile.id
            || snapshot.profile.identity_version != self.profile.identity_version
        {
            return Err(SnapshotError::IdentityChanged);
        }
        let self_model = snapshot.self_model.clone();
        let (emotional_engine, relationship) = EmotionalEngine::from_snapshot_parts_for_aggregate(
            &snapshot.emotional_engine_json,
            &snapshot.runtime_config_json,
            snapshot.captured_at,
        )
        .map_err(SnapshotError::InvalidEmotionalState)?;
        relationship
            .validate()
            .map_err(SnapshotError::InvalidEmotionalState)?;
        let mut emotional_memories = EmotionalMemoryStore::new(expected_id.clone());
        let memories_json = serde_json::to_string(&snapshot.emotional_memories)
            .map_err(|error| SnapshotError::Serialization(error.to_string()))?;
        emotional_memories
            .restore_json(
                expected_id,
                &memories_json,
                snapshot.captured_at.floor() as i64,
            )
            .map_err(|error| SnapshotError::InvalidMemories(error.to_string()))?;
        let mut restored = Self {
            profile: self.profile.clone(),
            emotional_engine,
            relationship,
            self_model,
            emotional_memories,
            // Snapshot schema v3 does not carry learning, so a restore keeps it unchanged.
            learning: self.learning.clone(),
            schema_version: self.schema_version,
            processed_event_ids: snapshot_event_ledger(&snapshot.emotional_engine_json)?,
        };
        restored.advance(expected_id, now)?;
        *self = restored;
        Ok(())
    }

    /// Parse, validate and atomically restore one scoped snapshot payload.
    pub fn restore_snapshot_json(
        &mut self,
        expected_id: &CharacterId,
        payload: &str,
        now: f64,
    ) -> Result<(), SnapshotError> {
        let snapshot = CharacterSnapshot::from_json(payload, expected_id, now)?;
        self.restore_snapshot(expected_id, snapshot, now)
    }

    pub fn from_snapshot(
        expected_id: &CharacterId,
        mut snapshot: CharacterSnapshot,
        now: f64,
    ) -> Result<Self, SnapshotError> {
        snapshot.repair_invalid_self_model(expected_id);
        snapshot.validate_for(expected_id, now)?;
        let self_model = snapshot.self_model.clone();
        let (emotional_engine, relationship) = EmotionalEngine::from_snapshot_parts_for_aggregate(
            &snapshot.emotional_engine_json,
            &snapshot.runtime_config_json,
            snapshot.captured_at,
        )
        .map_err(SnapshotError::InvalidEmotionalState)?;
        relationship
            .validate()
            .map_err(SnapshotError::InvalidEmotionalState)?;
        let mut emotional_memories = EmotionalMemoryStore::new(expected_id.clone());
        let memories_json = serde_json::to_string(&snapshot.emotional_memories)
            .map_err(|error| SnapshotError::Serialization(error.to_string()))?;
        emotional_memories
            .restore_json(
                expected_id,
                &memories_json,
                snapshot.captured_at.floor() as i64,
            )
            .map_err(|error| SnapshotError::InvalidMemories(error.to_string()))?;
        // Not part of snapshot schema v3: a character rebuilt from a snapshot starts at baseline.
        let learning =
            LearningState::with_defaults(expected_id.clone(), &snapshot.profile.baseline_traits);
        let mut restored = Self {
            profile: snapshot.profile,
            emotional_engine,
            relationship,
            self_model,
            emotional_memories,
            learning,
            schema_version: CHARACTER_STATE_SCHEMA,
            processed_event_ids: snapshot_event_ledger(&snapshot.emotional_engine_json)?,
        };
        restored.advance(expected_id, now)?;
        Ok(restored)
    }
}
