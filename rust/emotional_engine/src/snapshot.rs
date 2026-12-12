//! Versioned, character-scoped snapshots for complete self-state recovery.
use crate::identity::{CharacterId, CharacterProfile};
use crate::introspection::SelfModel;
use crate::memory::{EmotionalMemory, EmotionalMemoryStore, MAX_MEMORIES};
use crate::EmotionalEngine;
use serde::{Deserialize, Serialize};
use serde_json::{Number, Value};
use std::fmt;

pub const CHARACTER_SNAPSHOT_SCHEMA: u32 = 3;

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct CharacterSnapshot {
    pub schema_version: u32,
    pub character_id: CharacterId,
    pub profile: CharacterProfile,
    pub captured_at: f64,
    pub emotional_engine_json: String,
    pub runtime_config_json: String,
    pub self_model: SelfModel,
    pub emotional_memories: Vec<EmotionalMemory>,
}

/// Repair timestamp-shaped fields only; duration and counter values remain untouched.
pub(crate) fn clamp_future_timestamp_fields(value: &mut Value, ceiling: f64) {
    match value {
        Value::Object(object) => {
            for (key, child) in object.iter_mut() {
                let is_timestamp = key == "at" || key == "timestamp" || key == "last_interaction"
                    || (key.ends_with("_at") && !key.starts_with("expires"));
                let future = child.as_number()
                    .and_then(|number| number.as_f64())
                    .map_or(false, |timestamp| timestamp > ceiling);
                if is_timestamp && future {
                    let replacement = if child.as_i64().is_some() {
                        Some(Number::from(ceiling.floor() as i64))
                    } else {
                        Number::from_f64(ceiling)
                    };
                    if let Some(number) = replacement {
                        *child = Value::Number(number);
                    }
                } else {
                    clamp_future_timestamp_fields(child, ceiling);
                }
            }
        }
        Value::Array(items) => {
            for child in items {
                clamp_future_timestamp_fields(child, ceiling);
            }
        }
        _ => {}
    }
}

impl CharacterSnapshot {
    /// Repair a future wall-clock checkpoint before normal validation/restore.
    pub(crate) fn repair_future_timestamps(&mut self, now: f64) -> Result<(), SnapshotError> {
        if !now.is_finite() || now < 0.0 || now >= i64::MAX as f64
            || !self.captured_at.is_finite() || self.captured_at < 0.0
        {
            return Err(SnapshotError::InvalidTimestamp);
        }
        let mut engine: Value = serde_json::from_str(&self.emotional_engine_json)
            .map_err(|error| SnapshotError::Serialization(error.to_string()))?;
        let engine_at = engine.get("updated_at")
            .and_then(Value::as_f64)
            .filter(|value| value.is_finite() && *value >= 0.0)
            .unwrap_or(self.captured_at);
        let repaired_at = self.captured_at.max(engine_at).min(now);
        self.captured_at = repaired_at;
        clamp_future_timestamp_fields(&mut engine, repaired_at);
        if let Some(object) = engine.as_object_mut() {
            let number = Number::from_f64(repaired_at).ok_or(SnapshotError::InvalidTimestamp)?;
            object.insert("updated_at".to_owned(), Value::Number(number));
        }
        self.emotional_engine_json = serde_json::to_string(&engine)
            .map_err(|error| SnapshotError::Serialization(error.to_string()))?;

        let mut runtime_config: Value = serde_json::from_str(&self.runtime_config_json)
            .map_err(|error| SnapshotError::Serialization(error.to_string()))?;
        clamp_future_timestamp_fields(&mut runtime_config, repaired_at);
        self.runtime_config_json = serde_json::to_string(&runtime_config)
            .map_err(|error| SnapshotError::Serialization(error.to_string()))?;

        let mut self_model = serde_json::to_value(&self.self_model)
            .map_err(|error| SnapshotError::Serialization(error.to_string()))?;
        clamp_future_timestamp_fields(&mut self_model, repaired_at);
        self.self_model = serde_json::from_value(self_model)
            .map_err(|error| SnapshotError::Serialization(error.to_string()))?;

        let mut memories = serde_json::to_value(&self.emotional_memories)
            .map_err(|error| SnapshotError::Serialization(error.to_string()))?;
        clamp_future_timestamp_fields(&mut memories, repaired_at);
        self.emotional_memories = serde_json::from_value(memories)
            .map_err(|error| SnapshotError::Serialization(error.to_string()))?;
        Ok(())
    }

