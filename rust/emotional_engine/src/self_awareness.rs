//! Unified self-awareness facade (KR-08).
//!
//! The facade only coordinates. Emotion, relationship, memory and introspection rules stay in
//! their own modules; this layer owns the registry, scopes every call by `CharacterId`, applies
//! explicit time and returns typed projections. Characters share implementation, never state.
use crate::aggregate_snapshot::AggregateSnapshotError;
use crate::events::{
    EmotionEvent, EmotionEventPayload, EventApplyOutcome, FeedbackCategory, RuntimeEventEffects,
    UserSignal,
};
use crate::identity::{CharacterId, CharacterProfile};
use crate::introspection::{CapabilityEvidence, CapabilityEstimate, CapabilityLimit, EvidenceSource, EvidenceStatus, ReflectionHint, SelfModel, SelfModelError, MAX_EVIDENCE_REFERENCES, MAX_REFLECTION_EVIDENCE_REFERENCES};
use crate::learning::LearningError;
use crate::memory::{EmotionalMemory, MemoryError, MemoryKind, MemoryProvenance};
use crate::runtime::{CharacterRegistry, CharacterState};
use crate::snapshot::SnapshotError;
use crate::EmotionalEngine;
use std::fmt;

/// Mirrors the Python-visible defaults of `on_model_signals` and `observe_reply`.
pub const DEFAULT_MODEL_SIGNAL_WEIGHT: f64 = 0.6;
pub const DEFAULT_REPLY_INTENSITY: f64 = 35.0;

#[derive(Clone, Debug, PartialEq)]
pub enum SelfAwarenessError {
    UnknownCharacter,
    DuplicateCharacter,
    InvalidTimestamp,
    InvalidProfile(String),
    Emotion(String),
    Memory(MemoryError),
    SelfModel(SelfModelError),
    Snapshot(SnapshotError),
    Learning(LearningError),
    AggregateSnapshot(AggregateSnapshotError),
}

impl fmt::Display for SelfAwarenessError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnknownCharacter => f.write_str("character is not registered"),
            Self::DuplicateCharacter => f.write_str("character is already registered"),
            Self::InvalidTimestamp => f.write_str("timestamp must be finite and non-negative"),
            Self::InvalidProfile(error) => write!(f, "invalid character profile: {error}"),
            Self::Emotion(error) => write!(f, "emotion rejected: {error}"),
            Self::Memory(error) => write!(f, "memory rejected: {error:?}"),
            Self::SelfModel(error) => write!(f, "self-model rejected: {error}"),
            Self::Snapshot(error) => write!(f, "snapshot rejected: {error}"),
            Self::Learning(error) => write!(f, "learning rejected: {error}"),
            Self::AggregateSnapshot(error) => write!(f, "aggregate snapshot rejected: {error}"),
        }
    }
}

impl std::error::Error for SelfAwarenessError {}

impl From<MemoryError> for SelfAwarenessError {
    fn from(error: MemoryError) -> Self {
        Self::Memory(error)
    }
}
impl From<SelfModelError> for SelfAwarenessError {
    fn from(error: SelfModelError) -> Self {
        Self::SelfModel(error)
    }
}
impl From<SnapshotError> for SelfAwarenessError {
    fn from(error: SnapshotError) -> Self {
        Self::Snapshot(error)
    }
}
impl From<LearningError> for SelfAwarenessError {
    fn from(error: LearningError) -> Self {
        Self::Learning(error)
    }
}
impl From<AggregateSnapshotError> for SelfAwarenessError {
    fn from(error: AggregateSnapshotError) -> Self {
        Self::AggregateSnapshot(error)
    }
}

/// One user turn: classified signals, then optional model-inferred signals.
#[derive(Clone, Debug, PartialEq)]
pub struct UserTurn {
    pub signals: Vec<UserSignal>,
    pub model_signals: Vec<UserSignal>,
    pub model_weight: f64,
}

