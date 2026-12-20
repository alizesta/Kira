//! Durable Chat history backfill, watermark and writer-cursor contracts.
#[allow(unused_imports)]
use super::*;

/// A committed Chat row mapped to the host-local observation metadata used by Memory.
/// Chat retains ownership of history and supplies these rows in monotonically increasing ID order.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct BackfillMessage {
    pub message_id: String,
    pub role: String,
    pub content: String,
    pub timestamp: i64,
    pub flags: ObservationFlags,
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct BackfillReport {
    pub processed: usize,
    pub newly_observed: usize,
    pub duplicates: usize,
    pub last_message_id: Option<String>,
}

pub(super) fn validate_backfill_rows(rows: &[BackfillMessage]) -> Result<(), MemoryEmotionError> {
    let mut previous_id = None;
    for row in rows {
        if row.message_id.trim().is_empty()
            || row.message_id.len() > MEMORY_MAX_MESSAGE_ID_BYTES
            || !matches!(row.role.as_str(), "user" | "assistant" | "system" | "tool")
            || row.content.len() > MEMORY_MAX_OBSERVATION_BYTES
            || row.flags.local_date.len() > 16
            || row.flags.local_hour > 23
            || row.timestamp < 0
        {
            return Err(MemoryEmotionError::InvalidInput);
        }
        let numeric_id = row
            .message_id
            .parse::<i64>()
            .map_err(|_| MemoryEmotionError::InvalidInput)?;
        if numeric_id < 0 || previous_id.is_some_and(|previous| numeric_id <= previous) {
            return Err(MemoryEmotionError::InvalidInput);
        }
        previous_id = Some(numeric_id);
    }
    Ok(())
}

impl MemoryHandle {
    /// Return the durable per-character history backfill cursor.
    /// Chat remains the source of truth; this watermark only records the last committed import.
    pub fn history_backfill_watermark(
        &self,
        character_id: &CharacterId,
    ) -> Result<u64, MemoryEmotionError> {
        let store = self.store_for(character_id)?;
        let value = store
            .get_meta(character_id, "history_watermark")
            .map_err(MemoryEmotionError::from)?
            .unwrap_or_else(|| "0".to_owned());
        value.parse::<u64>().map_err(|_| {
            MemoryEmotionError::Persistence(
                "the stored Memory history watermark is invalid".to_owned(),
            )
        })
    }

    /// Backfill a bounded page of durable Chat rows. The caller supplies host-local date/hour
    /// and timestamps, while Memory owns only observation results and its per-character watermark.
    /// Each row commits idempotently before the watermark advances; a crash between those writes
    /// simply replays a row that the processed-message transaction recognizes as already applied.
    /// Queue a bounded page of Chat history without blocking the Chat owner. The caller
    /// keeps Chat storage ownership and may request subsequent pages after reading the watermark.
    pub fn request_history_backfill(
        &self,
        character_id: &CharacterId,
        rows: &[BackfillMessage],
        limit: usize,
    ) -> Result<(), MemoryEmotionError> {
        let store = self.store_for(character_id)?;
        drop(store);
        let selected = rows
            .iter()
            .take(limit.clamp(1, MEMORY_BACKFILL_BATCH_LIMIT))
            .cloned()
            .collect::<Vec<_>>();
        validate_backfill_rows(&selected)?;
        let (reply, receiver) = mpsc::sync_channel(1);
        self.queue.push(MemoryWorkItem::Backfill {
            character_id: character_id.clone(),
            rows: selected,
            limit: limit.clamp(1, MEMORY_BACKFILL_BATCH_LIMIT),
            reply,
        })?;
        drop(receiver);
        Ok(())
    }

