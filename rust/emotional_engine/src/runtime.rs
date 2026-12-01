//! Character runtime registry: the hard isolation boundary for Kira, Ren and Mika.
use crate::events::{EmotionEvent, EmotionEventPayload, EventApplyOutcome};
use crate::identity::{CharacterId, CharacterProfile};
use crate::introspection::{SelfModel, SelfModelError};
use crate::learning::{
    FeedbackEvidence, LearningError, LearningOutcome, LearningPolicy, LearningState,
};
use crate::memory::{EmotionalMemory, EmotionalMemoryStore, MemoryCreateOutcome, MemoryError};
use crate::snapshot::{CharacterSnapshot, SnapshotError};
use crate::relationship::RelationshipState;
use crate::events::UserSignal;
use crate::EmotionalEngine;
use std::collections::HashMap;

pub const CHARACTER_STATE_SCHEMA: u32 = 1;

const MAX_PROCESSED_EVENT_IDS: usize = crate::policy::MAX_PROCESSED_EVENT_IDS;

fn validate_event_ledger(ids: &[String]) -> Result<(), SnapshotError> {
    let mut seen = std::collections::HashSet::new();
    if ids.len() > MAX_PROCESSED_EVENT_IDS || ids.iter().any(|id| {
        id.trim().is_empty() || id.chars().count() > 128 || !seen.insert(id)
    }) {
        return Err(SnapshotError::InvalidEmotionalState(
            "invalid processed event ledger".to_owned(),
        ));
    }
    Ok(())
}

fn snapshot_event_ledger(payload: &str) -> Result<Vec<String>, SnapshotError> {
    let value: serde_json::Value = serde_json::from_str(payload)
        .map_err(|error| SnapshotError::Serialization(error.to_string()))?;
    let ids = value.get("processed_event_ids")
        .and_then(serde_json::Value::as_array)
        .map(|items| items.iter().map(|item| item.as_str()
            .map(str::to_owned)
            .ok_or_else(|| SnapshotError::InvalidEmotionalState(
                "processed event IDs must be strings".to_owned(),
            )))
            .collect::<Result<Vec<_>, _>>())
        .transpose()?
        .unwrap_or_default();
    validate_event_ledger(&ids)?;
    Ok(ids)
}

fn with_snapshot_event_ledger(payload: &str, ids: &[String]) -> Result<String, SnapshotError> {
    validate_event_ledger(ids)?;
    let mut value: serde_json::Value = serde_json::from_str(payload)
        .map_err(|error| SnapshotError::Serialization(error.to_string()))?;
    let object = value.as_object_mut().ok_or_else(|| SnapshotError::Serialization(
        "emotional state snapshot must be an object".to_owned(),
    ))?;
    object.insert("processed_event_ids".to_owned(), serde_json::json!(ids));
    serde_json::to_string(&value).map_err(|error| SnapshotError::Serialization(error.to_string()))
}

pub struct CharacterState {
    profile: CharacterProfile,
    emotional_engine: EmotionalEngine,
    relationship: RelationshipState,
    self_model: SelfModel,
    emotional_memories: EmotionalMemoryStore,
    learning: LearningState,
    processed_event_ids: Vec<String>,
    schema_version: u32,
}

impl CharacterState {
    /// Read the immutable identity associated with this character state.
    pub fn profile(&self) -> &CharacterProfile {
        &self.profile
    }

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
            .observe_typed_feedback_with_relationship(category, now, 1.0, &mut self.relationship)?;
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

    /// Read the aggregate schema version without allowing external mutation.
    pub fn schema_version(&self) -> u32 {
        self.schema_version
    }

    /// Access this character's emotional engine only after validating its identity scope.
    pub fn emotional_engine(
        &self,
        character_id: &CharacterId,
    ) -> Result<&EmotionalEngine, SnapshotError> {
        if &self.profile.id != character_id {
            return Err(SnapshotError::ScopeMismatch);
        }
        Ok(&self.emotional_engine)
    }

    /// Mutably access this character's emotional engine only after validating its identity scope.
    pub fn emotional_engine_mut(
        &mut self,
        character_id: &CharacterId,
    ) -> Result<&mut EmotionalEngine, SnapshotError> {
        if &self.profile.id != character_id {
            return Err(SnapshotError::ScopeMismatch);
        }
        Ok(&mut self.emotional_engine)
    }

