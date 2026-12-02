//! registry operations for the self-awareness runtime facade.
use super::*;

impl SelfAwarenessRuntime {
    pub fn new() -> Self {
        Self::default()
    }

    /// Register a character whose engine starts at `now`. Existing characters are never replaced.
    pub fn register(
        &mut self,
        profile: CharacterProfile,
        now: f64,
    ) -> Result<(), SelfAwarenessError> {
        check_time(now)?;
        let engine = EmotionalEngine::new(now).map_err(SelfAwarenessError::Emotion)?;
        self.register_with_engine(profile, engine)
    }

    /// Register a character with a pre-configured engine (for example a validated policy).
    pub fn register_with_engine(
        &mut self,
        profile: CharacterProfile,
        engine: EmotionalEngine,
    ) -> Result<(), SelfAwarenessError> {
        if self.registry.get(&profile.id).is_some() {
            return Err(SelfAwarenessError::DuplicateCharacter);
        }
        let state = CharacterState::new_with_engine(profile, engine)
            .map_err(|error| SelfAwarenessError::InvalidProfile(error.to_string()))?;
        self.registry.insert(state)?;
        Ok(())
    }

    pub fn contains(&self, id: &CharacterId) -> bool {
        self.registry.get(id).is_some()
    }

    /// Read immutable baseline traits without advancing or snapshotting emotional state.
    /// Resolve a non-decreasing Unix timestamp from this character's aggregate.
    /// This is an in-memory read under the already-held per-character runtime lock.
    pub fn effective_timestamp(
        &self,
        id: &CharacterId,
        requested: f64,
    ) -> Result<f64, SelfAwarenessError> {
        check_time(requested)?;
        let reference = crate::aggregate_snapshot::progression_reference(self.state(id)?, id)?;
        Ok(requested.max(reference))
    }

    pub fn baseline_traits(
        &self,
        id: &CharacterId,
    ) -> Result<std::collections::BTreeMap<String, f64>, SelfAwarenessError> {
        let state = self.state(id)?;
        Ok(state.profile().baseline_traits.clone())
    }

    /// Remove model-proposed signals already represented by the accepted user-turn signals.
    pub fn unseen_model_signals(
        &self,
        id: &CharacterId,
        signals: &[UserSignal],
    ) -> Result<Vec<UserSignal>, SelfAwarenessError> {
        let engine = self.state(id)?.emotional_engine(id)?;
        let seen = engine.last_user_signals();
        let mut result = Vec::new();
        for signal in signals
            .iter()
            .take(crate::policy::MAX_UNSEEN_MODEL_SIGNALS_PER_TURN)
        {
            if !seen.iter().any(|name| name == signal.as_str()) && !result.contains(signal) {
                result.push(*signal);
            }
        }
        Ok(result)
    }

    pub fn len(&self) -> usize {
        self.registry.len()
    }

    pub fn is_empty(&self) -> bool {
        self.registry.is_empty()
    }

    pub(in crate::self_awareness) fn state(
        &self,
        id: &CharacterId,
    ) -> Result<&CharacterState, SelfAwarenessError> {
        self.registry
            .get(id)
            .ok_or(SelfAwarenessError::UnknownCharacter)
    }

    pub(in crate::self_awareness) fn state_mut(
        &mut self,
        id: &CharacterId,
    ) -> Result<&mut CharacterState, SelfAwarenessError> {
        self.registry
            .get_mut(id)
            .ok_or(SelfAwarenessError::UnknownCharacter)
    }
}
