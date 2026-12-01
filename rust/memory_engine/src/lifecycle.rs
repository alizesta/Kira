//! Lifecycle, extractive summary maintenance, retention and memory-window operations.
use crate::{CharacterId, FactId, MemoryError, MemoryStore};
use crate::store::{FactDraft, FactRecord, SummaryRecord};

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
pub struct MemoryItem {
    pub id: String,
    pub group: String,
    pub kind: String,
    pub text: String,
    pub ts: i64,
    pub archived: bool,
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
        let dated = format!("(summary written {}) {summary_text}", crate::prompt::format_date(now));
        store.put_summary(character_id, &SummaryRecord {
            id, text: dated, ts: now, count: chunk.len() as i64, source_ids: encoded,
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


pub fn archive_expired(store: &MemoryStore, character_id: &CharacterId, now: i64) -> Result<SweepReport, MemoryError> {
    if now < 0 { return Err(MemoryError::InvalidInput("sweep timestamp must be non-negative")); }
    let all = store.list_facts(character_id, true, 10_000)?;
    let mut report = SweepReport::default();
    for fact in all {
        if fact.tier != "active" { continue; }
        let expired = fact.valid_to.is_some_and(|expiry| expiry <= now);
        let old_superseded = fact.status == "superseded" && now.saturating_sub(fact.updated_at) >= SUPERSEDED_ARCHIVE_AGE;
        if expired || old_superseded {
            let draft = draft_from(&fact, "archive");
            store.update_fact(character_id, &fact.id, &draft, now)?;
            if expired { report.archived_expired += 1; } else { report.archived_superseded += 1; }
        }
    }
    store.set_meta(character_id, "last_archive_sweep", &now.to_string())?;
    store.set_meta(character_id, "last_archive_count", &(report.archived_expired + report.archived_superseded).to_string())?;
    Ok(report)
}

pub fn restore_fact(store: &MemoryStore, character_id: &CharacterId, fact_id: &FactId, now: i64) -> Result<FactRecord, MemoryError> {
    let fact = store.get_fact(character_id, fact_id)?.ok_or_else(|| MemoryError::FactNotFound(fact_id.to_string()))?;
    let draft = draft_from(&fact, "active");
    store.update_fact(character_id, fact_id, &draft, now)
}

pub fn list_items(store: &MemoryStore, character_id: &CharacterId, include_archived: bool, limit: usize, now: i64) -> Result<Vec<MemoryItem>, MemoryError> {
    if now < 0 { return Err(MemoryError::InvalidInput("list timestamp must be non-negative")); }
    let mut items = Vec::new();
    for fact in store.list_facts(character_id, include_archived, limit)? {
        let is_moment = matches!(fact.predicate.as_str(), "event" | "promise" | "joke" | "moment") || fact.category == "event";
        if is_moment && fact.valid_to.is_some_and(|expiry| expiry <= now) { continue; }
        items.push(MemoryItem {
            id: fact.id.to_string(),
            group: if is_moment { "moment" } else { "fact" }.to_owned(),
            kind: fact.predicate.clone(), text: fact.text.clone(),
            ts: fact.updated_at, archived: fact.tier == "archive",
        });
    }
    for summary in store.list_summaries(character_id, limit)? {
        items.push(MemoryItem {
            id: summary.id, group: "summary".to_owned(), kind: "summary".to_owned(),
            text: summary.text, ts: summary.ts, archived: false,
        });
    }
    items.sort_by_key(|item| item.ts);
    if items.len() > limit { items.drain(..items.len() - limit); }
    Ok(items)
}

/// Stable fact IDs survive edits. Invalidated evidence and index refresh share the edit transaction.
pub fn update_item(store: &MemoryStore, character_id: &CharacterId, item_id: &str, text: &str, now: i64) -> Result<bool, MemoryError> {
    let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if text.chars().count() < 2 || text.chars().count() > 2_000 {
        return Err(MemoryError::InvalidInput("edited memory text is outside the supported range"));
    }
    if let Some(fact) = store.list_facts(character_id, true, 10_000)?.into_iter().find(|fact| fact.id.as_str() == item_id) {
        store.edit_fact_text(character_id, &fact.id, &text, now)?;
        return Ok(true);
    }
    if let Some(summary) = store.list_summaries(character_id, 10_000)?.into_iter().find(|summary| summary.id == item_id) {
        store.put_summary(character_id, &SummaryRecord {
            id: summary.id, text, ts: summary.ts, count: summary.count, source_ids: summary.source_ids,
        })?;
        return Ok(true);
    }
    Ok(false)
}

pub fn delete_item(store: &MemoryStore, character_id: &CharacterId, item_id: &str) -> Result<bool, MemoryError> {
    if let Some(fact) = store.list_facts(character_id, true, 10_000)?.into_iter().find(|fact| fact.id.as_str() == item_id) {
        return store.delete_fact(character_id, &fact.id);
    }
    if store.list_summaries(character_id, 10_000)?.iter().any(|summary| summary.id == item_id) {
        return store.delete_summary(character_id, item_id);
    }
    Ok(false)
}

/// Conversation forget intentionally preserves facts, moments and observed habits.
pub fn forget_conversation(store: &MemoryStore, character_id: &CharacterId) -> Result<usize, MemoryError> {
    store.clear_conversation_memory(character_id)
}

/// Add a manually authored note with optional verifiable source text; both fact and evidence commit together.
pub fn add_note(store: &MemoryStore, character_id: &CharacterId, text: &str, quote: Option<&str>, now: i64) -> Result<FactRecord, MemoryError> {
    store.add_note(character_id, text, quote, now)
}

/// Forget-all is one transaction and advances the history watermark to prevent re-import.
pub fn forget_all(store: &MemoryStore, character_id: &CharacterId, history_watermark: &str) -> Result<(), MemoryError> {
    store.clear_all_memory(character_id, history_watermark)
}

pub fn stats(store: &MemoryStore, character_id: &CharacterId) -> Result<MemoryStats, MemoryError> {
    let facts = store.list_facts(character_id, true, 10_000)?;
    let habits = store.get_habits(character_id)?;
    let mut result = MemoryStats::default();
    for fact in facts {
        if fact.tier == "archive" { result.archived_facts += 1; } else { result.active_facts += 1; }
        if fact.status == "superseded" { result.superseded_facts += 1; }
        if fact.status == "uncertain" { result.uncertain_facts += 1; }
    }
    result.summaries = store.list_summaries(character_id, 10_000)?.len();
    result.habits_messages = habits.map_or(0, |h| h.messages);
    result.voice_samples = store.list_voice_samples(character_id, 10_000)?.len();
    result.archived_this_sweep = store.get_meta(character_id, "last_archive_count")?.unwrap_or_default().parse().unwrap_or(0);
    result.history_watermark = store.get_meta(character_id, "history_watermark")?.unwrap_or_default();
    result.retention_policy = "No automatic fact deletion; expired events/promises and superseded facts older than 90 days are archived and remain restorable.".to_owned();
    Ok(result)
}

fn draft_from(fact: &FactRecord, tier: &str) -> FactDraft {
    let character = CharacterId::new(fact.character_id.clone()).ok();
    let supersedes = fact.supersedes.iter().filter_map(|id| {
        let character = character.as_ref()?;
        FactId::parse(character, id.clone()).ok()
    }).collect();
    FactDraft {
        subject: fact.subject.clone(), predicate: fact.predicate.clone(), value: fact.value.clone(),
        text: fact.text.clone(), category: fact.category.clone(), status: fact.status.clone(),
        tier: tier.to_owned(), source_kind: fact.source_kind.clone(), valid_from: fact.valid_from,
        valid_to: fact.valid_to, supersedes, legacy: fact.legacy, origin_key: fact.origin_key.clone(),
    }
}

fn stable_hash(value: &str) -> u64 {
    let mut hash = 0xcbf29ce484222325u64;
    for byte in value.as_bytes() { hash ^= u64::from(*byte); hash = hash.wrapping_mul(0x100000001b3); }
    hash
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn summary_hash_is_stable() {
        assert_eq!(stable_hash("same"), stable_hash("same"));
        assert_ne!(stable_hash("same"), stable_hash("other"));
    }
}
