//! Canonical schema-v5 snapshot for the complete character aggregate.
//!
//! Schema v5 stores one versioned document: domain state is represented as JSON objects, never
//! JSON-encoded strings and never nested snapshot/envelope schemas. The v3/v4 readers below are
//! migration-only compatibility paths and are intentionally retained until the owner verifies
//! migration against real Kira, Ren and Mika data.
use crate::events::FeedbackCategory;
use crate::identity::CharacterId;
use crate::identity::CharacterProfile;
use crate::introspection::SelfModel;
use crate::learning::{LearningError, LearningPolicy, LearningState, LEARNING_SCHEMA};
use crate::memory::EmotionalMemory;
use crate::runtime::{CharacterRegistry, CharacterState};
use crate::snapshot::{clamp_future_timestamp_fields, CharacterSnapshot, SnapshotError, CHARACTER_SNAPSHOT_SCHEMA};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::fmt;

pub const AGGREGATE_SNAPSHOT_SCHEMA: u32 = 5;
const LEGACY_AGGREGATE_SNAPSHOT_SCHEMA: u32 = 4;
const FEEDBACK_CATEGORIES: [FeedbackCategory; 6] = [
    FeedbackCategory::DislikedTeasing,
    FeedbackCategory::LikedTeasing,
    FeedbackCategory::LikedSupport,
    FeedbackCategory::DislikedFormality,
    FeedbackCategory::LikedCuriosity,
    FeedbackCategory::AccuracyCorrection,
];

/// One complete character aggregate. All payload members are JSON values/objects, not encoded JSON.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AggregateSnapshot {
    pub schema_version: u32,
    pub character_id: CharacterId,
    pub captured_at: f64,
    pub profile: CharacterProfile,
    pub emotional_state: Value,
    pub runtime_config: Value,
    pub self_model: SelfModel,
    pub emotional_memories: Vec<EmotionalMemory>,
    pub learning: Value,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
struct LegacyAggregateV4 {
    schema_version: u32,
    character_id: CharacterId,
    captured_at: f64,
    snapshot: CharacterSnapshot,
    learning_json: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct DecodedAggregate {
    pub snapshot: CharacterSnapshot,
    pub learning_json: Option<String>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum AggregateSnapshotError {
    UnsupportedSchema,
    ScopeMismatch,
    InvalidTimestamp,
    Snapshot(SnapshotError),
    Learning(LearningError),
    Serialization(String),
}
impl fmt::Display for AggregateSnapshotError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnsupportedSchema => f.write_str("unsupported aggregate snapshot schema"),
            Self::ScopeMismatch => f.write_str("aggregate snapshot belongs to another character"),
            Self::InvalidTimestamp => {
                f.write_str("invalid, inconsistent or backwards aggregate snapshot timestamp")
            }
            Self::Snapshot(error) => write!(f, "{error}"),
            Self::Learning(error) => write!(f, "{error}"),
            Self::Serialization(error) => {
                write!(f, "aggregate snapshot serialization failed: {error}")
            }
        }
    }
}
impl std::error::Error for AggregateSnapshotError {}
impl From<SnapshotError> for AggregateSnapshotError {
    fn from(error: SnapshotError) -> Self {
        Self::Snapshot(error)
    }
}
impl From<LearningError> for AggregateSnapshotError {
    fn from(error: LearningError) -> Self {
        Self::Learning(error)
    }
}

