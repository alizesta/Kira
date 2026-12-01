//! Lifecycle, extractive summary maintenance, retention and memory-window operations.
use crate::{CharacterId, FactId, MemoryError, MemoryStore};
use crate::store::{FactDraft, FactRecord, SummaryRecord, VoiceSampleRecord, HabitRecord};

pub const SUMMARY_CHUNK: usize = 30;
pub const SUMMARY_KEEP: usize = 40;
pub const DEFAULT_WINDOW: usize = 30;
pub const SUPERSEDED_ARCHIVE_AGE: i64 = 90 * 86_400;

#[derive(Clone, Debug, Default)]
pub struct HistoryMessage {
    pub id: String,
    pub role: String,
    pub content: String,
    pub state_labels: Vec<String>,
}

#[derive(Clone, Debug, Default)]
pub struct MemoryStats {
    pub active_facts: usize,
    pub archived_facts: usize,
    pub superseded_facts: usize,
    pub uncertain_facts: usize,
    pub summaries: usize,
    pub voice_samples: usize,
    pub habits_messages: u64,
    pub archived_this_sweep: usize,
    pub history_watermark: String,
    pub retention_policy: String,
}

#[derive(Clone, Debug)]
pub enum MemoryItem {
    Fact(FactRecord),
    Summary(SummaryRecord),
    VoiceSample(VoiceSampleRecord),
}

#[derive(Clone, Debug, Default)]
pub struct SweepReport {
    pub archived_expired: usize,
    pub archived_superseded: usize,
}

/// Cheap pre-check; a replaced chat database resets the cursor instead of skipping history forever.
pub fn needs_summary(store: &MemoryStore, character_id: &CharacterId, total: usize, window: usize) -> Result<bool, MemoryError> {
    let done = store.get_meta(character_id, "summarized")?.unwrap_or_else(|| "0".to_owned()).parse::<usize>()
        .map_err(|_| MemoryError::CorruptDatabase("invalid summary cursor".to_owned()))?;
    Ok(done > total || total.saturating_sub(window).saturating_sub(SUMMARY_KEEP).saturating_sub(done) >= SUMMARY_CHUNK)
}

/// Fold newly aged-out messages into one deterministic summary, preserving source message IDs.
pub fn maintain(
    store: &MemoryStore,
    character_id: &CharacterId,
    rows: &[HistoryMessage],
    window: usize,
    now: i64,
) -> Result<bool, MemoryError> {
    if now < 0 { return Err(MemoryError::InvalidInput("summary timestamp must be non-negative")); }
    let mut summarized = store.get_meta(character_id, "summarized")?.unwrap_or_else(|| "0".to_owned()).parse::<usize>()
        .map_err(|_| MemoryError::CorruptDatabase("invalid summary cursor".to_owned()))?;
    if summarized > rows.len() {
        store.reset_summaries(character_id)?;
        summarized = 0;
    }
    let cursor_value = summarized.to_string();
    if store.get_meta(character_id, "summarized")?.as_deref() != Some(cursor_value.as_str()) {
        store.set_meta(character_id, "summarized", &cursor_value)?;
    }
    let eligible = rows.len().saturating_sub(window).saturating_sub(SUMMARY_KEEP);
    if eligible.saturating_sub(summarized) < SUMMARY_CHUNK {
        return Ok(false);
    }
    let end = eligible.min(summarized.saturating_add(SUMMARY_CHUNK));
    let chunk = &rows[summarized..end];
    let summary_text = crate::prompt::summarize(chunk);
    let source_ids: Vec<String> = chunk.iter().filter(|m| !m.id.trim().is_empty()).map(|m| m.id.clone()).collect();
    let encoded = serde_json::to_string(&source_ids)?;
    if !summary_text.trim().is_empty() {
        let id = format!("summary-{:016x}", stable_hash(&encoded));
        store.put_summary(character_id, &SummaryRecord {
            id, text: summary_text, ts: now, count: chunk.len() as i64, source_ids: encoded,
        })?;
    }
    store.set_meta(character_id, "summarized", &end.to_string())?;
    consolidate_summaries(store, character_id)?;
    Ok(true)
}

/// Merge the oldest summaries once the active set grows beyond the display horizon.
/// The merged record retains the union of every source message id.
pub fn consolidate_summaries(store: &MemoryStore, character_id: &CharacterId) -> Result<bool, MemoryError> {
    let mut changed = false;
    loop {
        let mut summaries = store.list_summaries(character_id, 10_000)?;
        if summaries.len() <= 12 { break; }
        summaries.sort_by_key(|summary| summary.ts);
        let merge_count = summaries.len().saturating_sub(11).max(2).min(4);
        let merging = &summaries[..merge_count];
        let mut source_ids = Vec::<String>::new();
        let mut text_parts = Vec::<String>::new();
        let mut count = 0i64;
        let mut ts = 0i64;
        for summary in merging {
            let ids: Vec<String> = serde_json::from_str(&summary.source_ids)?;
            for id in ids { if !source_ids.contains(&id) { source_ids.push(id); } }
            if !summary.text.trim().is_empty() { text_parts.push(summary.text.clone()); }
            count = count.saturating_add(summary.count);
            ts = ts.max(summary.ts);
        }
        let encoded = serde_json::to_string(&source_ids)?;
        let id = format!("summary-{:016x}", stable_hash(&encoded));
        store.put_summary(character_id, &SummaryRecord {
            id: id.clone(), text: text_parts.join(" | ").chars().take(700).collect(),
            ts, count, source_ids: encoded,
        })?;
        for summary in merging {
            if summary.id != id { store.delete_summary(character_id, &summary.id)?; }
        }
        changed = true;
    }
    Ok(changed)
}

