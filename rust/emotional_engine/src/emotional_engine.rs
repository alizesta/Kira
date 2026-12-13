//! Deterministic emotional-state core shared by Kira, Ren, and Mika.
//!
//! The engine owns numerical state transitions. Language models may interpret
//! context and suggest expression, but they never directly mutate this state.

#[path = "emotional_engine/config.rs"]
mod config;
#[path = "emotional_engine/signal_effects.rs"]
mod signal_effects;
#[path = "emotional_engine/state.rs"]
mod state;
mod transitions;

use self::config::{ConfigOverrides, RuntimeConfig};
use self::native_runtime::{relationship_from_state_json, signal_names};
use self::state::EmotionalState;
use crate::events::{
    EmotionEvent, EmotionEventPayload, FeedbackCategory, RuntimeEventEffects, UserSignal,
};
use crate::relationship::RelationshipState;

#[derive(Clone)]
pub struct EmotionalEngine {
    state: EmotionalState,
    config: RuntimeConfig,
    relationship: Option<RelationshipState>,
}

mod native_config;
mod native_observation;
mod native_runtime;
mod native_state;
mod engine_api;

#[cfg(test)]
mod tests;
