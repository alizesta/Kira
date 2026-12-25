//! Lifecycle, extractive summary maintenance, retention and memory-window operations.
use crate::store::{FactDraft, FactRecord, SummaryRecord};
use crate::{CharacterId, FactId, MemoryError, MemoryStore};
use kira_core::MemoryCandidate;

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
    pub quarantine_items: usize,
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
pub fn needs_summary(
    store: &MemoryStore,
    character_id: &CharacterId,
    total: usize,
    window: usize,
) -> Result<bool, MemoryError> {
    let done = store
        .get_meta(character_id, "summarized")?
        .unwrap_or_else(|| "0".to_owned())
        .parse::<usize>()
        .map_err(|_| MemoryError::CorruptDatabase("invalid summary cursor".to_owned()))?;
    Ok(done > total
        || total
            .saturating_sub(window)
            .saturating_sub(SUMMARY_KEEP)
            .saturating_sub(done)
            >= SUMMARY_CHUNK)
}

/// Fold newly aged-out messages into one deterministic summary, preserving source message IDs.
pub fn maintain(
    store: &MemoryStore,
    character_id: &CharacterId,
    rows: &[HistoryMessage],
    window: usize,
    now: i64,
) -> Result<bool, MemoryError> {
    if now < 0 {
        return Err(MemoryError::InvalidInput(
            "summary timestamp must be non-negative",
        ));
    }
    let mut summarized = store
        .get_meta(character_id, "summarized")?
        .unwrap_or_else(|| "0".to_owned())
        .parse::<usize>()
        .map_err(|_| MemoryError::CorruptDatabase("invalid summary cursor".to_owned()))?;
    if summarized > rows.len() {
        // A replaced or conversation-scoped chat history invalidates only the
        // cursor. Previously imported summaries remain user memory and must not
        // be deleted as a side effect of a history mismatch.
        summarized = 0;
        store.set_meta(character_id, "summarized", "0")?;
    }
    let cursor_value = summarized.to_string();
    if store.get_meta(character_id, "summarized")?.as_deref() != Some(cursor_value.as_str()) {
        store.set_meta(character_id, "summarized", &cursor_value)?;
    }
    let eligible = rows
        .len()
        .saturating_sub(window)
        .saturating_sub(SUMMARY_KEEP);
    if eligible.saturating_sub(summarized) < SUMMARY_CHUNK {
        return Ok(false);
    }
    let end = eligible.min(summarized.saturating_add(SUMMARY_CHUNK));
    let chunk = &rows[summarized..end];
    write_summary(store, character_id, chunk, summarized, now)?;
    store.set_meta(character_id, "summarized", &end.to_string())?;
    consolidate_summaries(store, character_id)?;
    Ok(true)
}

/// Id of the newest chat message that is already summarized (or erased by Forget All).
pub fn summary_cursor(store: &MemoryStore, character_id: &CharacterId) -> Result<u64, MemoryError> {
    let mut cursor = 0;
    for key in ["summary_cursor", "summary_floor"] {
        if let Some(value) = store.get_meta(character_id, key)? {
            let value = value
                .parse::<u64>()
                .map_err(|_| MemoryError::CorruptDatabase("invalid summary cursor".to_owned()))?;
            cursor = cursor.max(value);
        }
    }
    Ok(cursor)
}

/// Fold one chunk of aged-out messages (chronological, after `summary_cursor`) into a summary.
/// The cursor is a message id, so deleted conversations cannot shift it.
pub fn add_summary_chunk(
    store: &MemoryStore,
    character_id: &CharacterId,
    chunk: &[HistoryMessage],
    now: i64,
) -> Result<(), MemoryError> {
    let Some(last) = chunk.last() else {
        return Ok(());
    };
    if now < 0 || last.id.parse::<u64>().is_err() {
        return Err(MemoryError::InvalidInput("invalid summary chunk"));
    }
    write_summary(store, character_id, chunk, 0, now)?;
    store.set_meta(character_id, "summary_cursor", &last.id)?;
    consolidate_summaries(store, character_id)?;
    Ok(())
}

