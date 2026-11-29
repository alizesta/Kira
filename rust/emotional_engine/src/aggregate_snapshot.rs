//! Schema-v4 aggregate snapshot: the complete per-character aggregate, including learning.
//!
//! Schema v3 (`CharacterSnapshot`) captures profile, emotion, self-model and emotional memories
//! but not the learned trait profile. A v3 payload is never reinterpreted: it stays a valid v3
//! document. Schema v4 is a new envelope that nests an unchanged v3 snapshot and adds the
//! character's own learning payload, so one capture/restore covers the whole aggregate.
//!
//! Migration rules (explicit, never silent):
//! * v4 payload: learning is validated and restored together with the v3 content.
//! * bare v3 payload: still accepted. It carries no learning, so restoring it into a live
//!   character keeps that character's live learning profile, and rebuilding a missing character
//!   from it starts learning at baseline.
//! * any other schema, unknown field, wrong character scope or invalid learning is rejected.
//!
//! Time: capture and restore reject a timestamp earlier than the character's progression
//! reference (the latest of the engine state time and the latest learning timestamp) before
//! anything is changed, so a character's time can never move backwards.
//!
//! Only public scoped `CharacterState` APIs are used here; this module adds no second owner of
//! any domain state.
use crate::events::FeedbackCategory;
use crate::identity::CharacterId;
use crate::learning::{LearningError, LearningPolicy, LearningState};
use crate::runtime::{CharacterRegistry, CharacterState};
use crate::snapshot::{CharacterSnapshot, SnapshotError, CHARACTER_SNAPSHOT_SCHEMA};
use serde::{Deserialize, Serialize};
use std::fmt;

/// Schema version of the aggregate envelope (v3 is the nested `CharacterSnapshot` content).
pub const AGGREGATE_SNAPSHOT_SCHEMA: u32 = 4;

const FEEDBACK_CATEGORIES: [FeedbackCategory; 6] = [
    FeedbackCategory::DislikedTeasing,
    FeedbackCategory::LikedTeasing,
    FeedbackCategory::LikedSupport,
    FeedbackCategory::DislikedFormality,
    FeedbackCategory::LikedCuriosity,
    FeedbackCategory::AccuracyCorrection,
];

/// One character's complete state: the unchanged v3 snapshot plus its learning payload.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AggregateSnapshot {
    pub schema_version: u32,
    pub character_id: CharacterId,
    pub captured_at: f64,
    pub snapshot: CharacterSnapshot,
    pub learning_json: String,
}