pub(crate) fn progression_reference(
    state: &CharacterState,
    character_id: &CharacterId,
) -> Result<f64, AggregateSnapshotError> {
    let engine_at = state.emotional_engine(character_id)?.state_updated_at();
    let learning = state.learning(character_id)?;
    let learned_at = FEEDBACK_CATEGORIES
        .iter()
        .filter_map(|category| learning.evidence(*category))
        .filter_map(|record| record.last_at)
        .fold(learning.revision().created_at, f64::max);
    Ok(engine_at.max(learned_at))
}
impl AggregateSnapshot {
    fn repair_future_timestamps(&mut self, now: f64) -> Result<(), AggregateSnapshotError> {
        let engine_at = self.emotional_state.get("updated_at")
            .and_then(Value::as_f64)
            .filter(|value| value.is_finite() && *value >= 0.0)
            .unwrap_or(self.captured_at);
        self.captured_at = self.captured_at.max(engine_at).min(now);
        let ceiling = self.captured_at;
        clamp_future_timestamp_fields(&mut self.emotional_state, ceiling);
        if let Some(object) = self.emotional_state.as_object_mut() {
            let number = serde_json::Number::from_f64(ceiling)
                .ok_or(AggregateSnapshotError::InvalidTimestamp)?;
            object.insert("updated_at".to_owned(), Value::Number(number));
        }
        clamp_future_timestamp_fields(&mut self.runtime_config, ceiling);
        clamp_future_timestamp_fields(&mut self.learning, ceiling);
        let mut self_model = serde_json::to_value(&self.self_model)
            .map_err(|error| AggregateSnapshotError::Serialization(error.to_string()))?;
        clamp_future_timestamp_fields(&mut self_model, ceiling);
        self.self_model = serde_json::from_value(self_model)
            .map_err(|error| AggregateSnapshotError::Serialization(error.to_string()))?;
        let mut memories = serde_json::to_value(&self.emotional_memories)
            .map_err(|error| AggregateSnapshotError::Serialization(error.to_string()))?;
        clamp_future_timestamp_fields(&mut memories, ceiling);
        self.emotional_memories = serde_json::from_value(memories)
            .map_err(|error| AggregateSnapshotError::Serialization(error.to_string()))?;
        Ok(())
    }

    fn flatten_learning_payload(
        payload: &str,
        expected_id: &CharacterId,
    ) -> Result<Value, AggregateSnapshotError> {
        let mut value: Value = serde_json::from_str(payload)
            .map_err(|error| AggregateSnapshotError::Serialization(error.to_string()))?;
        let object = value.as_object_mut().ok_or_else(|| {
            AggregateSnapshotError::Serialization("learning payload must be an object".to_owned())
        })?;
        if object
            .remove("schema_version")
            .and_then(|version| version.as_u64())
            != Some(u64::from(LEARNING_SCHEMA))
        {
            return Err(AggregateSnapshotError::UnsupportedSchema);
        }
        if object.get("character_id").and_then(Value::as_str) != Some(expected_id.as_str()) {
            return Err(AggregateSnapshotError::ScopeMismatch);
        }
        object.remove("character_id");
        Ok(value)
    }

    fn expand_learning_payload(&self) -> Result<String, AggregateSnapshotError> {
        let mut value = self.learning.clone();
        let object = value.as_object_mut().ok_or_else(|| {
            AggregateSnapshotError::Serialization(
                "aggregate learning member must be an object".to_owned(),
            )
        })?;
        if object.contains_key("schema_version") || object.contains_key("character_id") {
            return Err(AggregateSnapshotError::UnsupportedSchema);
        }
        object.insert("schema_version".to_owned(), Value::from(LEARNING_SCHEMA));
        object.insert(
            "character_id".to_owned(),
            Value::from(self.character_id.as_str()),
        );
        serde_json::to_string(&value)
            .map_err(|error| AggregateSnapshotError::Serialization(error.to_string()))
    }

    fn from_legacy_parts(
        snapshot: CharacterSnapshot,
        learning: Value,
    ) -> Result<Self, AggregateSnapshotError> {
        let emotional_state: Value = serde_json::from_str(&snapshot.emotional_engine_json)
            .map_err(|error| AggregateSnapshotError::Serialization(error.to_string()))?;
        let runtime_config: Value = serde_json::from_str(&snapshot.runtime_config_json)
            .map_err(|error| AggregateSnapshotError::Serialization(error.to_string()))?;
        Ok(Self {
            schema_version: AGGREGATE_SNAPSHOT_SCHEMA,
            character_id: snapshot.character_id,
            captured_at: snapshot.captured_at,
            profile: snapshot.profile,
            emotional_state,
            runtime_config,
            self_model: snapshot.self_model,
            emotional_memories: snapshot.emotional_memories,
            learning,
        })
    }

