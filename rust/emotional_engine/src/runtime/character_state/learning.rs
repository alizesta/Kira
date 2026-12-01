//! learning operations for the character-scoped aggregate.
use super::*;

impl CharacterState {
    /// Read this character's learning profile only after checking the caller's character scope.
    pub fn learning(&self, character_id: &CharacterId) -> Result<&LearningState, LearningError> {
        if &self.profile.id != character_id {
            return Err(LearningError::ScopeMismatch);
        }
        Ok(&self.learning)
    }

    /// Replace the learning policy. This starts a fresh baseline profile, so call it at construction.
    pub fn with_learning_policy(mut self, policy: LearningPolicy) -> Result<Self, LearningError> {
        self.learning = LearningState::new(
            self.profile.id.clone(),
            &self.profile.baseline_traits,
            policy,
        )?;
        Ok(self)
    }

    /// Offer explicit feedback evidence; only this character's own traits can change.
    pub fn record_trait_feedback(
        &mut self,
        character_id: &CharacterId,
        evidence: FeedbackEvidence,
        now: f64,
    ) -> Result<LearningOutcome, LearningError> {
        self.learning.record_feedback(character_id, evidence, now)
    }

    /// Apply feedback to both the emotional engine and learning profile atomically.
    /// Learning is staged first; it is committed only after the emotion transition succeeds.
    pub fn observe_feedback_and_learn(
        &mut self,
        character_id: &CharacterId,
        category: crate::events::FeedbackCategory,
        now: f64,
    ) -> Result<LearningOutcome, String> {
        if &self.profile.id != character_id {
            return Err(LearningError::ScopeMismatch.to_string());
        }
        let mut next_learning = self.learning.clone();
        let outcome = next_learning
            .record_feedback(character_id, FeedbackEvidence::explicit(category), now)
            .map_err(|error| error.to_string())?;
        self.emotional_engine
            .observe_typed_feedback_with_relationship(
                category,
                now,
                crate::policy::DEFAULT_CLASSIFIER_CONFIDENCE,
                &mut self.relationship,
            )?;
        self.learning = next_learning;
        Ok(outcome)
    }

    /// Restore an earlier learning-profile version of this character only.
    pub fn rollback_learning(
        &mut self,
        character_id: &CharacterId,
        version: u64,
        now: f64,
    ) -> Result<u64, LearningError> {
        self.learning.rollback(character_id, version, now)
    }

    pub fn serialize_learning(&self, character_id: &CharacterId) -> Result<String, LearningError> {
        self.learning.to_json(character_id)
    }

    pub fn restore_learning(
        &mut self,
        character_id: &CharacterId,
        payload: &str,
        now: f64,
    ) -> Result<(), LearningError> {
        self.learning.restore_json(character_id, payload, now)
    }
}