    /// Access this character's self-model only after checking the caller's character scope.
    /// Read the aggregate-owned relationship state after verifying character scope.
    pub fn relationship(&self, character_id: &CharacterId) -> Result<&RelationshipState, SnapshotError> {
        if &self.profile.id != character_id {
            return Err(SnapshotError::ScopeMismatch);
        }
        Ok(&self.relationship)
    }

    /// Serialize the historical emotional-state DTO without moving relationship ownership back
    /// into EmotionalEngine or changing the persisted schema-v3 JSON shape.
    pub fn emotional_state_json(&self, character_id: &CharacterId) -> Result<String, SnapshotError> {
        if &self.profile.id != character_id {
            return Err(SnapshotError::ScopeMismatch);
        }
        self.emotional_engine
            .to_state_json_with_relationship(&self.relationship)
            .map_err(SnapshotError::InvalidEmotionalState)
    }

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
            signals, model_signals, model_weight, now, &mut self.relationship,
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
            emotions, intensity, now, &mut self.relationship,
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
        self.emotional_engine.observe_relationship_signals_with_relationship(
            signals, count_message, &mut self.relationship,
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
            event, detail, effects, now, &mut self.relationship,
        )
    }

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

    pub fn new(profile: CharacterProfile) -> Result<Self, &'static str> {
        let engine = EmotionalEngine::new(0.0).map_err(|_| "invalid default engine timestamp")?;
        Self::new_with_engine(profile, engine)
    }

    pub fn new_with_engine(
        profile: CharacterProfile,
        emotional_engine: EmotionalEngine,
    ) -> Result<Self, &'static str> {
        profile
            .validate()
            .map_err(|_| "invalid character profile")?;
        let character_id = profile.id.clone();
        let learning = LearningState::with_defaults(character_id.clone(), &profile.baseline_traits);
        let mut emotional_engine = emotional_engine;
        let relationship = emotional_engine
            .take_relationship_for_aggregate()
            .map_err(|_| "relationship state has already been transferred")?;
        Ok(Self {
            learning,
            emotional_memories: EmotionalMemoryStore::new(character_id.clone()),
            profile,
            emotional_engine,
            relationship,
            self_model: SelfModel::for_character(character_id),
            schema_version: CHARACTER_STATE_SCHEMA,
            processed_event_ids: Vec::new(),
        })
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
        if self.processed_event_ids.iter().any(|seen| seen == &envelope.event_id) {
            return Ok(EventApplyOutcome::Duplicate);
        }
        let mut next_engine = self.emotional_engine.clone();
        let mut next_relationship = self.relationship.clone();
        next_engine.apply_event_with_profile_and_relationship(
            &envelope, &self.profile.baseline_traits, &mut next_relationship,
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
        if self.processed_event_ids.len() > 256 {
            let excess = self.processed_event_ids.len() - 256;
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

    /// Capture a consistent, versioned snapshot after applying elapsed-time transitions.
    pub fn snapshot(
        &mut self,
        character_id: &CharacterId,
        now: f64,
    ) -> Result<CharacterSnapshot, SnapshotError> {
        self.advance(character_id, now)?;
        let emotional_engine_json = with_snapshot_event_ledger(
            &self.emotional_engine.to_state_json_with_relationship(&self.relationship)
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
        snapshot: CharacterSnapshot,
        now: f64,
    ) -> Result<(), SnapshotError> {
        snapshot.validate_for(expected_id, now)?;
        if snapshot.profile != self.profile {
            return Err(SnapshotError::IdentityChanged);
        }
        let mut self_model = snapshot.self_model.clone();
        if !self_model.bind_to(expected_id) {
            return Err(SnapshotError::InvalidSelfModel);
        }
        let (emotional_engine, relationship) =
            EmotionalEngine::from_snapshot_parts_for_aggregate(
                &snapshot.emotional_engine_json,
                &snapshot.runtime_config_json,
                snapshot.captured_at,
            )
            .map_err(SnapshotError::InvalidEmotionalState)?;
        relationship.validate().map_err(SnapshotError::InvalidEmotionalState)?;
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
        snapshot: CharacterSnapshot,
        now: f64,
    ) -> Result<Self, SnapshotError> {
        snapshot.validate_for(expected_id, now)?;
        let mut self_model = snapshot.self_model.clone();
        if !self_model.bind_to(expected_id) {
            return Err(SnapshotError::InvalidSelfModel);
        }
        let (emotional_engine, relationship) =
            EmotionalEngine::from_snapshot_parts_for_aggregate(
                &snapshot.emotional_engine_json,
                &snapshot.runtime_config_json,
                snapshot.captured_at,
            )
            .map_err(SnapshotError::InvalidEmotionalState)?;
        relationship.validate().map_err(SnapshotError::InvalidEmotionalState)?;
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

    pub fn create_emotional_memory(
        &mut self,
        character_id: &CharacterId,
        memory: EmotionalMemory,
        now: i64,
    ) -> Result<MemoryCreateOutcome, MemoryError> {
        self.emotional_memories.create(character_id, memory, now)
    }

    pub fn reinforce_emotional_memory(
        &mut self,
        character_id: &CharacterId,
        memory_id: &str,
        impact_delta: f64,
        now: i64,
    ) -> Result<(), MemoryError> {
        self.emotional_memories
            .reinforce(character_id, memory_id, impact_delta, now)
    }

    pub fn recall_emotional_memories(
        &self,
        character_id: &CharacterId,
        query: Option<&str>,
        now: i64,
        limit: usize,
    ) -> Result<Vec<EmotionalMemory>, MemoryError> {
        self.emotional_memories
            .recall(character_id, query, now, limit)
    }

    pub fn prune_expired_memories(
        &mut self,
        character_id: &CharacterId,
        now: i64,
    ) -> Result<usize, MemoryError> {
        self.emotional_memories.prune_expired(character_id, now)
    }

    pub fn emotional_memory_count(
        &self,
        character_id: &CharacterId,
        now: i64,
    ) -> Result<usize, MemoryError> {
        self.emotional_memories.count(character_id, now)
    }

    pub fn all_emotional_memories(
        &self,
        character_id: &CharacterId,
        now: i64,
    ) -> Result<Vec<EmotionalMemory>, MemoryError> {
        self.emotional_memories.all(character_id, now)
    }

    pub fn serialize_emotional_memories(
        &self,
        character_id: &CharacterId,
        now: i64,
    ) -> Result<String, MemoryError> {
        self.emotional_memories.to_json(character_id, now)
    }

    pub fn restore_emotional_memories(
        &mut self,
        character_id: &CharacterId,
        payload: &str,
        now: i64,
    ) -> Result<(), MemoryError> {
        self.emotional_memories
            .restore_json(character_id, payload, now)
    }
}

#[derive(Default)]
pub struct CharacterRegistry {
    states: HashMap<CharacterId, CharacterState>,
}

impl CharacterRegistry {
    /// Insert a new character without silently replacing an existing aggregate.
    pub fn insert(&mut self, state: CharacterState) -> Result<(), SnapshotError> {
        let id = state.profile.id.clone();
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::memory::MemoryKind;
    use std::collections::BTreeMap;

    fn profile(id: &str, name: &str) -> CharacterProfile {
        CharacterProfile {
            id: CharacterId::new(id).unwrap(),
            display_name: name.into(),
            identity_version: 1,
            baseline_traits: BTreeMap::new(),
        }
    }

    #[test]
    fn character_state_is_never_shared_by_registry() {
        let mut registry = CharacterRegistry::default();
        registry
            .insert(CharacterState::new(profile("kira", "Kira")).unwrap())
            .unwrap();
        registry
            .insert(CharacterState::new(profile("ren", "Ren")).unwrap())
            .unwrap();
        registry
            .get_mut(&CharacterId::new("kira").unwrap())
            .unwrap()
            .self_model
            .uncertainty_count = 7;
        assert_eq!(
            registry
                .get(&CharacterId::new("ren").unwrap())
                .unwrap()
                .self_model
                .uncertainty_count,
            0
        );
        assert_eq!(registry.len(), 2);
    }

    #[test]
    fn emotional_engines_are_isolated_per_character() {
        let mut registry = CharacterRegistry::default();
        registry
            .insert(CharacterState::new(profile("kira", "Kira")).unwrap())
            .unwrap();
        registry
            .insert(CharacterState::new(profile("mika", "Mika")).unwrap())
            .unwrap();
        let kira_id = CharacterId::new("kira").unwrap();
        let mika_id = CharacterId::new("mika").unwrap();
        registry
            .get_mut(&kira_id)
            .unwrap()
            .observe_typed_user_message(&kira_id, &[UserSignal::Praise], 100.0)
            .unwrap();
        registry
            .get_mut(&kira_id)
            .unwrap()
            .observe_relationship_signals(&kira_id, vec!["thanks".into()], true)
            .unwrap();

        let mika = registry.get(&mika_id).unwrap();
        let mika_json = mika.emotional_state_json(&mika_id).unwrap();
        assert!(mika_json.contains("\"emotions\":{}"));
        assert!(mika_json.contains("\"closeness\":28.0"));
        assert!(mika_json.contains("\"familiarity\":12.0"));
    }

    #[test]
    fn emotional_memory_operations_are_character_scoped() {
        let kira_id = CharacterId::new("kira").unwrap();
        let ren_id = CharacterId::new("ren").unwrap();
        let mut kira = CharacterState::new(profile("kira", "Kira")).unwrap();
        let mut ren = CharacterState::new(profile("ren", "Ren")).unwrap();
        let item = EmotionalMemory::new(
            kira_id.clone(),
            "kira-memory-1",
            MemoryKind::Interaction,
            "The user shared exam stress",
            16.0,
            100,
            None,
        )
        .unwrap();

        assert_eq!(
            kira.create_emotional_memory(&kira_id, item.clone(), 100)
                .unwrap(),
            MemoryCreateOutcome::Created
        );
        assert_eq!(kira.emotional_memory_count(&kira_id, 100).unwrap(), 1);
        assert_eq!(
            kira.recall_emotional_memories(&kira_id, None, 100, 4)
                .unwrap()
                .len(),
            1
        );

        assert_eq!(
            kira.emotional_memory_count(&ren_id, 100),
            Err(MemoryError::ScopeMismatch)
        );
        assert_eq!(
            ren.create_emotional_memory(&ren_id, item, 100),
            Err(MemoryError::ScopeMismatch)
        );
        assert_eq!(ren.emotional_memory_count(&ren_id, 100).unwrap(), 0);

        let kira_json = kira.serialize_emotional_memories(&kira_id, 100).unwrap();
        assert_eq!(
            ren.restore_emotional_memories(&ren_id, &kira_json, 100),
            Err(MemoryError::ScopeMismatch)
        );
        assert_eq!(ren.emotional_memory_count(&ren_id, 100).unwrap(), 0);
    }

    #[test]
    fn reset_clears_every_private_domain_for_only_the_target_character() {
        let kira_id = CharacterId::new("kira").unwrap();
        let ren_id = CharacterId::new("ren").unwrap();
        let mut registry = CharacterRegistry::default();
        registry
            .insert(CharacterState::new(profile("kira", "Kira")).unwrap())
            .unwrap();
        registry
            .insert(CharacterState::new(profile("ren", "Ren")).unwrap())
            .unwrap();

        let kira_memory = EmotionalMemory::new(
            kira_id.clone(),
            "kira-reset-memory",
            MemoryKind::Interaction,
            "Kira private memory",
            12.0,
            100,
            None,
        )
        .unwrap();
        let ren_memory = EmotionalMemory::new(
            ren_id.clone(),
            "ren-preserved-memory",
            MemoryKind::Interaction,
            "Ren private memory",
            14.0,
            100,
            None,
        )
        .unwrap();

        let kira = registry.get_mut(&kira_id).unwrap();
        kira.record_uncertainty(&kira_id).unwrap();
        kira.observe_feedback_and_learn(
            &kira_id,
            crate::events::FeedbackCategory::LikedSupport,
            100.0,
        )
        .unwrap();
        kira.create_emotional_memory(&kira_id, kira_memory, 100).unwrap();
        kira.observe_typed_user_message(
            &kira_id, &[UserSignal::Praise], 100.0,
        ).unwrap();

        let ren = registry.get_mut(&ren_id).unwrap();
        for _ in 0..3 {
            ren.record_uncertainty(&ren_id).unwrap();
        }
        ren.create_emotional_memory(&ren_id, ren_memory, 100).unwrap();
        ren.observe_feedback_and_learn(
            &ren_id,
            crate::events::FeedbackCategory::LikedSupport,
            100.0,
        )
        .unwrap();
        ren.observe_relationship_signals(
            &ren_id, vec!["thanks".into()], true,
        ).unwrap();

        let reset = EmotionEvent {
            event_id: "kira-reset-only".into(),
            character_id: "kira".into(),
            occurred_at: 101.0,
            confidence: 1.0,
            provenance: crate::events::EventProvenance::System,
            payload: EmotionEventPayload::Reset,
        };
        registry
            .get_mut(&kira_id)
            .unwrap()
            .apply_event(&kira_id, reset)
            .unwrap();

        let kira_after = registry.get(&kira_id).unwrap();
        assert_eq!(kira_after.self_model(&kira_id).unwrap().uncertainty_count, 0);
        assert_eq!(kira_after.emotional_memory_count(&kira_id, 101).unwrap(), 0);
        assert!(kira_after
            .learning(&kira_id)
            .unwrap()
            .evidence(crate::events::FeedbackCategory::LikedSupport)
            .is_none());
        assert_eq!(kira_after.profile().display_name, "Kira");

        let ren_after = registry.get(&ren_id).unwrap();
        assert_eq!(ren_after.self_model(&ren_id).unwrap().uncertainty_count, 3);
        assert_eq!(ren_after.emotional_memory_count(&ren_id, 101).unwrap(), 1);
        assert!(ren_after
            .learning(&ren_id)
            .unwrap()
            .evidence(crate::events::FeedbackCategory::LikedSupport)
            .is_some());
        assert_eq!(ren_after.profile().display_name, "Ren");
        let ren_emotions: serde_json::Value = serde_json::from_str(
            &ren_after.emotional_state_json(&ren_id).unwrap(),
        )
        .unwrap();
        assert!(
            ren_emotions["relationship"]["closeness"]
                .as_f64()
                .unwrap_or_default() > 28.0
        );
    }

    #[test]
    fn canonical_events_are_scoped_idempotent_and_rejected_atomically() {
        let id = CharacterId::new("kira").unwrap();
        let mut state = CharacterState::new(profile("kira", "Kira")).unwrap();
        let event = EmotionEvent {
            event_id: "user-message-1".into(),
            character_id: "kira".into(),
            occurred_at: 100.0,
            confidence: 1.0,
            provenance: crate::events::EventProvenance::Classifier,
            payload: EmotionEventPayload::UserMessage {
                signals: vec![crate::events::UserSignal::Praise],
            },
        };
        assert_eq!(
            state.apply_event(&id, event.clone()).unwrap(),
            EventApplyOutcome::Applied
        );
        let after_first = state.emotional_state_json(&id).unwrap();
        assert_eq!(
            state.apply_event(&id, event).unwrap(),
            EventApplyOutcome::Duplicate
        );
        assert_eq!(
            state.emotional_state_json(&id).unwrap(),
            after_first
        );

        let stale = EmotionEvent {
            event_id: "stale-event".into(),
            character_id: "kira".into(),
            occurred_at: 99.0,
            confidence: 1.0,
            provenance: crate::events::EventProvenance::Classifier,
            payload: EmotionEventPayload::UserMessage {
                signals: vec![crate::events::UserSignal::Flirt],
            },
        };
        assert!(state.apply_event(&id, stale).is_err());
        assert_eq!(
            state.emotional_state_json(&id).unwrap(),
            after_first
        );

        let foreign = EmotionEvent {
            event_id: "foreign-event".into(),
            character_id: "ren".into(),
            occurred_at: 101.0,
            confidence: 1.0,
            provenance: crate::events::EventProvenance::Classifier,
            payload: EmotionEventPayload::UserMessage {
                signals: vec![crate::events::UserSignal::Praise],
            },
        };
        assert!(state.apply_event(&id, foreign).is_err());
        assert_eq!(
            state.emotional_state_json(&id).unwrap(),
            after_first
        );
    }

    #[test]
    fn aggregate_owned_event_ledger_survives_schema_v3_snapshot_restore() {
        let id = CharacterId::new("kira").unwrap();
        let mut state = CharacterState::new(profile("kira", "Kira")).unwrap();
        let event = EmotionEvent {
            event_id: "persisted-event-1".into(),
            character_id: "kira".into(),
            occurred_at: 100.0,
            confidence: 1.0,
            provenance: crate::events::EventProvenance::Classifier,
            payload: EmotionEventPayload::UserMessage {
                signals: vec![crate::events::UserSignal::Praise],
            },
        };

        assert_eq!(
            state.apply_event(&id, event.clone()).unwrap(),
            EventApplyOutcome::Applied
        );
        let payload = state.snapshot_json(&id, 100.0).unwrap();
        assert!(payload.contains("\"processed_event_ids\":[\"persisted-event-1\"]"));

        let snapshot = CharacterSnapshot::from_json(&payload, &id, 100.0).unwrap();
        let mut restored = CharacterState::from_snapshot(&id, snapshot, 100.0).unwrap();
        assert_eq!(
            restored.apply_event(&id, event).unwrap(),
            EventApplyOutcome::Duplicate
        );
    }
}
