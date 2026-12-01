//! events operations for the self-awareness runtime facade.
use super::*;

impl SelfAwarenessRuntime {
    /// Apply a validated, character-scoped event through the single Rust transition boundary.
    /// Returns false for a previously accepted event ID; duplicates do not mutate state.
    pub fn apply_event(&mut self, event: &EmotionEvent) -> Result<bool, SelfAwarenessError> {
        event.validate().map_err(SelfAwarenessError::Emotion)?;
        let id = CharacterId::new(event.character_id.clone())
            .map_err(|error| SelfAwarenessError::Emotion(error.to_string()))?;
        let outcome = self
            .state_mut(&id)?
            .apply_event(&id, event.clone())
            .map_err(SelfAwarenessError::Emotion)?;
        Ok(matches!(outcome, EventApplyOutcome::Applied))
    }

    /// Prepare a typed create/reinforce event; memory matching and record construction stay native.
    pub fn prepare_memory_event(
        &self,
        id: &CharacterId,
        kind: &str,
        text: &str,
        impact: f64,
        now: f64,
        signal: Option<&str>,
    ) -> Result<Option<EmotionEventPayload>, SelfAwarenessError> {
        if !now.is_finite() || now < 0.0 || now >= (i64::MAX as f64) {
            return Err(SelfAwarenessError::Memory(MemoryError::InvalidTimestamp));
        }
        if !impact.is_finite() {
            return Err(SelfAwarenessError::Memory(MemoryError::InvalidImpact));
        }
        let text: String = text.trim().chars().take(MEMORY_TEXT_MAX_CHARS).collect();
        if text.is_empty() {
            return Ok(None);
        }
        let (memory_kind, signal_value) = match kind {
            "interaction" => {
                let parsed = match signal {
                    Some(value) => Some(UserSignal::parse(value).ok_or(
                        SelfAwarenessError::Emotion("memory projection is invalid".to_owned()),
                    )?),
                    None => None,
                };
                (MemoryKind::Interaction, parsed)
            }
            "kira_emotion" if signal.is_none() => (MemoryKind::CharacterEmotion, None),
            _ => return Err(SelfAwarenessError::Memory(MemoryError::InvalidRecord)),
        };
        let provenance = match memory_kind {
            MemoryKind::Interaction => MemoryProvenance::UserInteraction {
                signal: signal_value,
            },
            MemoryKind::CharacterEmotion => MemoryProvenance::CharacterReply,
        };
        let created_at = now.floor() as i64;
        let existing = self
            .state(id)?
            .all_emotional_memories(id, created_at)?
            .into_iter()
            .filter(|memory| {
                memory.kind == memory_kind && memory.provenance == provenance && memory.text == text
            })
            .max_by_key(|memory| memory.reinforced_at);
        if let Some(memory) = existing {
            return Ok(Some(EmotionEventPayload::MemoryReinforced {
                memory_id: memory.id,
                impact_delta: crate::policy::MEMORY_REINFORCEMENT_IMPACT,
            }));
        }
        let kind_name = match memory_kind {
            MemoryKind::Interaction => "interaction",
            MemoryKind::CharacterEmotion => "kira_emotion",
        };
        let memory = EmotionalMemory::new(
            id.clone(),
            crate::legacy_import::memory_id(
                id.as_str(),
                kind_name,
                signal_value.map(UserSignal::as_str),
                &text,
            ),
            memory_kind,
            text,
            impact.clamp(0.0, crate::policy::ENERGY_MAX),
            created_at,
            signal_value,
        )?;
        Ok(Some(EmotionEventPayload::MemoryCreated { memory }))
    }

    /// Apply a user turn atomically; a rejected turn leaves the emotional state unchanged.
    pub fn observe_user_turn(
        &mut self,
        id: &CharacterId,
        turn: &UserTurn,
        now: f64,
    ) -> Result<(), SelfAwarenessError> {
        self.state_mut(id)?
            .observe_typed_turn(
                id,
                &turn.signals,
                &turn.model_signals,
                turn.model_weight,
                now,
            )
            .map_err(SelfAwarenessError::Emotion)
    }

    pub fn observe_reply(
        &mut self,
        id: &CharacterId,
        reply: &ReplyObservation,
        now: f64,
    ) -> Result<(), SelfAwarenessError> {
        self.state_mut(id)?
            .observe_typed_reply(id, &reply.emotions, reply.intensity, now)
            .map_err(SelfAwarenessError::Emotion)
    }

    pub fn observe_feedback(
        &mut self,
        id: &CharacterId,
        category: FeedbackCategory,
        now: f64,
    ) -> Result<(), SelfAwarenessError> {
        self.state_mut(id)?
            .observe_feedback_and_learn(id, category, now)
            .map(|_| ())
            .map_err(SelfAwarenessError::Emotion)
    }

    pub fn trigger_event(
        &mut self,
        id: &CharacterId,
        event: &str,
        detail: Option<&str>,
        effects: &RuntimeEventEffects,
        now: f64,
    ) -> Result<(), SelfAwarenessError> {
        self.state_mut(id)?
            .trigger_typed_event(id, event, detail, effects, now)
            .map_err(SelfAwarenessError::Emotion)
    }

    /// Advance one character's complete state (emotion, memory expiry, reflection expiry).
    pub fn advance(&mut self, id: &CharacterId, now: f64) -> Result<(), SelfAwarenessError> {
        self.state_mut(id)?.advance(id, now)?;
        Ok(())
    }
}
