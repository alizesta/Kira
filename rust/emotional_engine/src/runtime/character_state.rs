//! Per-character aggregate state and its scoped state transitions.
//! Kept cohesive because cross-domain mutations stage and commit private aggregate fields atomically.
use crate::events::UserSignal;
use crate::events::{EmotionEvent, EmotionEventPayload, EventApplyOutcome};
use crate::identity::{CharacterId, CharacterProfile};
use crate::introspection::{SelfModel, SelfModelError};
use crate::learning::{
    FeedbackEvidence, LearningError, LearningOutcome, LearningPolicy, LearningState,
};
use crate::memory::{EmotionalMemory, EmotionalMemoryStore, MemoryCreateOutcome, MemoryError};
use crate::relationship::RelationshipState;
use crate::snapshot::{CharacterSnapshot, SnapshotError};
use crate::EmotionalEngine;

pub const CHARACTER_STATE_SCHEMA: u32 = 1;

const MAX_PROCESSED_EVENT_IDS: usize = crate::policy::MAX_PROCESSED_EVENT_IDS;

fn validate_event_ledger(ids: &[String]) -> Result<(), SnapshotError> {
    let mut seen = std::collections::HashSet::new();
    if ids.len() > MAX_PROCESSED_EVENT_IDS
        || ids.iter().any(|id| {
            id.trim().is_empty()
                || id.chars().count() > crate::policy::MAX_EVENT_ID_CHARS
                || !seen.insert(id)
        })
    {
        return Err(SnapshotError::InvalidEmotionalState(
            "invalid processed event ledger".to_owned(),
        ));
    }
    Ok(())
}

fn snapshot_event_ledger(payload: &str) -> Result<Vec<String>, SnapshotError> {
    let value: serde_json::Value = serde_json::from_str(payload)
        .map_err(|error| SnapshotError::Serialization(error.to_string()))?;
    let ids = value
        .get("processed_event_ids")
        .and_then(serde_json::Value::as_array)
        .map(|items| {
            items
                .iter()
                .map(|item| {
                    item.as_str().map(str::to_owned).ok_or_else(|| {
                        SnapshotError::InvalidEmotionalState(
                            "processed event IDs must be strings".to_owned(),
                        )
                    })
                })
                .collect::<Result<Vec<_>, _>>()
        })
        .transpose()?
        .unwrap_or_default();
    validate_event_ledger(&ids)?;
    Ok(ids)
}

fn with_snapshot_event_ledger(payload: &str, ids: &[String]) -> Result<String, SnapshotError> {
    validate_event_ledger(ids)?;
    let mut value: serde_json::Value = serde_json::from_str(payload)
        .map_err(|error| SnapshotError::Serialization(error.to_string()))?;
    let object = value.as_object_mut().ok_or_else(|| {
        SnapshotError::Serialization("emotional state snapshot must be an object".to_owned())
    })?;
    object.insert("processed_event_ids".to_owned(), serde_json::json!(ids));
    serde_json::to_string(&value).map_err(|error| SnapshotError::Serialization(error.to_string()))
}

#[derive(Clone)]
pub struct CharacterState {
    profile: CharacterProfile,
    emotional_engine: EmotionalEngine,
    relationship: RelationshipState,
    pub(super) self_model: SelfModel,
    emotional_memories: EmotionalMemoryStore,
    learning: LearningState,
    processed_event_ids: Vec<String>,
    schema_version: u32,
}

mod core;
mod events;
mod introspection;
mod learning;
mod memories;
mod snapshot;
