//! Unified self-awareness facade (KR-08).
//!
//! The facade only coordinates. Emotion, relationship, memory and introspection rules stay in
//! their own modules; this layer owns the registry, scopes every call by `CharacterId`, applies
//! explicit time and returns typed projections. Characters share implementation, never state.
//! The facade root owns shared types and time validation; operation modules stay responsibility-scoped.
use crate::events::{
    EmotionEvent, EmotionEventPayload, EventApplyOutcome, FeedbackCategory, RuntimeEventEffects,
    UserSignal,
};
use crate::identity::{CharacterId, CharacterProfile};
use crate::introspection::{EvidenceStatus, ReflectionHint, SelfModel, MAX_TOOL_OBSERVATIONS};
use crate::memory::{EmotionalMemory, MemoryError, MemoryKind, MemoryProvenance};
use crate::runtime::{CharacterRegistry, CharacterState};
use crate::snapshot::SnapshotError;
use crate::EmotionalEngine;
pub use crate::policy::{DEFAULT_MODEL_SIGNAL_WEIGHT, DEFAULT_REPLY_INTENSITY};
mod types;
pub use types::{ReplyObservation, SelfAwarenessError, SelfAwarenessView, UserTurn};
use crate::policy::MEMORY_TEXT_MAX_CHARS;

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

mod events;
mod introspection;
mod learning;
mod memory;
mod projection;
mod registry;
mod snapshot;
