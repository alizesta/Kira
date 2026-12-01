//! Registry container for independently scoped character aggregates.
use crate::identity::CharacterId;
use crate::runtime::CharacterState;
use crate::snapshot::{CharacterSnapshot, SnapshotError};
use std::collections::HashMap;

#[derive(Clone, Default)]
pub struct CharacterRegistry {
    states: HashMap<CharacterId, CharacterState>,
}

impl CharacterRegistry {
    /// Insert a new character without silently replacing an existing aggregate.
    pub fn insert(&mut self, state: CharacterState) -> Result<(), SnapshotError> {
        let id = state.profile().id.clone();
        if self.states.contains_key(&id) {
            return Err(SnapshotError::DuplicateCharacter);
        }
        self.states.insert(id, state);
        Ok(())
    }
    pub fn get(&self, id: &CharacterId) -> Option<&CharacterState> {
        self.states.get(id)
    }
    pub fn get_mut(&mut self, id: &CharacterId) -> Option<&mut CharacterState> {
        self.states.get_mut(id)
    }
    /// Serialize one character's current state without exposing registry internals.
    pub fn snapshot_json(&mut self, id: &CharacterId, now: f64) -> Result<String, SnapshotError> {
        self.states
            .get_mut(id)
            .ok_or(SnapshotError::MissingCharacter)?
            .snapshot_json(id, now)
    }

    /// Restore one character atomically; the snapshot cannot be installed under another ID.
    pub fn restore_snapshot_json(
        &mut self,
        id: &CharacterId,
        payload: &str,
        now: f64,
    ) -> Result<(), SnapshotError> {
        let snapshot = CharacterSnapshot::from_json(payload, id, now)?;
        if let Some(state) = self.states.get_mut(id) {
            state.restore_snapshot(id, snapshot, now)
        } else {
            let state = CharacterState::from_snapshot(id, snapshot, now)?;
            self.states.insert(id.clone(), state);
            Ok(())
        }
    }

    pub fn len(&self) -> usize {
        self.states.len()
    }
    pub fn is_empty(&self) -> bool {
        self.states.is_empty()
    }
}
