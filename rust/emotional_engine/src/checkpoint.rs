//! Domain-owned persistence contract for durable Emotion checkpoints.
//!
//! The Emotion domain defines the data and lifecycle contract; the Host composition layer
//! supplies the concrete storage adapter. Implementations must preserve character isolation and
//! must not report a checkpoint as failed after it has already become durable.
use crate::CharacterId;

/// Persistence boundary for canonical, character-scoped Emotion aggregate snapshots.
pub trait EmotionCheckpointStore: Send + Sync {
    /// Whether a primary checkpoint or a recoverable backup exists for this character.
    fn has_database(&self, character_id: &CharacterId) -> bool;

    /// Load the latest verified checkpoint, without creating or mutating storage on a read miss.
    fn load_checkpoint(
        &self,
        character_id: &CharacterId,
    ) -> Result<Option<(f64, String)>, String>;

    /// Persist one canonical aggregate snapshot for the supplied character and timestamp.
    fn save_checkpoint(
        &self,
        character_id: &CharacterId,
        captured_at: f64,
        aggregate_json: &str,
    ) -> Result<(), String>;
}
