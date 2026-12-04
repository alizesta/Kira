//! Kira's character-isolated long-term memory storage engine.
mod error;
pub mod extract;
mod ids;
pub mod index;
pub mod ingest;
pub mod lifecycle;
pub mod prompt;
#[cfg(feature = "python-extension")]
pub mod python;
pub mod retrieve;
pub mod store;
pub mod text;
pub mod vectors;

pub use error::MemoryError;
pub use ids::FactId;
pub use kira_core::CharacterId;
pub use store::{
    EvidenceRecord, FactDraft, FactRecord, HabitRecord, MemoryCounts, MemoryStore, SummaryRecord,
    VoiceSampleRecord, SCHEMA_VERSION,
};

pub use lifecycle::{HistoryMessage, MemoryItem, MemoryStats, SweepReport};
pub use prompt::OlderMessage;
