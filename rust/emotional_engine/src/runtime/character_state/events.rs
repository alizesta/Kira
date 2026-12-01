//! events operations for the character-scoped aggregate.
use super::*;

impl CharacterState {
    pub fn observe_typed_user_message(
        &mut self,
        character_id: &CharacterId,
        signals: &[UserSignal],
        now: f64,
    ) -> Result<(), String> {
        if &self.profile.id != character_id {
            return Err("event character scope mismatch".to_string());
        }
        self.emotional_engine
            .observe_typed_user_message_with_relationship(signals, now, &mut self.relationship)
    }

    pub fn observe_typed_turn(
        &mut self,
        character_id: &CharacterId,
        signals: &[UserSignal],
        model_signals: &[UserSignal],
        model_weight: f64,
        now: f64,
    ) -> Result<(), String> {
        if &self.profile.id != character_id {
            return Err("event character scope mismatch".to_string());
        }
        self.emotional_engine.observe_typed_turn_with_relationship(
            signals,
            model_signals,
            model_weight,
            now,
            &mut self.relationship,
        )
    }

    pub fn observe_typed_reply(
        &mut self,
        character_id: &CharacterId,
        emotions: &[String],
        intensity: f64,
        now: f64,
    ) -> Result<(), String> {
        if &self.profile.id != character_id {
            return Err("event character scope mismatch".to_string());
        }
        self.emotional_engine.observe_typed_reply_with_relationship(
            emotions,
            intensity,
            now,
            &mut self.relationship,
        )
    }

    pub fn observe_relationship_signals(
        &mut self,
        character_id: &CharacterId,
        signals: Vec<String>,
        count_message: bool,
    ) -> Result<(), String> {
        if &self.profile.id != character_id {
            return Err("event character scope mismatch".to_string());
        }
        self.emotional_engine
            .observe_relationship_signals_with_relationship(
                signals,
                count_message,
                &mut self.relationship,
            )
    }

    pub fn trigger_typed_event(
        &mut self,
        character_id: &CharacterId,
        event: &str,
        detail: Option<&str>,
        effects: &crate::events::RuntimeEventEffects,
        now: f64,
    ) -> Result<(), String> {
        if &self.profile.id != character_id {
            return Err("event character scope mismatch".to_string());
        }
        self.emotional_engine.trigger_typed_event_with_relationship(
            event,
            detail,
            effects,
            now,
            &mut self.relationship,
        )
    }

    /// Validate and apply one canonical event through the sole persisted engine ledger.
    pub fn apply_event(
        &mut self,
        character_id: &CharacterId,
        envelope: EmotionEvent,
    ) -> Result<EventApplyOutcome, String> {
        envelope.validate()?;
        if envelope.character_id != character_id.as_str() || &self.profile.id != character_id {
            return Err("event character scope mismatch".to_string());
        }
        // The aggregate owns idempotency; the engine only computes deterministic transitions.
        if self
            .processed_event_ids
            .iter()
            .any(|seen| seen == &envelope.event_id)
        {
            return Ok(EventApplyOutcome::Duplicate);
        }
        let mut next_engine = self.emotional_engine.clone();
        let mut next_relationship = self.relationship.clone();
        next_engine.apply_event_with_profile_and_relationship(
            &envelope,
            &self.profile.baseline_traits,
            &mut next_relationship,
        )?;
        let mut next_learning = self.learning.clone();
        let mut next_memories = self.emotional_memories.clone();
        let mut next_self_model = self.self_model.clone();
        match &envelope.payload {
            EmotionEventPayload::Feedback {
                category,
                evidence_confidence,
            } => {
                next_learning
                    .record_feedback(
                        character_id,
                        FeedbackEvidence {
                            category: *category,
                            confidence: *evidence_confidence * envelope.confidence,
                        },
                        envelope.occurred_at,
                    )
                    .map_err(|error| error.to_string())?;
            }
            EmotionEventPayload::MemoryCreated { memory } => {
                next_memories
                    .create(
                        character_id,
                        memory.clone(),
                        envelope.occurred_at.floor() as i64,
                    )
                    .map_err(|error| error.to_string())?;
            }
            EmotionEventPayload::MemoryReinforced {
                memory_id,
                impact_delta,
            } => {
                next_memories
                    .reinforce(
                        character_id,
                        memory_id,
                        *impact_delta,
                        envelope.occurred_at.floor() as i64,
                    )
                    .map_err(|error| error.to_string())?;
            }
            EmotionEventPayload::MemoriesPruned => {
                next_memories
                    .prune_expired(character_id, envelope.occurred_at.floor() as i64)
                    .map_err(|error| error.to_string())?;
            }
            EmotionEventPayload::Reset => {
                next_memories = EmotionalMemoryStore::new(character_id.clone());
                next_learning = LearningState::with_defaults(
                    character_id.clone(),
                    &self.profile.baseline_traits,
                );
                next_self_model = SelfModel::for_character(character_id.clone());
            }
            _ => {}
        }
        self.emotional_engine = next_engine;
        self.relationship = next_relationship;
        self.learning = next_learning;
        self.emotional_memories = next_memories;
        self.self_model = next_self_model;
        self.processed_event_ids.push(envelope.event_id);
        if self.processed_event_ids.len() > crate::policy::MAX_PROCESSED_EVENT_IDS {
            let excess = self.processed_event_ids.len() - crate::policy::MAX_PROCESSED_EVENT_IDS;
            self.processed_event_ids.drain(0..excess);
        }
        Ok(EventApplyOutcome::Applied)
    }

    /// Advance this character's complete supported state using an explicit Unix timestamp.
    pub fn advance(&mut self, character_id: &CharacterId, now: f64) -> Result<(), SnapshotError> {
        if &self.profile.id != character_id {
            return Err(SnapshotError::ScopeMismatch);
        }
        if !now.is_finite() || now < 0.0 || now >= i64::MAX as f64 {
            return Err(SnapshotError::InvalidTimestamp);
        }
        self.emotional_engine
            .validate_advance_time(now)
            .map_err(SnapshotError::InvalidEmotionalState)?;
        let mut next_self_model = self.self_model.clone();
        if next_self_model
            .active_hint
            .as_ref()
            .is_some_and(|hint| hint.expires_at as f64 <= now)
        {
            next_self_model.active_hint = None;
        }
        if !next_self_model.bind_to(character_id) || !next_self_model.validate_at_time(now) {
            return Err(SnapshotError::InvalidSelfModel);
        }
        self.emotional_engine
            .advance_native_with_relationship(now, &mut self.relationship)
            .map_err(SnapshotError::InvalidEmotionalState)?;
        // Expired memories remain stored like Python's EmotionalRuntime; recall
        // filters by TTL and explicit pruning is a separate, destructive operation.
        self.self_model = next_self_model;
        Ok(())
    }
}
