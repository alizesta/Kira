//! events operations for the self-awareness runtime facade.
use super::*;

fn derived_event_id(base: &str, suffix: &str) -> Result<String, SelfAwarenessError> {
    let value = format!("{base}:{suffix}");
    if value.trim().is_empty()
        || value.chars().count() > crate::policy::MAX_EVENT_ID_CHARS
    {
        return Err(SelfAwarenessError::Emotion(
            "derived event_id exceeds the supported character limit".to_owned(),
        ));
    }
    Ok(value)
}

impl SelfAwarenessRuntime {
    /// Apply a validated, character-scoped event through the single Rust transition boundary.
    /// Returns false for a previously accepted event ID; duplicates do not mutate state.
    pub fn apply_event(&mut self, event: &EmotionEvent) -> Result<bool, SelfAwarenessError> {
        event.validate().map_err(SelfAwarenessError::Emotion)?;
        let id = CharacterId::new(event.character_id.clone())
            .map_err(|error| SelfAwarenessError::Emotion(error.to_string()))?;
        let mut normalized = event.clone();
        normalized.occurred_at = self.effective_timestamp(&id, normalized.occurred_at)?;
        let outcome = self
            .state_mut(&id)?
            .apply_event(&id, normalized)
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
        let now = self.effective_timestamp(id, now)?;
        if now >= (i64::MAX as f64) {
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

    /// Apply a sequence of canonical events as one character-state transaction.
    /// The staged aggregate is committed only after every event validates and applies.
    pub fn apply_event_batch(
        &mut self,
        id: &CharacterId,
        events: &[EmotionEvent],
    ) -> Result<Vec<EventApplyOutcome>, SelfAwarenessError> {
        let mut staged = self.state(id)?.clone();
        let mut outcomes = Vec::with_capacity(events.len());
        for event in events {
            event.validate().map_err(SelfAwarenessError::Emotion)?;
            let reference = crate::aggregate_snapshot::progression_reference(&staged, id)?;
            let mut normalized = event.clone();
            normalized.occurred_at = normalized.occurred_at.max(reference);
            outcomes.push(
                staged
                    .apply_event(id, normalized)
                    .map_err(SelfAwarenessError::Emotion)?,
            );
        }
        *self.state_mut(id)? = staged;
        Ok(outcomes)
    }

    /// Classify, mutate emotion/relationship/learning, create interaction memories,
    /// and record explicit feedback under one Rust aggregate transaction.
    pub fn process_user_message(
        &mut self,
        id: &CharacterId,
        text: &str,
        now: f64,
        event_id: &str,
    ) -> Result<Vec<UserSignal>, SelfAwarenessError> {
        let now = self.effective_timestamp(id, now)?;
        let signals = crate::classifier::classify_user_message(text);
        let feedback = crate::classifier::classify_feedback(text);
        let extra_event = if feedback.is_some() { 1 } else { 0 };
        let mut events = Vec::with_capacity(1 + signals.len() + extra_event);
        events.push(EmotionEvent {
            event_id: event_id.to_owned(),
            character_id: id.as_str().to_owned(),
            occurred_at: now,
            confidence: 1.0,
            provenance: EventProvenance::Classifier,
            payload: EmotionEventPayload::UserMessage {
                signals: signals.clone(),
            },
        });

        for (index, (signal, impact)) in
            crate::memory::interaction_memory_candidates(&signals).into_iter().enumerate()
        {
            if let Some(payload) =
                self.prepare_memory_event(id, "interaction", text, impact, now, Some(signal))?
            {
                events.push(EmotionEvent {
                    event_id: derived_event_id(event_id, &format!("memory:{index}"))?,
                    character_id: id.as_str().to_owned(),
                    occurred_at: now,
                    confidence: 1.0,
                    provenance: EventProvenance::System,
                    payload,
                });
            }
        }

        if let Some(category) = feedback {
            events.push(EmotionEvent {
                event_id: derived_event_id(event_id, "feedback")?,
                character_id: id.as_str().to_owned(),
                occurred_at: now,
                confidence: 1.0,
                provenance: EventProvenance::Classifier,
                payload: EmotionEventPayload::Feedback {
                    category,
                    evidence_confidence: 1.0,
                },
            });
        }

        self.apply_event_batch(id, &events)?;
        Ok(signals)
    }

    /// Filter and apply model-proposed signals against the character's latest accepted
    /// user signals in one native transaction. The model never supplies authoritative state.
    pub fn process_model_signals(
        &mut self,
        id: &CharacterId,
        names: &[String],
        now: f64,
        event_id: &str,
    ) -> Result<Vec<UserSignal>, SelfAwarenessError> {
        let now = self.effective_timestamp(id, now)?;
        let proposed: Vec<UserSignal> = names
            .iter()
            .filter_map(|name| UserSignal::parse(name))
            .collect();
        let unseen = self.unseen_model_signals(id, &proposed)?;
        if unseen.is_empty() {
            return Ok(Vec::new());
        }
        let event = EmotionEvent {
            event_id: event_id.to_owned(),
            character_id: id.as_str().to_owned(),
            occurred_at: now,
            confidence: 1.0,
            provenance: EventProvenance::ModelInference,
            payload: EmotionEventPayload::ModelSignals {
                signals: unseen.clone(),
                weight: DEFAULT_MODEL_SIGNAL_WEIGHT,
            },
        };
        self.apply_event_batch(id, &[event])?;
        Ok(unseen)
    }

    /// Prepare, apply and commit one standalone memory event under one character operation.
    pub fn observe_memory_event(
        &mut self,
        id: &CharacterId,
        kind: &str,
        text: &str,
        impact: f64,
        now: f64,
        signal: Option<&str>,
        event_id: &str,
    ) -> Result<bool, SelfAwarenessError> {
        let now = self.effective_timestamp(id, now)?;
        let Some(payload) = self.prepare_memory_event(id, kind, text, impact, now, signal)? else {
            return Ok(false);
        };
        let event = EmotionEvent {
            event_id: event_id.to_owned(),
            character_id: id.as_str().to_owned(),
            occurred_at: now,
            confidence: 1.0,
            provenance: EventProvenance::System,
            payload,
        };
        let outcomes = self.apply_event_batch(id, &[event])?;
        Ok(outcomes
            .iter()
            .any(|outcome| matches!(outcome, EventApplyOutcome::Applied)))
    }

    /// Apply reply emotion, relationship effects and its optional emotional-memory
    /// record as one staged character-state transaction.
    pub fn process_reply(
        &mut self,
        id: &CharacterId,
        emotions: &[String],
        intensity: f64,
        text: &str,
        now: f64,
        event_id: &str,
    ) -> Result<(Vec<String>, f64), SelfAwarenessError> {
        let now = self.effective_timestamp(id, now)?;
        let (normalized, level) =
            crate::events::normalize_reply_emotions(emotions.to_vec(), intensity)
                .map_err(SelfAwarenessError::Emotion)?;
        let mut events = Vec::with_capacity(2);
        events.push(EmotionEvent {
            event_id: event_id.to_owned(),
            character_id: id.as_str().to_owned(),
            occurred_at: now,
            confidence: 1.0,
            provenance: EventProvenance::CharacterRuntime,
            payload: EmotionEventPayload::Reply {
                emotions: normalized.clone(),
                intensity: level,
            },
        });

        if let Some(impact) = crate::memory::reply_memory_impact(&normalized, level, text) {
            if let Some(payload) =
                self.prepare_memory_event(id, "kira_emotion", text, impact, now, None)?
            {
                events.push(EmotionEvent {
                    event_id: derived_event_id(event_id, "memory")?,
                    character_id: id.as_str().to_owned(),
                    occurred_at: now,
                    confidence: 1.0,
                    provenance: EventProvenance::System,
                    payload,
                });
            }
        }

        self.apply_event_batch(id, &events)?;
        Ok((normalized, level))
    }

    /// Apply a user turn atomically; a rejected turn leaves the emotional state unchanged.
    pub fn observe_user_turn(
        &mut self,
        id: &CharacterId,
        turn: &UserTurn,
        now: f64,
    ) -> Result<(), SelfAwarenessError> {
        let now = self.effective_timestamp(id, now)?;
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
        let now = self.effective_timestamp(id, now)?;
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
        let now = self.effective_timestamp(id, now)?;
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
        let now = self.effective_timestamp(id, now)?;
        self.state_mut(id)?
            .trigger_typed_event(id, event, detail, effects, now)
            .map_err(SelfAwarenessError::Emotion)
    }

    /// Advance one character's complete state (emotion, memory expiry, reflection expiry).
    pub fn advance(&mut self, id: &CharacterId, now: f64) -> Result<(), SelfAwarenessError> {
        let now = self.effective_timestamp(id, now)?;
        self.state_mut(id)?.advance(id, now)?;
        Ok(())
    }
}


#[cfg(test)]
mod transaction_tests {
    use super::*;
    use crate::identity::CharacterProfile as TestCharacterProfile;
    use std::collections::BTreeMap;

    fn character_runtime() -> (SelfAwarenessRuntime, CharacterId) {
        let id = CharacterId::new("kira").unwrap();
        let profile = TestCharacterProfile {
            id: id.clone(),
            display_name: "Kira".to_owned(),
            identity_version: 1,
            baseline_traits: BTreeMap::new(),
        };
        let mut runtime = SelfAwarenessRuntime::new();
        runtime.register(profile, 0.0).unwrap();
        (runtime, id)
    }

    #[test]
    fn event_batch_rolls_back_all_character_domains_on_late_failure() {
        let (mut runtime, id) = character_runtime();
        let before = runtime.aggregate_snapshot_json(&id, 100.0).unwrap();
        let valid = EmotionEvent {
            event_id: "turn-valid".to_owned(),
            character_id: id.as_str().to_owned(),
            occurred_at: 101.0,
            confidence: 1.0,
            provenance: EventProvenance::Classifier,
            payload: EmotionEventPayload::UserMessage {
                signals: vec![UserSignal::Praise],
            },
        };
        let invalid = EmotionEvent {
            event_id: "turn-invalid".to_owned(),
            character_id: id.as_str().to_owned(),
            occurred_at: 101.0,
            confidence: 1.0,
            provenance: EventProvenance::Classifier,
            payload: EmotionEventPayload::Feedback {
                category: FeedbackCategory::LikedSupport,
                evidence_confidence: 1.5,
            },
        };

        assert!(runtime.apply_event_batch(&id, &[valid, invalid]).is_err());
        let after = runtime.aggregate_snapshot_json(&id, 100.0).unwrap();
        assert_eq!(after, before);
    }

    #[test]
    fn user_message_bundle_commits_memory_and_is_idempotent() {
        let (mut runtime, id) = character_runtime();
        let signals = runtime
            .process_user_message(&id, "I feel stressed", 100.0, "turn-1")
            .unwrap();
        assert!(signals.contains(&UserSignal::Stressed));
        let memories = runtime.memories_json(&id, 100).unwrap();
        assert!(memories.contains("I feel stressed"));

        let before = runtime.aggregate_snapshot_json(&id, 100.0).unwrap();
        let duplicate = runtime
            .process_user_message(&id, "I feel stressed", 100.0, "turn-1")
            .unwrap();
        assert_eq!(duplicate, signals);
        let after = runtime.aggregate_snapshot_json(&id, 100.0).unwrap();
        assert_eq!(after, before);
        assert_eq!(
            runtime
                .state(&id)
                .unwrap()
                .emotional_memory_count(&id, 100)
                .unwrap(),
            1
        );
    }    #[test]
    fn backward_wall_clock_inputs_are_clamped_to_the_character_logical_time() {
        let (mut runtime, id) = character_runtime();
        runtime
            .process_user_message(&id, "I feel stressed", 150.0, "turn-future")
            .unwrap();
        runtime
            .process_user_message(&id, "I feel better", 120.0, "turn-backwards")
            .unwrap();

        let projection = runtime.production_snapshot_json(&id, 90.0, None).unwrap();
        let snapshot: serde_json::Value = serde_json::from_str(&projection).unwrap();
        assert!(snapshot["updated"].as_f64().unwrap_or(0.0) >= 150.0);

        let aggregate = runtime.aggregate_snapshot_json(&id, 90.0).unwrap();
        let aggregate: serde_json::Value = serde_json::from_str(&aggregate).unwrap();
        assert!(aggregate["captured_at"].as_f64().unwrap_or(0.0) >= 150.0);
    }

}