/// A validated payload ready to restore. `learning_json` is `None` for a bare v3 payload, which
/// does not carry learning.
#[derive(Clone, Debug, PartialEq)]
pub struct DecodedAggregate {
    pub snapshot: CharacterSnapshot,
    pub learning_json: Option<String>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum AggregateSnapshotError {
    UnsupportedSchema,
    ScopeMismatch,
    /// A timestamp is invalid, inconsistent or earlier than the character's progression reference.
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

/// The latest time already recorded for this character: engine state time or learning evidence.
fn progression_reference(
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

fn check_not_backwards(now: f64, reference: f64) -> Result<(), AggregateSnapshotError> {
    if !now.is_finite() || now < 0.0 || now < reference {
        return Err(AggregateSnapshotError::InvalidTimestamp);
    }
    Ok(())
}

impl AggregateSnapshot {
    /// Capture the whole aggregate. A `now` earlier than the character's progression reference is
    /// rejected before any state changes.
    pub fn capture(
        state: &mut CharacterState,
        character_id: &CharacterId,
        now: f64,
    ) -> Result<Self, AggregateSnapshotError> {
        check_not_backwards(now, progression_reference(state, character_id)?)?;
        let snapshot = state.snapshot(character_id, now)?;
        let learning_json = state.serialize_learning(character_id)?;
        Ok(Self {
            schema_version: AGGREGATE_SNAPSHOT_SCHEMA,
            character_id: character_id.clone(),
            captured_at: now,
            snapshot,
            learning_json,
        })
    }

    pub fn to_json(&self) -> Result<String, AggregateSnapshotError> {
        if self.schema_version != AGGREGATE_SNAPSHOT_SCHEMA {
            return Err(AggregateSnapshotError::UnsupportedSchema);
        }
        if self.snapshot.character_id != self.character_id {
            return Err(AggregateSnapshotError::ScopeMismatch);
        }
        self.snapshot.to_json()?;
        serde_json::to_string(self)
            .map_err(|error| AggregateSnapshotError::Serialization(error.to_string()))
    }

    /// Parse and validate a v4 envelope or a bare v3 snapshot for one expected character.
    pub fn decode(
        payload: &str,
        expected_id: &CharacterId,
        now: f64,
    ) -> Result<DecodedAggregate, AggregateSnapshotError> {
        let value: serde_json::Value = serde_json::from_str(payload)
            .map_err(|error| AggregateSnapshotError::Serialization(error.to_string()))?;
        match value
            .get("schema_version")
            .and_then(serde_json::Value::as_u64)
        {
            Some(version) if version == u64::from(CHARACTER_SNAPSHOT_SCHEMA) => {
                let snapshot = CharacterSnapshot::from_json(payload, expected_id, now)?;
                Ok(DecodedAggregate {
                    snapshot,
                    learning_json: None,
                })
            }
            Some(version) if version == u64::from(AGGREGATE_SNAPSHOT_SCHEMA) => {
                Self::decode_envelope(value, expected_id, now)
            }
            _ => Err(AggregateSnapshotError::UnsupportedSchema),
        }
    }

    fn decode_envelope(
        value: serde_json::Value,
        expected_id: &CharacterId,
        now: f64,
    ) -> Result<DecodedAggregate, AggregateSnapshotError> {
        let envelope: AggregateSnapshot = serde_json::from_value(value)
            .map_err(|error| AggregateSnapshotError::Serialization(error.to_string()))?;
        if &envelope.character_id != expected_id || &envelope.snapshot.character_id != expected_id
        {
            return Err(AggregateSnapshotError::ScopeMismatch);
        }
        if envelope.snapshot.schema_version != CHARACTER_SNAPSHOT_SCHEMA {
            return Err(AggregateSnapshotError::UnsupportedSchema);
        }
        if !envelope.captured_at.is_finite()
            || (envelope.captured_at - envelope.snapshot.captured_at).abs() > 1e-6
        {
            return Err(AggregateSnapshotError::InvalidTimestamp);
        }
        let AggregateSnapshot {
            mut snapshot,
            learning_json,
            ..
        } = envelope;
        snapshot.validate_for(expected_id, now)?;
        if !snapshot.self_model.bind_to(expected_id)
            || !snapshot.self_model.validate_at_time(snapshot.captured_at)
        {
            return Err(SnapshotError::InvalidSelfModel.into());
        }
        Self::validate_learning_payload(&snapshot, &learning_json)?;
        Ok(DecodedAggregate {
            snapshot,
            learning_json: Some(learning_json),
        })
    }

    /// Structural check of the learning payload (scope, schema, timestamps, history order) against
    /// a scratch profile built from the snapshot's baseline. The scratch policy is deliberately
    /// permissive: the character's own policy is enforced when the payload is restored.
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

    /// Restore a decoded payload into a live character. Everything that can fail is checked
    /// before the first mutation, so a rejected restore leaves the character unchanged.
    pub fn restore_into(
        state: &mut CharacterState,
        character_id: &CharacterId,
        decoded: DecodedAggregate,
        now: f64,
    ) -> Result<(), AggregateSnapshotError> {
        check_not_backwards(now, progression_reference(state, character_id)?)?;
        if let Some(payload) = &decoded.learning_json {
            // Dry run on a copy under the character's own learning policy.
            let mut scratch = state.learning(character_id)?.clone();
            scratch.restore_json(character_id, payload, now)?;
        }
        let DecodedAggregate {
            snapshot,
            learning_json,
        } = decoded;
        state.restore_snapshot(character_id, snapshot, now)?;
        if let Some(payload) = &learning_json {
            // Restoring the snapshot does not touch learning, so this repeats the validated dry run.
            state.restore_learning(character_id, payload, now)?;
        }
        Ok(())
    }
}

impl CharacterRegistry {
    /// Capture one character's complete aggregate (schema v4) as JSON.
    pub fn aggregate_snapshot_json(
        &mut self,
        id: &CharacterId,
        now: f64,
    ) -> Result<String, AggregateSnapshotError> {
        let state = self
            .get_mut(id)
            .ok_or(AggregateSnapshotError::Snapshot(
                SnapshotError::MissingCharacter,
            ))?;
        AggregateSnapshot::capture(state, id, now)?.to_json()
    }

    /// Restore one character from a v4 envelope or a bare v3 snapshot, atomically. A character
    /// missing from the registry is rebuilt; an existing one keeps its identity.
    pub fn restore_aggregate_json(
        &mut self,
        id: &CharacterId,
        payload: &str,
        now: f64,
    ) -> Result<(), AggregateSnapshotError> {
        let decoded = AggregateSnapshot::decode(payload, id, now)?;
        if self.get(id).is_some() {
            let state = self
                .get_mut(id)
                .ok_or(AggregateSnapshotError::Snapshot(
                    SnapshotError::MissingCharacter,
                ))?;
            return AggregateSnapshot::restore_into(state, id, decoded, now);
        }
        let DecodedAggregate {
            snapshot,
            learning_json,
        } = decoded;
        let mut state = CharacterState::from_snapshot(id, snapshot, now)?;
        if let Some(payload) = &learning_json {
            state.restore_learning(id, payload, now)?;
        }
        self.insert(state)?;
        Ok(())
    }
}