    fn to_legacy_snapshot(&self) -> Result<CharacterSnapshot, AggregateSnapshotError> {
        let snapshot = CharacterSnapshot {
            schema_version: CHARACTER_SNAPSHOT_SCHEMA,
            character_id: self.character_id.clone(),
            profile: self.profile.clone(),
            captured_at: self.captured_at,
            emotional_engine_json: serde_json::to_string(&self.emotional_state)
                .map_err(|error| AggregateSnapshotError::Serialization(error.to_string()))?,
            runtime_config_json: serde_json::to_string(&self.runtime_config)
                .map_err(|error| AggregateSnapshotError::Serialization(error.to_string()))?,
            self_model: self.self_model.clone(),
            emotional_memories: self.emotional_memories.clone(),
        };
        snapshot.validate_for(&self.character_id, self.captured_at)?;
        Ok(snapshot)
    }

    pub fn capture(
        state: &mut CharacterState,
        character_id: &CharacterId,
        now: f64,
    ) -> Result<Self, AggregateSnapshotError> {
        if !now.is_finite() || now < 0.0 {
            return Err(AggregateSnapshotError::InvalidTimestamp);
        }
        let effective_now = now.max(progression_reference(state, character_id)?);
        let snapshot = state.snapshot(character_id, effective_now)?;
        let learning =
            Self::flatten_learning_payload(&state.serialize_learning(character_id)?, character_id)?;
        Self::from_legacy_parts(snapshot, learning)
    }

    pub fn to_json(&self) -> Result<String, AggregateSnapshotError> {
        if self.schema_version != AGGREGATE_SNAPSHOT_SCHEMA {
            return Err(AggregateSnapshotError::UnsupportedSchema);
        }
        self.to_legacy_snapshot()?;
        let learning_json = self.expand_learning_payload()?;
        Self::validate_learning_payload(&self.to_legacy_snapshot()?, &learning_json)?;
        serde_json::to_string(self)
            .map_err(|error| AggregateSnapshotError::Serialization(error.to_string()))
    }

    pub fn decode(
        payload: &str,
        expected_id: &CharacterId,
        now: f64,
    ) -> Result<DecodedAggregate, AggregateSnapshotError> {
        if !now.is_finite() || now < 0.0 || now >= i64::MAX as f64 {
            return Err(AggregateSnapshotError::InvalidTimestamp);
        }
        let value: Value = serde_json::from_str(payload)
            .map_err(|error| AggregateSnapshotError::Serialization(error.to_string()))?;
        let captured_at = value
            .get("captured_at")
            .or_else(|| value.get("snapshot").and_then(|snapshot| snapshot.get("captured_at")))
            .and_then(Value::as_f64);
        let decode_now = captured_at
            .filter(|captured| {
                captured.is_finite()
                    && *captured > now
                    && *captured - now
                        <= crate::persistence::RESTORE_CLOCK_SKEW_TOLERANCE_SECONDS
            })
            .unwrap_or(now);
        match value.get("schema_version").and_then(Value::as_u64) {
            Some(version) if version == u64::from(CHARACTER_SNAPSHOT_SCHEMA) => {
                let snapshot = CharacterSnapshot::from_json(payload, expected_id, decode_now)?;
                Ok(DecodedAggregate {
                    snapshot,
                    learning_json: None,
                })
            }
            Some(version) if version == u64::from(LEGACY_AGGREGATE_SNAPSHOT_SCHEMA) => {
                Self::decode_legacy_v4(value, expected_id, decode_now)
            }
            Some(version) if version == u64::from(AGGREGATE_SNAPSHOT_SCHEMA) => {
                Self::decode_v5(value, expected_id, decode_now)
            }
            _ => Err(AggregateSnapshotError::UnsupportedSchema),
        }
    }