fn write_summary(
    store: &MemoryStore,
    character_id: &CharacterId,
    chunk: &[HistoryMessage],
    offset_base: usize,
    now: i64,
) -> Result<(), MemoryError> {
    let summary_text = crate::prompt::summarize(chunk);
    if summary_text.trim().is_empty() {
        return Ok(());
    }
    let source_ids: Vec<String> = chunk
        .iter()
        .enumerate()
        .map(|(offset, message)| {
            if message.id.trim().is_empty() {
                format!(
                    "row:{}:{:016x}",
                    offset_base + offset,
                    stable_hash(&format!("{}|{}", message.role, message.content))
                )
            } else {
                message.id.clone()
            }
        })
        .collect();
    let encoded = serde_json::to_string(&source_ids)?;
    let id = format!("summary-{:016x}", stable_hash(&encoded));
    let dated = format!(
        "(summary written {}) {summary_text}",
        crate::prompt::format_date(now)
    );
    store.put_summary(
        character_id,
        &SummaryRecord {
            id,
            text: dated,
            ts: now,
            count: chunk.len() as i64,
            source_ids: encoded,
        },
    )
}

/// Merge the oldest summaries once the active set grows beyond the display horizon.
/// The merged record retains the union of every source message id.
pub fn consolidate_summaries(
    store: &MemoryStore,
    character_id: &CharacterId,
) -> Result<bool, MemoryError> {
    let mut changed = false;
    loop {
        let mut summaries = store.list_summaries(character_id, 10_000)?;
        if summaries.len() <= 12 {
            break;
        }
        summaries.sort_by_key(|summary| summary.ts);
        let merge_count = summaries.len().saturating_sub(11).clamp(2, 4);
        let merging = &summaries[..merge_count];
        let mut source_ids = Vec::<String>::new();
        let mut text_parts = Vec::<String>::new();
        let mut count = 0i64;
        let mut ts = 0i64;
        for summary in merging {
            let ids: Vec<String> = serde_json::from_str(&summary.source_ids)?;
            for id in ids {
                if !source_ids.contains(&id) {
                    source_ids.push(id);
                }
            }
            if !summary.text.trim().is_empty() {
                text_parts.push(summary.text.clone());
            }
            count = count.saturating_add(summary.count);
            ts = ts.max(summary.ts);
        }
        let encoded = serde_json::to_string(&source_ids)?;
        let id = format!("summary-{:016x}", stable_hash(&encoded));
        store.put_summary(
            character_id,
            &SummaryRecord {
                id: id.clone(),
                text: text_parts.join(" | ").chars().take(700).collect(),
                ts,
                count,
                source_ids: encoded,
            },
        )?;
        for summary in merging {
            if summary.id != id {
                store.delete_summary(character_id, &summary.id)?;
            }
        }
        changed = true;
    }
    Ok(changed)
}

pub fn archive_expired(
    store: &MemoryStore,
    character_id: &CharacterId,
    now: i64,
) -> Result<SweepReport, MemoryError> {
    if now < 0 {
        return Err(MemoryError::InvalidInput(
            "sweep timestamp must be non-negative",
        ));
    }
    let (archived_expired, archived_superseded) = store.archive_due_facts(
        character_id,
        now,
        now.saturating_sub(SUPERSEDED_ARCHIVE_AGE).max(0),
    )?;
    Ok(SweepReport {
        archived_expired,
        archived_superseded,
    })
}

pub fn restore_fact(
    store: &MemoryStore,
    character_id: &CharacterId,
    fact_id: &FactId,
    now: i64,
) -> Result<FactRecord, MemoryError> {
    if now < 0 {
        return Err(MemoryError::InvalidInput(
            "restore timestamp must be non-negative",
        ));
    }
    let fact = store
        .get_fact(character_id, fact_id)?
        .ok_or_else(|| MemoryError::FactNotFound(fact_id.to_string()))?;
    let mut draft = draft_from(&fact, "active");
    if draft.valid_to.is_some_and(|expiry| expiry <= now) {
        draft.valid_to = None;
    }
    store.update_fact(character_id, fact_id, &draft, now)
}

