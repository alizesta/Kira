//! memory operations for the self-awareness runtime facade.
use super::*;

impl SelfAwarenessRuntime {

    pub fn recall_memories(
        &self,
        id: &CharacterId,
        query: Option<&str>,
        now: i64,
        limit: usize,
    ) -> Result<Vec<EmotionalMemory>, SelfAwarenessError> {
        Ok(self
            .state(id)?
            .recall_emotional_memories(id, query, now, limit)?)
    }


    /// Import validated legacy memory records atomically into this character's aggregate.
    pub fn restore_memories(
        &mut self,
        id: &CharacterId,
        payload: &str,
        now: i64,
    ) -> Result<(), SelfAwarenessError> {
        self.state_mut(id)?
            .restore_emotional_memories(id, payload, now)?;
        Ok(())
    }


    pub fn memories_json(&self, id: &CharacterId, now: i64) -> Result<String, SelfAwarenessError> {
        Ok(self.state(id)?.serialize_emotional_memories(id, now)?)
    }
}
