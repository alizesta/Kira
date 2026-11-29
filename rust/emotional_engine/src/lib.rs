//! Kira's deterministic, character-isolated state engine.
pub mod emotional_engine;
pub mod events;
pub mod identity;
pub mod introspection;
pub mod learning;
pub mod memory;
pub mod python_bridge;
pub mod relationship;
pub mod runtime;
mod snapshot;

pub use emotional_engine::EmotionalEngine;
pub use events::{FeedbackCategory, ReplyEmotion, RuntimeEventEffects, UserSignal};
pub use identity::{CharacterId, CharacterProfile};
pub use introspection::{
    CapabilityEvidence, CapabilityEstimate, CapabilityLimit, EvidenceSource, EvidenceStatus,
    ReflectionHint, SelfModel, SelfModelError, MAX_REFLECTION_EVIDENCE_REFERENCES,
    MAX_REFLECTIONS_PER_WINDOW, REFLECTION_COOLDOWN_SECONDS, REFLECTION_WINDOW_SECONDS,
};
pub use learning::{
    ChangeCause, FeedbackEvidence, FeedbackRecord, LearnedProfile, LearningError, LearningOutcome,
    LearningPolicy, LearningState, ProfileRevision, ProfileSnapshot, TraitChange,
};
pub use memory::{
    EmotionalMemory, EmotionalMemoryStore, MemoryCreateOutcome, MemoryError, MemoryKind,
    MemoryProvenance, MemorySpeaker,
};
pub use relationship::{RelationshipDeltas, RelationshipState};
pub use python_bridge::PyCharacterState;
pub use runtime::{CharacterRegistry, CharacterState};
pub use snapshot::{CharacterSnapshot, SnapshotError, CHARACTER_SNAPSHOT_SCHEMA};