    pub fn backfill_history_batch(
        &self,
        character_id: &CharacterId,
        rows: &[BackfillMessage],
        limit: usize,
    ) -> Result<BackfillReport, MemoryEmotionError> {
        let store = self.store_for(character_id)?;
        drop(store);
        let selected = rows
            .iter()
            .take(limit.clamp(1, MEMORY_BACKFILL_BATCH_LIMIT))
            .cloned()
            .collect::<Vec<_>>();
        validate_backfill_rows(&selected)?;
        let (reply, receiver) = mpsc::sync_channel(1);
        self.queue.push(MemoryWorkItem::Backfill {
            character_id: character_id.clone(),
            rows: selected,
            limit: limit.clamp(1, MEMORY_BACKFILL_BATCH_LIMIT),
            reply,
        })?;
        receiver
            .recv_timeout(Duration::from_secs(8))
            .map_err(|error| match error {
                mpsc::RecvTimeoutError::Timeout => MemoryEmotionError::WorkerTimedOut,
                mpsc::RecvTimeoutError::Disconnected => MemoryEmotionError::NotReady,
            })?
    }

    pub(super) fn backfill_history_batch_now(
        &self,
        character_id: &CharacterId,
        rows: &[BackfillMessage],
        limit: usize,
    ) -> Result<BackfillReport, MemoryEmotionError> {
        let store = self.store_for(character_id)?;
        let current_watermark = store
            .get_meta(character_id, "history_watermark")
            .map_err(MemoryEmotionError::from)?
            .unwrap_or_else(|| "0".to_owned())
            .parse::<i64>()
            .map_err(|_| {
                MemoryEmotionError::Persistence(
                    "the stored Memory history watermark is invalid".to_owned(),
                )
            })?;
        if current_watermark < 0 {
            return Err(MemoryEmotionError::Persistence(
                "the stored Memory history watermark is negative".to_owned(),
            ));
        }

        let mut report = BackfillReport::default();
        let mut previous_id = None;
        for row in rows.iter().take(limit.clamp(1, 500)) {
            let message_id = row.message_id.trim();
            let numeric_id = message_id.parse::<i64>().map_err(|_| {
                MemoryEmotionError::Persistence(
                    "a Chat history row has a non-numeric message ID".to_owned(),
                )
            })?;
            if previous_id.is_some_and(|previous| numeric_id <= previous) {
                return Err(MemoryEmotionError::Persistence(
                    "Chat backfill rows are not in strictly increasing message-ID order".to_owned(),
                ));
            }
            previous_id = Some(numeric_id);
            if row.timestamp < 0 {
                return Err(MemoryEmotionError::Persistence(
                    "a Chat backfill row has a negative timestamp".to_owned(),
                ));
            }

            if numeric_id <= current_watermark {
                report.duplicates += 1;
                report.processed += 1;
                report.last_message_id = Some(message_id.to_owned());
                continue;
            }

            let result = ingest::observe_message(
                &store,
                character_id,
                message_id,
                &row.role,
                &row.content,
                row.timestamp,
                &row.flags,
            )
            .map_err(MemoryEmotionError::from)?;
            if result.is_some() {
                report.newly_observed += 1;
            } else {
                report.duplicates += 1;
            }
            store
                .set_meta(character_id, "history_watermark", message_id)
                .map_err(MemoryEmotionError::from)?;
            report.processed += 1;
            report.last_message_id = Some(message_id.to_owned());
        }
        if report.newly_observed > 0 {
            self.schedule_vector_index_after_write(character_id)?;
        }
        Ok(report)
    }

    /// The Chat writer cursor belongs to the Memory store and is always character-scoped.
    pub fn writer_cursor(&self, character_id: &CharacterId) -> Result<u64, MemoryEmotionError> {
        let store = self.store_for(character_id)?;
        let value = store
            .get_meta(character_id, "writer_cursor")
            .map_err(MemoryEmotionError::from)?
            .unwrap_or_else(|| "0".to_owned());
        value.parse::<u64>().map_err(|_| {
            MemoryEmotionError::Persistence("the stored Memory writer cursor is invalid".to_owned())
        })
    }

    pub fn set_writer_cursor(
        &self,
        character_id: &CharacterId,
        message_id: u64,
    ) -> Result<(), MemoryEmotionError> {
        let store = self.store_for(character_id)?;
        store
            .set_meta(character_id, "writer_cursor", &message_id.to_string())
            .map_err(Into::into)
    }
}
