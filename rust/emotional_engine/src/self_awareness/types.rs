//! Public DTOs and error types for the self-awareness facade.
use crate::aggregate_snapshot::AggregateSnapshotError;
use crate::events::UserSignal;
use crate::identity::CharacterId;
use crate::introspection::{ReflectionHint, SelfModelError};
use crate::learning::LearningError;
use crate::memory::MemoryError;
use crate::snapshot::SnapshotError;
use crate::policy::DEFAULT_MODEL_SIGNAL_WEIGHT;
use std::fmt;

/// Mirrors the Python-visible defaults of `on_model_signals` and `observe_reply`.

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

