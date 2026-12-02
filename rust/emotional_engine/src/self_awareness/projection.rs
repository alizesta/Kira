//! projection operations for the self-awareness runtime facade.
use super::*;

impl SelfAwarenessRuntime {
    /// Advance to `now` and project one character's current state for adapters.
    pub fn view(
        &mut self,
        id: &CharacterId,
        now: f64,
    ) -> Result<SelfAwarenessView, SelfAwarenessError> {
        let now = self.effective_timestamp(id, now)?;
        check_time(now)?;
        let state = self.state_mut(id)?;
        state.advance(id, now)?;
        let model = state.self_model(id)?;
        let mut view = SelfAwarenessView {
            character_id: id.clone(),
            display_name: state.profile().display_name.clone(),
            identity_version: state.profile().identity_version,
            emotional_state_json: state
                .emotional_state_json(id)
                .map_err(SelfAwarenessError::Snapshot)?,
            verified_capabilities: Vec::new(),
            inferred_capabilities: Vec::new(),
            unknown_capabilities: Vec::new(),
            limits: model
                .limits
                .iter()
                .map(|limit| limit.capability.clone())
                .collect(),
            active_reflection: model.active_hint.clone(),
            memory_count: 0,
        };
        for estimate in &model.capabilities {
            let name = estimate.capability.clone();
            match model.capability_status(&name, now) {
                Some(EvidenceStatus::Verified) => view.verified_capabilities.push(name),
                Some(EvidenceStatus::Inferred) => view.inferred_capabilities.push(name),
                _ => view.unknown_capabilities.push(name),
            }
        }
        view.memory_count = state.emotional_memory_count(id, now.floor() as i64)?;
        Ok(view)
    }

    /// Build the stable production snapshot DTO natively from one character aggregate.
    pub fn production_snapshot_json(
        &mut self,
        id: &CharacterId,
        now: f64,
        query: Option<&str>,
    ) -> Result<String, SelfAwarenessError> {
        let now = self.effective_timestamp(id, now)?;
        check_time(now)?;
        let view = self.view(id, now)?;
        let state: serde_json::Value = serde_json::from_str(&view.emotional_state_json)
            .map_err(|error| SelfAwarenessError::Emotion(error.to_string()))?;
        let learning: serde_json::Value = serde_json::from_str(&self.learning_json(id)?)
            .map_err(|error| SelfAwarenessError::Emotion(error.to_string()))?;
        let memories: serde_json::Value =
            serde_json::from_str(&self.memories_json(id, now.floor() as i64)?)
                .map_err(|_| SelfAwarenessError::Memory(MemoryError::InvalidRecord))?;
        let recalled_records = self.recall_memories(
            id,
            query,
            now.floor() as i64,
            crate::policy::SELF_AWARENESS_RECALL_RESULT_LIMIT,
        )?;
        let recalled = serde_json::to_value(recalled_records)
            .map_err(|_| SelfAwarenessError::Memory(MemoryError::InvalidRecord))?;
        let projection = crate::projection::build_production_snapshot(
            &state,
            &learning,
            memories,
            recalled,
            view.memory_count,
            now,
        )
        .map_err(SelfAwarenessError::Emotion)?;
        serde_json::to_string(&projection)
            .map_err(|error| SelfAwarenessError::Emotion(error.to_string()))
    }
}
