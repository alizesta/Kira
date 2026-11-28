//! Kira's deterministic, character-isolated state engine.
pub mod emotional_engine;
pub mod events;
pub mod identity;
pub mod introspection;
pub mod memory;
pub mod runtime;

pub use emotional_engine::EmotionalEngine;
pub use events::{ReplyEmotion, UserSignal};
pub use identity::{CharacterId, CharacterProfile};
pub use introspection::{CapabilityEstimate, ReflectionHint, SelfModel};
pub use memory::{EmotionalMemory, MemoryKind};
pub use runtime::{CharacterRegistry, CharacterState};
