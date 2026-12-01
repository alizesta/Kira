//! Kira's character-isolated long-term memory storage engine.
mod error;
mod ids;
pub mod extract;
pub mod ingest;
pub mod lifecycle;
pub mod prompt;
pub mod index;
pub mod retrieve;
pub mod store;
pub mod text;
pub mod vectors;
pub mod python;

pub use python::{MemoryEngineError, PyMemoryEngine};

pub use error::MemoryError;
pub use ids::{CharacterId, FactId};
pub use store::{
    EvidenceRecord, FactDraft, FactRecord, HabitRecord, MemoryStore, SummaryRecord,
    VoiceSampleRecord, MemoryCounts, SCHEMA_VERSION,
};

pub use lifecycle::{HistoryMessage, MemoryItem, MemoryStats, SweepReport};
pub use prompt::OlderMessage;