    fn decode_legacy_v4(
        value: Value,
        expected_id: &CharacterId,
        now: f64,
    ) -> Result<DecodedAggregate, AggregateSnapshotError> {
        let mut legacy: LegacyAggregateV4 = serde_json::from_value(value)
            .map_err(|error| AggregateSnapshotError::Serialization(error.to_string()))?;
        if &legacy.character_id != expected_id || &legacy.snapshot.character_id != expected_id {
            return Err(AggregateSnapshotError::ScopeMismatch);
        }
        if legacy.snapshot.schema_version != CHARACTER_SNAPSHOT_SCHEMA
            || !legacy.captured_at.is_finite()
            || (legacy.captured_at - legacy.snapshot.captured_at).abs() > 1e-6
        {
            return Err(AggregateSnapshotError::InvalidTimestamp);
        }
        legacy.snapshot.repair_future_timestamps(now)?;
        legacy.snapshot.repair_invalid_self_model(expected_id);
        legacy.captured_at = legacy.snapshot.captured_at;
        let mut learning: Value = serde_json::from_str(&legacy.learning_json)
            .map_err(|error| AggregateSnapshotError::Serialization(error.to_string()))?;
        clamp_future_timestamp_fields(&mut learning, legacy.captured_at);
        legacy.learning_json = serde_json::to_string(&learning)
            .map_err(|error| AggregateSnapshotError::Serialization(error.to_string()))?;
        legacy.snapshot.validate_for(expected_id, now)?;
        Self::validate_learning_payload(&legacy.snapshot, &legacy.learning_json)?;
        Ok(DecodedAggregate {
            snapshot: legacy.snapshot,
            learning_json: Some(legacy.learning_json),
        })
    }

    fn decode_v5(
        value: Value,
        expected_id: &CharacterId,
        now: f64,
    ) -> Result<DecodedAggregate, AggregateSnapshotError> {
        let mut aggregate: Self = serde_json::from_value(value)
            .map_err(|error| AggregateSnapshotError::Serialization(error.to_string()))?;
        if &aggregate.character_id != expected_id {
            return Err(AggregateSnapshotError::ScopeMismatch);
        }
        if !now.is_finite() || now < 0.0 || now >= i64::MAX as f64
            || !aggregate.captured_at.is_finite() || aggregate.captured_at < 0.0
        {
            return Err(AggregateSnapshotError::InvalidTimestamp);
        }
        aggregate.repair_future_timestamps(now)?;
        let (self_model, _repaired) = aggregate
            .self_model
            .clone()
            .repair_for_restore(expected_id, aggregate.captured_at);
        aggregate.self_model = self_model;
        let snapshot = aggregate.to_legacy_snapshot()?;
        let learning_json = aggregate.expand_learning_payload()?;
        Self::validate_learning_payload(&snapshot, &learning_json)?;
        Ok(DecodedAggregate {
            snapshot,
            learning_json: Some(learning_json),
        })
    }

    fn validate_learning_payload(
        snapshot: &CharacterSnapshot,
        payload: &str,
    ) -> Result<(), AggregateSnapshotError> {
        let policy = LearningPolicy {
            max_offset: 1.0,
            max_history: 64,
            ..LearningPolicy::default()
        };
        let mut scratch = LearningState::new(
            snapshot.character_id.clone(),
            &snapshot.profile.baseline_traits,
            policy,
        )?;
        scratch.restore_json(&snapshot.character_id, payload, snapshot.captured_at)?;
        Ok(())
    }

    pub fn restore_into(
        state: &mut CharacterState,
        character_id: &CharacterId,
        decoded: DecodedAggregate,
        now: f64,
    ) -> Result<(), AggregateSnapshotError> {
        if !now.is_finite() || now < 0.0 {
            return Err(AggregateSnapshotError::InvalidTimestamp);
        }
        let effective_now = now.max(progression_reference(state, character_id)?);
        if let Some(payload) = &decoded.learning_json {
            let mut scratch = state.learning(character_id)?.clone();
            scratch.restore_json(character_id, payload, effective_now)?;
        }
        let DecodedAggregate {
            snapshot,
            learning_json,
        } = decoded;
        state.restore_snapshot(character_id, snapshot, effective_now)?;
        if let Some(payload) = &learning_json {
            state.restore_learning(character_id, payload, effective_now)?;
        }
        Ok(())
    }
}

