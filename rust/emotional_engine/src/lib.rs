//! Kira's deterministic, character-isolated state engine.
mod aggregate_snapshot;
pub mod behavior;
pub mod classifier;
pub mod emotion_library;
pub mod emotion_parser;
pub mod emotion_prompt;
pub mod emotional_engine;
pub mod events;
pub mod identity;
pub mod introspection;
pub mod journaled_store;
pub mod learning;
pub mod legacy_import;
pub mod legacy_restore;
pub mod memory;
pub mod persistence;
pub mod policy;
mod projection;
pub mod python_bridge;
mod registry;
pub mod relationship;
pub mod runtime;
pub mod self_awareness;
mod snapshot;

pub use aggregate_snapshot::{
    AggregateSnapshot, AggregateSnapshotError, DecodedAggregate, AGGREGATE_SNAPSHOT_SCHEMA,
};
pub use emotional_engine::EmotionalEngine;
pub use events::{
    EmotionEvent, EmotionEventPayload, EventApplyOutcome, EventProvenance, FeedbackCategory,
    ReplyEmotion, RuntimeEventEffects, UserSignal,
};
pub use identity::{CharacterId, CharacterProfile};
pub use introspection::{
    CapabilityEstimate, CapabilityEvidence, CapabilityLimit, EvidenceSource, EvidenceStatus,
    ReflectionHint, SelfModel, SelfModelError, MAX_REFLECTIONS_PER_WINDOW,
    MAX_REFLECTION_EVIDENCE_REFERENCES, REFLECTION_COOLDOWN_SECONDS, REFLECTION_WINDOW_SECONDS,
};
pub use learning::{
    ChangeCause, FeedbackEvidence, FeedbackRecord, LearnedProfile, LearningError, LearningOutcome,
    LearningPolicy, LearningState, ProfileRevision, ProfileSnapshot, TraitChange,
};
pub use memory::{
    EmotionalMemory, EmotionalMemoryStore, MemoryCreateOutcome, MemoryError, MemoryKind,
    MemoryProvenance, MemorySpeaker,
};
pub use python_bridge::{PyCharacterState, PySelfAwarenessRuntime};
pub use legacy_restore::restore_stored_envelope;
pub use relationship::{RelationshipDeltas, RelationshipState};
pub use runtime::{CharacterRegistry, CharacterState};
pub use self_awareness::{
    ReplyObservation, SelfAwarenessError, SelfAwarenessRuntime, SelfAwarenessView, UserTurn,
    DEFAULT_MODEL_SIGNAL_WEIGHT, DEFAULT_REPLY_INTENSITY,
};
pub use snapshot::{CharacterSnapshot, SnapshotError, CHARACTER_SNAPSHOT_SCHEMA};