    /// Reset only a corrupt self-model while preserving the rest of a recoverable snapshot.
    pub(crate) fn repair_invalid_self_model(
        &mut self,
        expected_id: &CharacterId,
    ) -> bool {
        let (model, repaired) = self
            .self_model
            .clone()
            .repair_for_restore(expected_id, self.captured_at);
        self.self_model = model;
        repaired
    }

    pub fn to_json(&self) -> Result<String, SnapshotError> {
        self.validate_for(&self.character_id, self.captured_at)?;
        if !self.self_model.validate_at_time(self.captured_at) {
            return Err(SnapshotError::InvalidSelfModel);
        }
        serde_json::to_string(self).map_err(|error| SnapshotError::Serialization(error.to_string()))
    }

    pub fn from_json(
        payload: &str,
        expected_id: &CharacterId,
        now: f64,
    ) -> Result<Self, SnapshotError> {
        let mut snapshot: Self = serde_json::from_str(payload)
            .map_err(|error| SnapshotError::Serialization(error.to_string()))?;
        snapshot.repair_future_timestamps(now)?;
        snapshot.repair_invalid_self_model(expected_id);
        snapshot.validate_for(expected_id, now)?;
        Ok(snapshot)
    }

    pub fn validate_for(&self, expected_id: &CharacterId, now: f64) -> Result<(), SnapshotError> {
        if !now.is_finite()
            || now < 0.0
            || now >= i64::MAX as f64
            || !self.captured_at.is_finite()
            || self.captured_at < 0.0
            || self.captured_at > now
        {
            return Err(SnapshotError::InvalidTimestamp);
        }
        if self.schema_version != CHARACTER_SNAPSHOT_SCHEMA {
            return Err(SnapshotError::UnsupportedSchema);
        }
        if &self.character_id != expected_id || self.profile.id != self.character_id {
            return Err(SnapshotError::ScopeMismatch);
        }
        self.profile
            .validate()
            .map_err(|_| SnapshotError::InvalidProfile)?;
        if !self.self_model.validate_for(expected_id, self.captured_at) {
            return Err(SnapshotError::InvalidSelfModel);
        }
        let engine = EmotionalEngine::from_snapshot_parts(
            &self.emotional_engine_json,
            &self.runtime_config_json,
            self.captured_at,
        )
        .map_err(SnapshotError::InvalidEmotionalState)?;
        if (engine.state_updated_at() - self.captured_at).abs() > 1e-6 {
            return Err(SnapshotError::StateTimestampMismatch);
        }
        if self.emotional_memories.len() > MAX_MEMORIES {
            return Err(SnapshotError::InvalidMemories(
                "snapshot exceeds memory capacity".to_string(),
            ));
        }
        let mut memories = EmotionalMemoryStore::new(self.character_id.clone());
        let payload = serde_json::to_string(&self.emotional_memories)
            .map_err(|error| SnapshotError::Serialization(error.to_string()))?;
        memories
            .restore_json(
                &self.character_id,
                &payload,
                self.captured_at.floor() as i64,
            )
            .map_err(|error| SnapshotError::InvalidMemories(error.to_string()))?;
        Ok(())
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum SnapshotError {
    ScopeMismatch,
    InvalidTimestamp,
    StateTimestampMismatch,
    UnsupportedSchema,
    InvalidProfile,
    InvalidSelfModel,
    MissingCharacter,
    IdentityChanged,
    DuplicateCharacter,
    InvalidEmotionalState(String),
    InvalidMemories(String),
    Serialization(String),
}

impl fmt::Display for SnapshotError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::ScopeMismatch => f.write_str("character snapshot scope mismatch"),
            Self::InvalidTimestamp => f.write_str("invalid or backwards snapshot timestamp"),
            Self::StateTimestampMismatch => {
                f.write_str("snapshot capture time does not match engine state time")
            }
            Self::UnsupportedSchema => f.write_str("unsupported character snapshot schema"),
            Self::InvalidProfile => f.write_str("invalid character profile in snapshot"),
            Self::InvalidSelfModel => f.write_str("invalid self-model in snapshot"),
            Self::MissingCharacter => f.write_str("character does not exist in registry"),
            Self::IdentityChanged => {
                f.write_str("snapshot cannot change an existing character identity")
            }
            Self::DuplicateCharacter => {
                f.write_str("character registry already contains this character ID")
            }
            Self::InvalidEmotionalState(error) => write!(f, "invalid emotional state: {error}"),
            Self::InvalidMemories(error) => write!(f, "invalid emotional memories: {error}"),
            Self::Serialization(error) => write!(f, "snapshot serialization failed: {error}"),
        }
    }
}

impl std::error::Error for SnapshotError {}