pub fn initiative_candidates(
    store: &MemoryStore,
    character_id: &CharacterId,
    now: i64,
) -> Result<Vec<MemoryCandidate>, MemoryError> {
    if now < 0 {
        return Err(MemoryError::InvalidInput(
            "candidate timestamp must be non-negative",
        ));
    }
    let items = list_items(store, character_id, false, 10_000, now)?;
    let mut candidates = Vec::new();
    for item in items
        .into_iter()
        .filter(|item| item.group == "moment" && matches!(item.kind.as_str(), "event" | "promise"))
    {
        let candidate = MemoryCandidate {
            contract_version: kira_core::CROSS_DOMAIN_CONTRACT_VERSION,
            character_id: character_id.clone(),
            candidate_id: item.id,
            kind: item.kind,
            text: item.text,
            created_at: item.ts as f64,
            relevance: None,
        };
        candidate.validate().map_err(|_| {
            MemoryError::InvalidInput("stored Initiative candidate violates the shared contract")
        })?;
        candidates.push(candidate);
    }
    if candidates.len() > 64 {
        let excess = candidates.len() - 64;
        candidates.drain(..excess);
    }
    Ok(candidates)
}

pub fn list_items(
    store: &MemoryStore,
    character_id: &CharacterId,
    include_archived: bool,
    limit: usize,
    now: i64,
) -> Result<Vec<MemoryItem>, MemoryError> {
    if now < 0 {
        return Err(MemoryError::InvalidInput(
            "list timestamp must be non-negative",
        ));
    }
    let mut items = Vec::new();
    for fact in store.list_facts(character_id, include_archived, limit)? {
        let is_moment = matches!(
            fact.predicate.as_str(),
            "event" | "promise" | "joke" | "moment"
        ) || fact.category == "event";
        if !include_archived
            && (fact.valid_from > now || fact.valid_to.is_some_and(|expiry| expiry <= now))
        {
            continue;
        }
        items.push(MemoryItem {
            id: fact.id.to_string(),
            group: if is_moment { "moment" } else { "fact" }.to_owned(),
            kind: fact.predicate.clone(),
            text: fact.text.clone(),
            ts: fact.created_at,
            archived: fact.tier == "archive",
        });
    }
    for summary in store.list_summaries(character_id, limit)? {
        items.push(MemoryItem {
            id: summary.id,
            group: "summary".to_owned(),
            kind: "summary".to_owned(),
            text: summary.text,
            ts: summary.ts,
            archived: false,
        });
    }
    items.sort_by_key(|item| item.ts);
    if items.len() > limit {
        items.drain(..items.len() - limit);
    }
    Ok(items)
}

/// Stable fact IDs survive edits. Invalidated evidence and index refresh share the edit transaction.
pub fn update_item(
    store: &MemoryStore,
    character_id: &CharacterId,
    item_id: &str,
    text: &str,
    now: i64,
) -> Result<bool, MemoryError> {
    let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if text.chars().count() < 2 || text.chars().count() > 200 {
        return Err(MemoryError::InvalidInput(
            "edited memory text is outside the supported range",
        ));
    }
    if let Ok(fact_id) = FactId::parse(character_id, item_id.to_owned()) {
        if store.get_fact(character_id, &fact_id)?.is_some() {
            store.edit_fact_text(character_id, &fact_id, &text, now)?;
            return Ok(true);
        }
    }
    if let Some(summary) = store.get_summary(character_id, item_id)? {
        store.put_summary(
            character_id,
            &SummaryRecord {
                id: summary.id,
                text,
                ts: summary.ts,
                count: summary.count,
                source_ids: summary.source_ids,
            },
        )?;
        return Ok(true);
    }
    Ok(false)
}

pub fn delete_item(
    store: &MemoryStore,
    character_id: &CharacterId,
    item_id: &str,
) -> Result<bool, MemoryError> {
    if let Ok(fact_id) = FactId::parse(character_id, item_id.to_owned()) {
        if store.get_fact(character_id, &fact_id)?.is_some() {
            return store.delete_fact(character_id, &fact_id);
        }
    }
    store.delete_summary(character_id, item_id)
}

/// Conversation forget intentionally preserves facts, moments and observed habits.
pub fn forget_conversation(
    store: &MemoryStore,
    character_id: &CharacterId,
) -> Result<usize, MemoryError> {
    store.clear_conversation_memory(character_id)
}

/// Add a manually authored note with optional verifiable source text; both fact and evidence commit together.
pub fn add_note(
    store: &MemoryStore,
    character_id: &CharacterId,
    text: &str,
    quote: Option<&str>,
    now: i64,
) -> Result<FactRecord, MemoryError> {
    store.add_note(character_id, text, quote, now)
}

