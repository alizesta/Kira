//! introspection operations for the character-scoped aggregate.
use super::*;

impl CharacterState {

    pub fn self_model(&self, character_id: &CharacterId) -> Result<&SelfModel, SelfModelError> {
        if &self.profile.id != character_id {
            return Err(SelfModelError::ScopeMismatch);
        }
        Ok(&self.self_model)
    }


    /// Atomically replace self-model data after validating ownership and all evidence references.
    pub fn replace_self_model(
        &mut self,
        character_id: &CharacterId,
        mut model: SelfModel,
        now: f64,
    ) -> Result<(), SelfModelError> {
        if &self.profile.id != character_id || !model.bind_to(character_id) {
            return Err(SelfModelError::ScopeMismatch);
        }
        if !now.is_finite() || now < 0.0 {
            return Err(SelfModelError::InvalidTimestamp);
        }
        if !model.validate_at_time(now) {
            return Err(SelfModelError::InvalidModel);
        }
        self.self_model = model;
        Ok(())
    }


    /// Record verified capability evidence for this character only.
    pub fn record_evidence(
        &mut self,
        character_id: &CharacterId,
        evidence: crate::introspection::CapabilityEvidence,
        now: i64,
    ) -> Result<(), SelfModelError> {
        if &self.profile.id != character_id {
            return Err(SelfModelError::ScopeMismatch);
        }
        self.self_model.record_evidence(evidence, now)
    }


    pub fn record_uncertainty(
        &mut self,
        character_id: &CharacterId,
    ) -> Result<u64, SelfModelError> {
        if &self.profile.id != character_id {
            return Err(SelfModelError::ScopeMismatch);
        }
        self.self_model.record_uncertainty(character_id)
    }


    pub fn record_error(
        &mut self,
        character_id: &CharacterId,
        evidence_ids: &[String],
        now: i64,
    ) -> Result<u64, SelfModelError> {
        if &self.profile.id != character_id {
            return Err(SelfModelError::ScopeMismatch);
        }
        self.self_model
            .record_error(character_id, evidence_ids, now)
    }


    pub fn record_verified_correction(
        &mut self,
        character_id: &CharacterId,
        evidence_ids: &[String],
        now: i64,
    ) -> Result<u64, SelfModelError> {
        if &self.profile.id != character_id {
            return Err(SelfModelError::ScopeMismatch);
        }
        self.self_model
            .record_verified_correction(character_id, evidence_ids, now)
    }


    pub fn publish_reflection(
        &mut self,
        character_id: &CharacterId,
        hint: crate::introspection::ReflectionHint,
        now: i64,
    ) -> Result<(), SelfModelError> {
        if &self.profile.id != character_id {
            return Err(SelfModelError::ScopeMismatch);
        }
        self.self_model.publish_reflection(character_id, hint, now)
    }
}