impl CharacterRegistry {
    pub fn aggregate_snapshot_json(
        &mut self,
        id: &CharacterId,
        now: f64,
    ) -> Result<String, AggregateSnapshotError> {
        let state = self.get_mut(id).ok_or(AggregateSnapshotError::Snapshot(
            SnapshotError::MissingCharacter,
        ))?;
        AggregateSnapshot::capture(state, id, now)?.to_json()
    }

    pub fn restore_aggregate_json(
        &mut self,
        id: &CharacterId,
        payload: &str,
        now: f64,
    ) -> Result<(), AggregateSnapshotError> {
        // Never let timestamp repair move recorded progression backwards: decode against the
        // later of the caller's clock and the live character's progression reference.
        let decode_now = match self.get(id) {
            Some(state) if now.is_finite() && now >= 0.0 => {
                now.max(progression_reference(state, id)?)
            }
            _ => now,
        };
        let decoded = AggregateSnapshot::decode(payload, id, decode_now)?;
        // The decoder only preserves a future capture timestamp when it is within the
        // explicit local clock-skew allowance. Carry that exact ceiling through the
        // remainder of the restore transaction.
        let restore_now = now.max(decoded.snapshot.captured_at);
        if self.get(id).is_some() {
            let state = self.get_mut(id).ok_or(AggregateSnapshotError::Snapshot(
                SnapshotError::MissingCharacter,
            ))?;
            return AggregateSnapshot::restore_into(state, id, decoded, restore_now);
        }
        let DecodedAggregate {
            snapshot,
            learning_json,
        } = decoded;
        let mut state = CharacterState::from_snapshot(id, snapshot, restore_now)?;
        if let Some(payload) = &learning_json {
            state.restore_learning(id, payload, restore_now)?;
        }
        self.insert(state)?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::identity::CharacterProfile;
    use std::collections::BTreeMap;

    #[test]
    fn canonical_snapshot_is_flat_schema_v5_and_round_trips() {
        let id = CharacterId::new("kira").unwrap();
        let profile = CharacterProfile {
            id: id.clone(),
            display_name: "Kira".to_owned(),
            identity_version: 1,
            baseline_traits: BTreeMap::new(),
        };
        let mut state = CharacterState::new(profile).unwrap();
        let aggregate = AggregateSnapshot::capture(&mut state, &id, 100.0).unwrap();
        let encoded = aggregate.to_json().unwrap();
        let value: Value = serde_json::from_str(&encoded).unwrap();

        assert_eq!(value["schema_version"].as_u64(), Some(5));
        assert!(value["emotional_state"].is_object());
        assert!(value["runtime_config"].is_object());
        assert!(value["learning"].is_object());
        assert!(value["learning"].get("schema_version").is_none());
        assert!(value["learning"].get("character_id").is_none());
        assert!(value.get("snapshot").is_none());
        assert!(value.get("learning_json").is_none());

        let decoded = AggregateSnapshot::decode(&encoded, &id, 100.0).unwrap();
        let mut restored = CharacterState::new(CharacterProfile {
            id: id.clone(),
            display_name: "Kira".to_owned(),
            identity_version: 1,
            baseline_traits: BTreeMap::new(),
        })
        .unwrap();
        AggregateSnapshot::restore_into(&mut restored, &id, decoded, 100.0).unwrap();
        assert_eq!(
            restored.emotional_state_json(&id).unwrap(),
            state.emotional_state_json(&id).unwrap(),
        );
        assert_eq!(
            restored.serialize_learning(&id).unwrap(),
            state.serialize_learning(&id).unwrap(),
        );
    }

    #[test]
    fn legacy_v3_snapshot_is_readable_during_migration_window() {
        let id = CharacterId::new("mika").unwrap();
        let profile = CharacterProfile {
            id: id.clone(),
            display_name: "Mika".to_owned(),
            identity_version: 1,
            baseline_traits: BTreeMap::new(),
        };
        let mut state = CharacterState::new(profile).unwrap();
        let snapshot = state.snapshot(&id, 40.0).unwrap();
        let payload = serde_json::to_string(&snapshot).unwrap();
        let decoded = AggregateSnapshot::decode(&payload, &id, 40.0).unwrap();
        assert_eq!(decoded.snapshot.character_id, id);
        assert!(decoded.learning_json.is_none());
    }

    #[test]
    fn legacy_v4_envelope_is_readable_during_migration_window() {
        let id = CharacterId::new("ren").unwrap();
        let profile = CharacterProfile {
            id: id.clone(),
            display_name: "Ren".to_owned(),
            identity_version: 1,
            baseline_traits: BTreeMap::new(),
        };
        let mut state = CharacterState::new(profile).unwrap();
        let current = AggregateSnapshot::capture(&mut state, &id, 50.0).unwrap();
        let legacy = serde_json::json!({
            "schema_version": 4,
            "character_id": id.as_str(),
            "captured_at": current.captured_at,
            "snapshot": current.to_legacy_snapshot().unwrap(),
            "learning_json": current.expand_learning_payload().unwrap(),
        });
        let decoded = AggregateSnapshot::decode(&legacy.to_string(), &id, 50.0).unwrap();
        assert!(decoded.learning_json.is_some());
        assert_eq!(decoded.snapshot.character_id, id);
    }
    #[test]
    fn restore_preserves_only_bounded_sub_millisecond_clock_skew() {
        let id = CharacterId::new("kira").unwrap();
        let profile = CharacterProfile {
            id: id.clone(),
            display_name: "Kira".to_owned(),
            identity_version: 1,
            baseline_traits: BTreeMap::new(),
        };
        let mut state = CharacterState::new(profile).unwrap();
        let mut aggregate = AggregateSnapshot::capture(&mut state, &id, 100.0).unwrap();
        aggregate.captured_at = 100.0005;
        aggregate.emotional_state["updated_at"] = Value::from(100.0005);

        let payload = serde_json::to_string(&aggregate).unwrap();
        let decoded = AggregateSnapshot::decode(&payload, &id, 100.0).unwrap();
        assert_eq!(decoded.snapshot.captured_at, 100.0005);
        let engine: Value = serde_json::from_str(&decoded.snapshot.emotional_engine_json).unwrap();
        assert_eq!(engine["updated_at"].as_f64(), Some(100.0005));

        aggregate.captured_at = 100.01;
        aggregate.emotional_state["updated_at"] = Value::from(100.01);
        let too_far = serde_json::to_string(&aggregate).unwrap();
        let decoded = AggregateSnapshot::decode(&too_far, &id, 100.0).unwrap();
        assert_eq!(decoded.snapshot.captured_at, 100.0);
        let engine: Value = serde_json::from_str(&decoded.snapshot.emotional_engine_json).unwrap();
        assert_eq!(engine["updated_at"].as_f64(), Some(100.0));
    }

    #[test]
    fn future_snapshot_capture_and_engine_timestamps_are_repaired_on_decode() {
        let id = CharacterId::new("kira").unwrap();
        let profile = CharacterProfile {
            id: id.clone(),
            display_name: "Kira".to_owned(),
            identity_version: 1,
            baseline_traits: BTreeMap::new(),
        };
        let mut state = CharacterState::new(profile).unwrap();
        let mut aggregate = AggregateSnapshot::capture(&mut state, &id, 100.0).unwrap();
        aggregate.captured_at = 500.0;
        aggregate.emotional_state["updated_at"] = Value::from(500.0);
        aggregate.emotional_state["last_interaction"] = Value::from(500.0);

        let decoded = AggregateSnapshot::decode(
            &serde_json::to_string(&aggregate).unwrap(),
            &id,
            200.0,
        )
        .unwrap();
        assert_eq!(decoded.snapshot.captured_at, 200.0);
        let engine: Value = serde_json::from_str(&decoded.snapshot.emotional_engine_json).unwrap();
        assert_eq!(engine["updated_at"].as_f64(), Some(200.0));
        assert_eq!(engine["last_interaction"].as_f64(), Some(200.0));
    }

}