/// Forget-all is one transaction and advances the history watermark to prevent re-import.
pub fn forget_all(
    store: &MemoryStore,
    character_id: &CharacterId,
    history_watermark: &str,
) -> Result<(), MemoryError> {
    store.clear_all_memory(character_id, history_watermark)
}

#[allow(clippy::field_reassign_with_default)]
pub fn stats(store: &MemoryStore, character_id: &CharacterId) -> Result<MemoryStats, MemoryError> {
    let counts = store.memory_counts(character_id)?;
    let mut result = MemoryStats::default();
    result.active_facts = counts.active_facts;
    result.archived_facts = counts.archived_facts;
    result.superseded_facts = counts.superseded_facts;
    result.uncertain_facts = counts.uncertain_facts;
    result.summaries = counts.summaries;
    result.voice_samples = counts.voice_samples;
    result.habits_messages = counts.habits_messages;
    result.quarantine_items = counts.quarantine_items;
    result.archived_this_sweep = match store.get_meta(character_id, "last_archive_count")? {
        Some(value) => value.parse::<usize>().map_err(|_| {
            MemoryError::CorruptDatabase("invalid last archive count metadata".to_owned())
        })?,
        None => 0,
    };
    result.history_watermark = store
        .get_meta(character_id, "history_watermark")?
        .unwrap_or_default();
    result.retention_policy = "No automatic fact deletion; expired events/promises and superseded facts older than 90 days are archived and remain restorable.".to_owned();
    Ok(result)
}

fn draft_from(fact: &FactRecord, tier: &str) -> FactDraft {
    let character = CharacterId::new(fact.character_id.clone()).ok();
    let supersedes = fact
        .supersedes
        .iter()
        .filter_map(|id| {
            let character = character.as_ref()?;
            FactId::parse(character, id.clone()).ok()
        })
        .collect();
    FactDraft {
        subject: fact.subject.clone(),
        predicate: fact.predicate.clone(),
        value: fact.value.clone(),
        text: fact.text.clone(),
        category: fact.category.clone(),
        status: fact.status.clone(),
        tier: tier.to_owned(),
        source_kind: fact.source_kind.clone(),
        valid_from: fact.valid_from,
        valid_to: fact.valid_to,
        supersedes,
        origin_key: fact.origin_key.clone(),
    }
}

