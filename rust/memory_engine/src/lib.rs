//! Kira's character-isolated long-term memory storage engine.
mod error;
mod ids;
pub mod extract;
pub mod ingest;
pub mod store;
pub mod text;

pub use error::MemoryError;
pub use ids::{CharacterId, FactId};
pub use store::{
    EvidenceRecord, FactDraft, FactRecord, HabitRecord, MemoryStore, SummaryRecord,
    VoiceSampleRecord, SCHEMA_VERSION,
};
