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
mod journaled_store;
pub use journaled_store::{load_checkpoint as load_native_checkpoint, save_checkpoint as save_native_checkpoint};
pub mod learning;
mod legacy_import;
pub mod memory;
mod persistence;
pub mod policy;
mod projection;
#[cfg(feature = "python-extension")]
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
#[cfg(feature = "python-extension")]
pub use python_bridge::{PyCharacterState, PySelfAwarenessRuntime};
pub use relationship::{RelationshipDeltas, RelationshipState};
pub use runtime::{CharacterRegistry, CharacterState};
pub use self_awareness::{
    ReplyObservation, SelfAwarenessError, SelfAwarenessRuntime, SelfAwarenessView, UserTurn,
    DEFAULT_MODEL_SIGNAL_WEIGHT, DEFAULT_REPLY_INTENSITY,
};
pub use snapshot::{CharacterSnapshot, SnapshotError, CHARACTER_SNAPSHOT_SCHEMA};