fn stable_hash(value: &str) -> u64 {
    let mut hash = 0xcbf29ce484222325u64;
    for byte in value.as_bytes() {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x100000001b3);
    }
    hash
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        fs,
        path::PathBuf,
        time::{SystemTime, UNIX_EPOCH},
    };

    fn test_store() -> (PathBuf, MemoryStore, CharacterId) {
        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos());
        let root =
            std::env::temp_dir().join(format!("kira-memory-task4-{}-{stamp}", std::process::id()));
        fs::create_dir_all(&root).unwrap();
        let character = CharacterId::new("kira").unwrap();
        let store = MemoryStore::open(&root, &character).unwrap();
        (root, store, character)
    }

    fn fact(now: i64, valid_to: Option<i64>) -> FactDraft {
        FactDraft {
            subject: "user".to_owned(),
            predicate: "event".to_owned(),
            value: "exam".to_owned(),
            text: "The user has an exam".to_owned(),
            category: "event".to_owned(),
            status: "active".to_owned(),
            tier: "active".to_owned(),
            source_kind: "user".to_owned(),
            valid_from: now,
            valid_to,
            supersedes: Vec::new(),
            origin_key: None,
        }
    }

    #[test]
    fn archived_expired_moments_remain_visible_in_archive_window() {
        let (root, store, character) = test_store();
        let created = store
            .create_fact(&character, &fact(10, Some(20)), 10)
            .unwrap();
        archive_expired(&store, &character, 21).unwrap();
        let active = list_items(&store, &character, false, 20, 21).unwrap();
        assert!(!active.iter().any(|item| item.id == created.id.to_string()));
        let archived = list_items(&store, &character, true, 20, 21).unwrap();
        assert!(archived
            .iter()
            .any(|item| item.id == created.id.to_string() && item.archived));
        drop(store);
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn memory_window_hides_expired_and_future_facts_from_active_view() {
        let (root, store, character) = test_store();
        let mut expired = fact(10, Some(20));
        expired.predicate = "note".to_owned();
        expired.category = "permanent".to_owned();
        let expired = store.create_fact(&character, &expired, 10).unwrap();
        let mut future = fact(30, None);
        future.predicate = "note".to_owned();
        future.category = "permanent".to_owned();
        let future = store.create_fact(&character, &future, 10).unwrap();

        let active = list_items(&store, &character, false, 20, 21).unwrap();
        assert!(active.iter().all(|item| item.id != expired.id.as_str()));
        assert!(active.iter().all(|item| item.id != future.id.as_str()));
        let complete = list_items(&store, &character, true, 20, 21).unwrap();
        assert!(complete.iter().any(|item| item.id == expired.id.as_str()));
        assert!(complete.iter().any(|item| item.id == future.id.as_str()));
        drop(store);
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn summary_hash_is_stable() {
        assert_eq!(stable_hash("same"), stable_hash("same"));
        assert_ne!(stable_hash("same"), stable_hash("other"));
    }

    #[test]
    fn summary_memory_window_edit_and_delete_use_direct_id_lookup() {
        let (root, store, character) = test_store();
        let summary = SummaryRecord {
            id: "summary-direct-lookup".to_owned(),
            text: "An original summary".to_owned(),
            ts: 10,
            count: 2,
            source_ids: "[\"m1\",\"m2\"]".to_owned(),
        };
        store.put_summary(&character, &summary).unwrap();
        assert!(update_item(&store, &character, &summary.id, "An edited summary", 20).unwrap());
        let updated = store.get_summary(&character, &summary.id).unwrap().unwrap();
        assert_eq!(updated.text, "An edited summary");
        assert!(delete_item(&store, &character, &summary.id).unwrap());
        assert!(store
            .get_summary(&character, &summary.id)
            .unwrap()
            .is_none());
        drop(store);
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn archive_restore_and_stats_preserve_fact_identity() {
        let (root, store, character) = test_store();
        let created = store
            .create_fact(&character, &fact(10, Some(20)), 10)
            .unwrap();
        let report = archive_expired(&store, &character, 21).unwrap();
        assert_eq!(report.archived_expired, 1);
        let counts = stats(&store, &character).unwrap();
        assert_eq!(counts.archived_facts, 1);
        let restored = restore_fact(&store, &character, &created.id, 22).unwrap();
        assert_eq!(restored.id, created.id);
        assert_eq!(restored.tier, "active");
        assert_eq!(restored.valid_to, None);
        drop(store);
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn editing_fact_keeps_id_and_invalidates_old_evidence_atomically() {
        let (root, store, character) = test_store();
        let created = store.create_fact(&character, &fact(10, None), 10).unwrap();
        store
            .add_evidence(
                &character,
                &created.id,
                Some("m1"),
                "user",
                "I have an exam",
                10,
            )
            .unwrap();
        assert!(update_item(
            &store,
            &character,
            created.id.as_str(),
            "The user has a new appointment",
            20
        )
        .unwrap());
        let edited = store.get_fact(&character, &created.id).unwrap().unwrap();
        assert_eq!(edited.id, created.id);
        assert_eq!(edited.text, "The user has a new appointment");
        assert!(store
            .evidence_for_fact(&character, &created.id)
            .unwrap()
            .is_empty());
        drop(store);
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn forget_all_is_atomic_and_advances_history_watermark() {
        let (root, store, character) = test_store();
        store.create_fact(&character, &fact(10, None), 10).unwrap();
        forget_all(&store, &character, "900").unwrap();
        assert!(store.list_facts(&character, true, 100).unwrap().is_empty());
        assert_eq!(
            store
                .get_meta(&character, "history_watermark")
                .unwrap()
                .as_deref(),
            Some("900")
        );
        assert_eq!(
            store
                .get_meta(&character, "writer_cursor")
                .unwrap()
                .as_deref(),
            Some("900")
        );
        drop(store);
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn maintain_summarizes_aged_messages_with_source_ids() {
        let (root, store, character) = test_store();
        let rows = (0..100)
            .map(|index| HistoryMessage {
                id: format!("message-{index}"),
                role: "user".to_owned(),
                content: format!("The user discussed topic number {index} in detail"),
                state_labels: if index % 2 == 0 {
                    vec!["excited".to_owned()]
                } else {
                    Vec::new()
                },
            })
            .collect::<Vec<_>>();
        assert!(needs_summary(&store, &character, rows.len(), 30).unwrap());
        assert!(maintain(&store, &character, &rows, 30, 1_800_000_000).unwrap());
        let summaries = store.list_summaries(&character, 10).unwrap();
        assert_eq!(summaries.len(), 1);
        let source_ids: Vec<String> = serde_json::from_str(&summaries[0].source_ids).unwrap();
        assert_eq!(source_ids.len(), SUMMARY_CHUNK);
        assert_eq!(source_ids[0], "message-0");
        assert_eq!(source_ids[SUMMARY_CHUNK - 1], "message-29");
        assert!(!needs_summary(&store, &character, rows.len(), 30).unwrap());
        drop(store);
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn consolidation_preserves_every_source_message_id() {
        let (root, store, character) = test_store();
        for index in 0..13 {
            store
                .put_summary(
                    &character,
                    &SummaryRecord {
                        id: format!("summary-{index}"),
                        text: format!("summary text {index}"),
                        ts: index,
                        count: 1,
                        source_ids: serde_json::to_string(&vec![format!("message-{index}")])
                            .unwrap(),
                    },
                )
                .unwrap();
        }
        assert!(consolidate_summaries(&store, &character).unwrap());
        let summaries = store.list_summaries(&character, 20).unwrap();
        assert_eq!(summaries.len(), 12);
        let mut source_ids = Vec::new();
        for summary in summaries {
            let ids: Vec<String> = serde_json::from_str(&summary.source_ids).unwrap();
            source_ids.extend(ids);
        }
        source_ids.sort();
        assert_eq!(source_ids.len(), 13);
        assert_eq!(source_ids.first().map(String::as_str), Some("message-0"));
        assert_eq!(source_ids.last().map(String::as_str), Some("message-9"));
        drop(store);
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn forget_conversation_keeps_facts_and_habits() {
        let (root, store, character) = test_store();
        store.create_fact(&character, &fact(10, None), 10).unwrap();
        store
            .put_summary(
                &character,
                &SummaryRecord {
                    id: "summary-test".to_owned(),
                    text: "old conversation".to_owned(),
                    ts: 10,
                    count: 1,
                    source_ids: "[\"m1\"]".to_owned(),
                },
            )
            .unwrap();
        store
            .put_voice_sample(
                &character,
                &crate::store::VoiceSampleRecord {
                    id: "voice-test".to_owned(),
                    text: "A sufficiently long voice sample".to_owned(),
                    ts: 10,
                },
            )
            .unwrap();
        store
            .set_habits(
                &character,
                &crate::store::HabitRecord {
                    hour_counts: vec![0; 24],
                    messages: 15,
                    chars: 300,
                    first_seen: Some(1),
                    first_seen_date: Some("2026-01-01".to_owned()),
                    days: vec!["2026-01-01".to_owned()],
                },
            )
            .unwrap();
        assert_eq!(forget_conversation(&store, &character).unwrap(), 2);
        assert_eq!(store.list_facts(&character, false, 10).unwrap().len(), 1);
        assert_eq!(store.get_habits(&character).unwrap().unwrap().messages, 15);
        assert!(store.list_summaries(&character, 10).unwrap().is_empty());
        assert!(store.list_voice_samples(&character, 10).unwrap().is_empty());
        drop(store);
        let _ = fs::remove_dir_all(root);
    }
}

#[cfg(test)]
mod summary_cursor_tests {
    use super::*;

    #[test]
    fn chunk_advances_the_id_cursor_and_forget_all_raises_the_floor() {
        let dir = std::env::temp_dir().join(format!("kira-summary-cursor-{}", std::process::id()));
        let id = CharacterId::new("kira").unwrap();
        let store = MemoryStore::open(&dir, &id).unwrap();
        let chunk: Vec<_> = (1..=30)
            .map(|n| HistoryMessage {
                id: n.to_string(),
                role: "user".to_owned(),
                content: format!("message number {n} about the trip to Shiraz"),
                state_labels: Vec::new(),
            })
            .collect();
        add_summary_chunk(&store, &id, &chunk, 1_800_000_000).unwrap();
        assert_eq!(summary_cursor(&store, &id).unwrap(), 30);
        assert_eq!(store.list_summaries(&id, 10).unwrap().len(), 1);
        store.clear_all_memory(&id, "90").unwrap();
        assert_eq!(summary_cursor(&store, &id).unwrap(), 90);
        drop(store);
        let _ = std::fs::remove_dir_all(dir);
    }
}