impl Default for UserTurn {
    fn default() -> Self {
        Self {
            signals: Vec::new(),
            model_signals: Vec::new(),
            model_weight: DEFAULT_MODEL_SIGNAL_WEIGHT,
        }
    }
}

/// Emotions selected for the character's reply and their shared intensity.
#[derive(Clone, Debug, PartialEq)]
pub struct ReplyObservation {
    pub emotions: Vec<String>,
    pub intensity: f64,
}

/// Read-only projection for adapters. Capability lists are grouped by validated evidence
/// status, so inferred or unknown facts can never appear under `verified_capabilities`.
#[derive(Clone, Debug, PartialEq)]
pub struct SelfAwarenessView {
    pub character_id: CharacterId,
    pub display_name: String,
    pub identity_version: u32,
    pub emotional_state_json: String,
    pub verified_capabilities: Vec<String>,
    pub inferred_capabilities: Vec<String>,
    pub unknown_capabilities: Vec<String>,
    pub limits: Vec<String>,
    pub active_reflection: Option<ReflectionHint>,
    pub memory_count: usize,
}

#[derive(Default)]
pub struct SelfAwarenessRuntime {
    registry: CharacterRegistry,
}

fn check_time(now: f64) -> Result<(), SelfAwarenessError> {
    if now.is_finite() && now >= 0.0 && now < i64::MAX as f64 {
        Ok(())
    } else {
        Err(SelfAwarenessError::InvalidTimestamp)
    }
}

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
        for signal in signals.iter().take(2) {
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

    fn state(&self, id: &CharacterId) -> Result<&CharacterState, SelfAwarenessError> {
        self.registry
            .get(id)
            .ok_or(SelfAwarenessError::UnknownCharacter)
    }

    fn state_mut(&mut self, id: &CharacterId) -> Result<&mut CharacterState, SelfAwarenessError> {
        self.registry
            .get_mut(id)
            .ok_or(SelfAwarenessError::UnknownCharacter)
    }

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
        let text: String = text.trim().chars().take(280).collect();
        if text.is_empty() {
            return Ok(None);
        }
        let (memory_kind, signal_value) = match kind {
            "interaction" => {
                let parsed = match signal {
                    Some(value) => Some(
                        UserSignal::parse(value)
                            .ok_or(SelfAwarenessError::Emotion("memory projection is invalid".to_owned()))?,
                    ),
                    None => None,
                };
                (MemoryKind::Interaction, parsed)
            }
            "kira_emotion" if signal.is_none() => (MemoryKind::CharacterEmotion, None),
            _ => return Err(SelfAwarenessError::Memory(MemoryError::InvalidRecord)),
        };
        let provenance = match memory_kind {
            MemoryKind::Interaction => {
                MemoryProvenance::UserInteraction { signal: signal_value }
            },
            MemoryKind::CharacterEmotion => MemoryProvenance::CharacterReply,
        };
        let created_at = now.floor() as i64;
        let existing = self.state(id)?
            .all_emotional_memories(id, created_at)?
            .into_iter()
            .filter(|memory| {
                memory.kind == memory_kind
                    && memory.provenance == provenance
                    && memory.text == text
            })
            .max_by_key(|memory| memory.reinforced_at);
        if let Some(memory) = existing {
            return Ok(Some(EmotionEventPayload::MemoryReinforced {
                memory_id: memory.id,
                impact_delta: 4.0,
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
            impact.clamp(0.0, 100.0),
            created_at,
            signal_value,
        )?;
        Ok(Some(EmotionEventPayload::MemoryCreated { memory }))
    }

    /// Record explicit user-confirmed capability evidence atomically in the character's self-model.
    pub fn record_user_confirmed_capability(
        &mut self,
        id: &CharacterId,
        capability: &str,
        evidence_id: &str,
        now: f64,
        confidence: f64,
        limit: Option<&str>,
        correction: bool,
    ) -> Result<String, SelfAwarenessError> {
        check_time(now)?;
        if !confidence.is_finite() || !(0.0..=1.0).contains(&confidence) || confidence == 0.0 {
            return Err(SelfAwarenessError::SelfModel(SelfModelError::InvalidCapability));
        }
        let name: String = capability.split_whitespace().collect::<Vec<_>>().join(" ")
            .chars().take(64).collect();
        let key = evidence_id.trim();
        let description: String = limit.unwrap_or("").split_whitespace()
            .collect::<Vec<_>>().join(" ").chars().take(180).collect();
        if name.is_empty() || key.is_empty() || key.len() > 96 {
            return Err(SelfAwarenessError::SelfModel(SelfModelError::InvalidEvidence));
        }
        let whole = now.floor() as i64;
        let mut model = self.state(id)?.self_model(id)?.clone();
        if model.evidence.iter().any(|item| item.id == key) {
            return Err(SelfAwarenessError::SelfModel(SelfModelError::DuplicateEvidence));
        }
        model.record_evidence(CapabilityEvidence {
            id: key.to_owned(),
            source: EvidenceSource::UserConfirmation,
            observed_at: whole,
        }, whole)?;
        let mut evidence_ids = model.capabilities.iter()
            .find(|item| item.capability.eq_ignore_ascii_case(&name))
            .map(|item| item.evidence_ids.clone()).unwrap_or_default();
        if !evidence_ids.iter().any(|saved| saved == key) {
            evidence_ids.push(key.to_owned());
        }
        if evidence_ids.len() > MAX_EVIDENCE_REFERENCES {
            let excess = evidence_ids.len() - MAX_EVIDENCE_REFERENCES;
            evidence_ids.drain(0..excess);
        }
        model.set_capability(CapabilityEstimate {
            capability: name.clone(),
            confidence,
            evidence_count: evidence_ids.len() as u32,
            evidence_status: EvidenceStatus::Verified,
            evidence_ids: evidence_ids.clone(),
            last_verified_at: whole,
        }, now)?;
        if !description.is_empty() {
            let mut limit_ids = model.limits.iter()
                .find(|item| item.capability.eq_ignore_ascii_case(&name)
                    && item.description.eq_ignore_ascii_case(&description))
                .map(|item| item.evidence_ids.clone()).unwrap_or_default();
            if !limit_ids.iter().any(|saved| saved == key) {
                limit_ids.push(key.to_owned());
            }
            if limit_ids.len() > MAX_EVIDENCE_REFERENCES {
                let excess = limit_ids.len() - MAX_EVIDENCE_REFERENCES;
                limit_ids.drain(0..excess);
            }
            model.set_limit(CapabilityLimit {
                capability: name.clone(),
                description: description.clone(),
                confidence,
                evidence_status: EvidenceStatus::Verified,
                evidence_ids: limit_ids,
                last_verified_at: whole,
            }, now)?;
        }
        if correction {
            model.record_verified_correction(id, &[key.to_owned()], whole)?;
        }
        self.state_mut(id)?.replace_self_model(id, model, now)?;
        Ok(serde_json::json!({
            "character_id": id.as_str(),
            "capability": name,
            "evidence_id": key,
            "verified": true,
            "limit_recorded": !description.is_empty(),
            "correction_recorded": correction
        }).to_string())
    }

    /// Canonicalize tool observations and reflection hints inside Rust for one character.
    /// The complete self-model update is staged and committed only after all evidence validates.
    pub fn observe_tool_evidence_json(
        &mut self,
        id: &CharacterId,
        tools_json: &str,
        hint_json: Option<&str>,
        now: f64,
    ) -> Result<String, SelfAwarenessError> {
        check_time(now)?;
        let tools_value: serde_json::Value = serde_json::from_str(tools_json)
            .map_err(|_| SelfAwarenessError::SelfModel(SelfModelError::InvalidModel))?;
        let tools_array = tools_value.as_array()
            .ok_or(SelfAwarenessError::SelfModel(SelfModelError::InvalidModel))?;
        let hint_value = match hint_json {
            Some(payload) => Some(serde_json::from_str::<serde_json::Value>(payload)
                .map_err(|_| SelfAwarenessError::SelfModel(SelfModelError::InvalidModel))?),
            None => None,
        };
        let read_confidence = |value: Option<&serde_json::Value>| -> Option<f64> {
            value.and_then(|item| item.as_f64()
                .or_else(|| item.as_str().and_then(|text| text.parse::<f64>().ok())))
        };
        let tools: Vec<crate::introspection::ToolEvidenceInput> = tools_array.iter()
            .filter_map(|item| item.as_object())
            .take(8)
            .map(|tool| crate::introspection::ToolEvidenceInput {
                status: tool.get("status").and_then(serde_json::Value::as_str).unwrap_or("").to_owned(),
                tool: tool.get("tool").and_then(serde_json::Value::as_str).unwrap_or("x").to_owned(),
                capability: tool.get("capability").and_then(serde_json::Value::as_str).unwrap_or("").to_owned(),
                confidence: read_confidence(tool.get("confidence")),
                limit: tool.get("limit").and_then(serde_json::Value::as_str).unwrap_or("").to_owned(),
                limit_confidence: read_confidence(tool.get("limit_confidence")),
            })
            .collect();
        let hint_text = hint_value.as_ref().and_then(|value| value.get("text"))
            .and_then(serde_json::Value::as_str).unwrap_or("");
        let hint_signature = hint_value.as_ref().and_then(|value| value.get("signature"))
            .and_then(serde_json::Value::as_str).unwrap_or("reply");

        let mut model = self.state(id)?.self_model(id)?.clone();
        let outcome = model.observe_tool_evidence(
            id, &tools, hint_text, hint_signature, now.floor() as i64,
        ).map_err(SelfAwarenessError::SelfModel)?;
        self.state_mut(id)?.replace_self_model(id, model, now)?;
        serde_json::to_string(&serde_json::json!({
            "evidence": outcome.evidence,
            "capabilities": outcome.capabilities,
            "limits": outcome.limits,
            "errors": outcome.errors,
            "hint": outcome.hint,
        })).map_err(|error| SelfAwarenessError::Emotion(error.to_string()))
    }

    /// Apply a user turn atomically; a rejected turn leaves the emotional state unchanged.
    pub fn observe_user_turn(
        &mut self,
        id: &CharacterId,
        turn: &UserTurn,
        now: f64,
    ) -> Result<(), SelfAwarenessError> {
        self.state_mut(id)?
            .emotional_engine_mut(id)?
            .observe_typed_turn(&turn.signals, &turn.model_signals, turn.model_weight, now)
            .map_err(SelfAwarenessError::Emotion)
    }

    pub fn observe_reply(
        &mut self,
        id: &CharacterId,
        reply: &ReplyObservation,
        now: f64,
    ) -> Result<(), SelfAwarenessError> {
        self.state_mut(id)?
            .emotional_engine_mut(id)?
            .observe_typed_reply(&reply.emotions, reply.intensity, now)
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
            .emotional_engine_mut(id)?
            .trigger_typed_event(event, detail, effects, now)
            .map_err(SelfAwarenessError::Emotion)
    }

    /// Advance one character's complete state (emotion, memory expiry, reflection expiry).
    pub fn advance(&mut self, id: &CharacterId, now: f64) -> Result<(), SelfAwarenessError> {
        self.state_mut(id)?.advance(id, now)?;
        Ok(())
    }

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

    /// Atomically replace a character's self-model after scope and evidence validation.
    pub fn replace_self_model(
        &mut self,
        id: &CharacterId,
        model: SelfModel,
        now: f64,
    ) -> Result<(), SelfAwarenessError> {
        Ok(self.state_mut(id)?.replace_self_model(id, model, now)?)
    }

    pub fn record_uncertainty(&mut self, id: &CharacterId) -> Result<u64, SelfAwarenessError> {
        Ok(self.state_mut(id)?.record_uncertainty(id)?)
    }

    pub fn record_error(
        &mut self,
        id: &CharacterId,
        evidence_ids: &[String],
        now: i64,
    ) -> Result<u64, SelfAwarenessError> {
        Ok(self.state_mut(id)?.record_error(id, evidence_ids, now)?)
    }

    pub fn record_verified_correction(
        &mut self,
        id: &CharacterId,
        evidence_ids: &[String],
        now: i64,
    ) -> Result<u64, SelfAwarenessError> {
        Ok(self
            .state_mut(id)?
            .record_verified_correction(id, evidence_ids, now)?)
    }

    pub fn publish_reflection(
        &mut self,
        id: &CharacterId,
        hint: ReflectionHint,
        now: i64,
    ) -> Result<(), SelfAwarenessError> {
        Ok(self.state_mut(id)?.publish_reflection(id, hint, now)?)
    }

    /// Advance to `now` and project one character's current state for adapters.
    pub fn view(
        &mut self,
        id: &CharacterId,
        now: f64,
    ) -> Result<SelfAwarenessView, SelfAwarenessError> {
        check_time(now)?;
        let state = self.state_mut(id)?;
        state.advance(id, now)?;
        let model = state.self_model(id)?;
        let mut view = SelfAwarenessView {
            character_id: id.clone(),
            display_name: state.profile().display_name.clone(),
            identity_version: state.profile().identity_version,
            emotional_state_json: state
                .emotional_engine(id)?
                .to_state_json()
                .map_err(SelfAwarenessError::Emotion)?,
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
        check_time(now)?;
        let view = self.view(id, now)?;
        let state: serde_json::Value = serde_json::from_str(&view.emotional_state_json)
            .map_err(|error| SelfAwarenessError::Emotion(error.to_string()))?;
        let learning: serde_json::Value = serde_json::from_str(&self.learning_json(id)?)
            .map_err(|error| SelfAwarenessError::Emotion(error.to_string()))?;
        let memories: serde_json::Value = serde_json::from_str(&self.memories_json(id, now)?)
            .map_err(|_| SelfAwarenessError::Memory(MemoryError::InvalidRecord))?;
        let recalled_records = self.recall_memories(id, query, now.floor() as i64, 4)?;
        let recalled = serde_json::to_value(recalled_records)
            .map_err(|_| SelfAwarenessError::Memory(MemoryError::InvalidRecord))?;
        let projection = crate::projection::build_production_snapshot(
            &state, &learning, memories, recalled, view.memory_count, now,
        ).map_err(SelfAwarenessError::Emotion)?;
        serde_json::to_string(&projection)
            .map_err(|error| SelfAwarenessError::Emotion(error.to_string()))
    }

    /// Read the one authoritative learning profile owned by CharacterState.
    pub fn learning_json(&self, id: &CharacterId) -> Result<String, SelfAwarenessError> {
        Ok(self.state(id)?.serialize_learning(id)?)
    }

    pub fn rollback_learning(
        &mut self,
        id: &CharacterId,
        version: u64,
        now: f64,
    ) -> Result<u64, SelfAwarenessError> {
        Ok(self.state_mut(id)?.rollback_learning(id, version, now)?)
    }

    pub fn restore_learning_json(
        &mut self,
        id: &CharacterId,
        payload: &str,
        now: f64,
    ) -> Result<(), SelfAwarenessError> {
        Ok(self.state_mut(id)?.restore_learning(id, payload, now)?)
    }

    /// Capture and restore the complete schema-v4 aggregate, including learning.
    pub fn aggregate_snapshot_json(
        &mut self,
        id: &CharacterId,
        now: f64,
    ) -> Result<String, SelfAwarenessError> {
        self.registry
            .aggregate_snapshot_json(id, now)
            .map_err(SelfAwarenessError::AggregateSnapshot)
    }

    pub fn restore_aggregate_json(
        &mut self,
        id: &CharacterId,
        payload: &str,
        now: f64,
    ) -> Result<(), SelfAwarenessError> {
        self.registry
            .restore_aggregate_json(id, payload, now)
            .map_err(SelfAwarenessError::AggregateSnapshot)
    }

    pub fn snapshot_json(
        &mut self,
        id: &CharacterId,
        now: f64,
    ) -> Result<String, SelfAwarenessError> {
        self.aggregate_snapshot_json(id, now)
    }

    /// Restore one character atomically; a snapshot for an unregistered ID installs a new state.
    pub fn restore_snapshot_json(
        &mut self,
        id: &CharacterId,
        payload: &str,
        now: f64,
    ) -> Result<(), SelfAwarenessError> {
        self.restore_aggregate_json(id, payload, now)
    }
}

#[cfg(test)]
mod model_signal_tests {
    use super::*;
    use crate::events::EventProvenance;

    fn profile(id: &str) -> CharacterProfile {
        CharacterProfile {
            id: CharacterId::new(id).unwrap(),
            display_name: id.to_owned(),
            identity_version: 1,
            baseline_traits: Default::default(),
        }
    }

    #[test]
    fn memory_event_preparation_builds_and_reinforces_records_in_rust() {
        let id = CharacterId::new("kira").unwrap();
        let mut runtime = SelfAwarenessRuntime::new();
        runtime.register(profile("kira"), 0.0).unwrap();

        let first = runtime.prepare_memory_event(
            &id, "interaction", "A meaningful user interaction", 0.0, 1.0, Some("down"),
        ).unwrap().unwrap();
        assert!(matches!(&first, EmotionEventPayload::MemoryCreated { .. }));
        runtime.apply_event(&EmotionEvent {
            event_id: "memory-create-1".into(),
            character_id: "kira".into(),
            occurred_at: 1.0,
            confidence: 1.0,
            provenance: EventProvenance::System,
            payload: first,
        }).unwrap();

        let second = runtime.prepare_memory_event(
            &id, "interaction", "A meaningful user interaction", 0.0, 2_592_000.0, Some("down"),
        ).unwrap().unwrap();
        match second {
            EmotionEventPayload::MemoryReinforced { impact_delta, .. } => {
                assert_eq!(impact_delta, 4.0);
            }
            _ => panic!("expected a native memory reinforcement event"),
        }
        assert!(runtime.prepare_memory_event(
            &id, "interaction", "   ", 16.0, 2.0, Some("down"),
        ).unwrap().is_none());
    }

    #[test]
    fn baseline_trait_reads_do_not_advance_emotional_runtime_time() {
        let id = CharacterId::new("kira").unwrap();
        let mut runtime = SelfAwarenessRuntime::new();
        runtime.register(profile("kira"), 100.0).unwrap();

        assert!(runtime.baseline_traits(&id).unwrap().is_empty());

        // A baseline read must not move the engine beyond this exact timestamp.
        runtime.advance(&id, 100.0).unwrap();
    }

    #[test]
    fn model_signal_filter_deduplicates_against_current_character_state_and_caps_two() {
        let id = CharacterId::new("kira").unwrap();
        let mut runtime = SelfAwarenessRuntime::new();
        runtime.register(profile("kira"), 0.0).unwrap();
        runtime.observe_user_turn(
            &id,
            &UserTurn {
                signals: vec![UserSignal::Down],
                model_signals: Vec::new(),
                model_weight: DEFAULT_MODEL_SIGNAL_WEIGHT,
            },
            1.0,
        ).unwrap();

        let result = runtime.unseen_model_signals(
            &id,
            &[
                UserSignal::Down,
                UserSignal::Stressed,
                UserSignal::Excited,
                UserSignal::Apology,
            ],
        ).unwrap();
        assert_eq!(result, vec![UserSignal::Stressed]);

        let capped = runtime.unseen_model_signals(
            &id,
            &[UserSignal::Stressed, UserSignal::Excited, UserSignal::Apology],
        ).unwrap();
        assert_eq!(capped, vec![UserSignal::Stressed, UserSignal::Excited]);
    }
}
