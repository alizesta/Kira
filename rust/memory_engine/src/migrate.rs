//! Legacy memory import and post-migration verification; kept outside the PyO3 bridge.
use crate::{
    lifecycle,
    store::{FactDraft, FactRecord, HabitRecord, MemoryStore, SummaryRecord, VoiceSampleRecord},
    CharacterId, FactId, MemoryError,
};
use serde_json::{json, Value};

const MAX_MIGRATION_ITEMS: usize = 100_000;
const MAX_EVIDENCE_PER_FACT: usize = 100_000;
const MAX_TOTAL_EVIDENCE: usize = 1_000_000;

fn legacy_fact_matches(record: &FactRecord, draft: &FactDraft) -> bool {
    record.subject == draft.subject
        && record.predicate == draft.predicate
        && record.value == draft.value
        && record.text == draft.text
        && record.category == draft.category
        && record.status == draft.status
        && record.tier == draft.tier
        && record.source_kind == draft.source_kind
        && record.valid_from == draft.valid_from
        && record.valid_to == draft.valid_to
        && record.legacy == draft.legacy
        && record.origin_key == draft.origin_key
}

fn read_bundle_array(
    object: &serde_json::Map<String, Value>,
    key: &'static str,
) -> Result<Vec<Value>, MemoryError> {
    match object.get(key) {
        None => Ok(Vec::new()),
        Some(Value::Array(items)) => Ok(items.clone()),
        Some(_) => Err(MemoryError::InvalidInput("legacy bundle collection must be an array")),
    }
}

fn validate_collection_limit(
    actual: usize,
    maximum: usize,
    collection: &'static str,
) -> Result<(), MemoryError> {
    if actual > maximum {
        return Err(MemoryError::InvalidInput(collection));
    }
    Ok(())
}

fn validate_bundle_limits(
    facts: &[Value],
    summaries: &[Value],
    voices: &[Value],
    quarantine: &[Value],
) -> Result<(), MemoryError> {
    validate_collection_limit(facts.len(), MAX_MIGRATION_ITEMS, "legacy fact count exceeds migration limit")?;
    validate_collection_limit(summaries.len(), MAX_MIGRATION_ITEMS, "legacy summary count exceeds migration limit")?;
    validate_collection_limit(voices.len(), MAX_MIGRATION_ITEMS, "legacy voice count exceeds migration limit")?;
    validate_collection_limit(quarantine.len(), MAX_MIGRATION_ITEMS, "legacy quarantine count exceeds migration limit")?;
    let mut total_evidence = 0usize;
    for fact in facts {
        match fact.get("evidence") {
            None | Some(Value::Null) => {}
            Some(Value::Array(evidence)) => {
                validate_collection_limit(evidence.len(), MAX_EVIDENCE_PER_FACT, "legacy evidence count exceeds per-fact migration limit")?;
                total_evidence = total_evidence.checked_add(evidence.len())
                    .ok_or(MemoryError::InvalidInput("legacy evidence count overflow"))?;
            }
            Some(_) => return Err(MemoryError::InvalidInput("legacy fact evidence must be an array")),
        }
        match fact.get("supersedes") {
            None | Some(Value::Null) => {}
            Some(Value::Array(values)) if values.iter().all(|value| {
                value.as_str().is_some_and(|id| !id.trim().is_empty())
            }) => {}
            Some(Value::String(raw)) => {
                let values = serde_json::from_str::<Vec<String>>(raw)
                    .map_err(|_| MemoryError::InvalidInput("legacy fact supersedes JSON is invalid"))?;
                if values.iter().any(|id| id.trim().is_empty()) {
                    return Err(MemoryError::InvalidInput("legacy fact supersedes contains an empty ID"));
                }
            }
            Some(_) => return Err(MemoryError::InvalidInput("legacy fact supersedes must be an ID array")),
        }
        match fact.get("legacy_aliases") {
            None | Some(Value::Null) => {}
            Some(Value::Array(values)) if values.iter().all(|value| {
                value.as_str().is_some_and(|id| !id.trim().is_empty())
            }) => {}
            Some(_) => return Err(MemoryError::InvalidInput("legacy fact aliases must be non-empty string IDs")),
        }
    }
    validate_collection_limit(total_evidence, MAX_TOTAL_EVIDENCE, "legacy evidence count exceeds total migration limit")?;
    Ok(())
}

fn valid_legacy_day_key(value: &str) -> bool {
    let bytes = value.as_bytes();
    if bytes.len() != 10 || bytes[4] != b'-' || bytes[7] != b'-'
        || !bytes.iter().enumerate().all(|(index, byte)| index == 4 || index == 7 || byte.is_ascii_digit())
    {
        return false;
    }
    let year = value[0..4].parse::<u32>().ok();
    let month = value[5..7].parse::<u32>().ok();
    let day = value[8..10].parse::<u32>().ok();
    let (Some(year), Some(month), Some(day)) = (year, month, day) else { return false; };
    if year == 0 { return false; }
    let leap = year % 4 == 0 && (year % 100 != 0 || year % 400 == 0);
    let days_in_month = match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if leap => 29,
        2 => 28,
        _ => return false,
    };
    (1..=days_in_month).contains(&day)
}

fn legacy_counter(value: Option<&Value>, field: &'static str) -> Result<u64, MemoryError> {
    let Some(value) = value else { return Ok(0); };
    if value.is_null() { return Ok(0); }
    let number = value.as_u64().or_else(|| {
        value.as_f64().filter(|number| number.is_finite() && *number >= 0.0 && *number <= 1_000_000_000.0)
            .map(|number| number as u64)
    }).ok_or(MemoryError::InvalidInput(field))?;
    if number > 1_000_000_000 {
        return Err(MemoryError::InvalidInput(field));
    }
    Ok(number)
}

fn parse_legacy_habits(value: Option<&Value>) -> Result<Option<HabitRecord>, MemoryError> {
    let Some(value) = value else { return Ok(None); };
    if value.is_null() { return Ok(None); }
    let row = value.as_object().ok_or(MemoryError::InvalidInput("legacy habits must be an object"))?;

    let hours = match row.get("hours") {
        None => vec![0; 24],
        Some(Value::Array(values)) if values.len() == 24 => values.iter()
            .map(|value| legacy_counter(Some(value), "legacy habit hour counter is invalid"))
            .collect::<Result<Vec<_>, _>>()?,
        Some(_) => return Err(MemoryError::InvalidInput("legacy habit hours must contain 24 valid counters")),
    };
    let messages = legacy_counter(row.get("messages"), "legacy habit message counter is invalid")?;
    let chars = legacy_counter(row.get("chars"), "legacy habit character counter is invalid")?;

    let days = match row.get("days") {
        None => Vec::new(),
        Some(Value::Array(values)) if values.len() <= 400 => {
            let mut days = Vec::with_capacity(values.len());
            for value in values {
                let day = value.as_str().ok_or(MemoryError::InvalidInput("legacy habit day must be a date string"))?;
                if !valid_legacy_day_key(day) || days.iter().any(|existing| existing.as_str() == day) {
                    return Err(MemoryError::InvalidInput("legacy habit day is invalid or duplicated"));
                }
                days.push(day.to_owned());
            }
            days
        }
        Some(_) => return Err(MemoryError::InvalidInput("legacy habit days exceed the supported shape")),
    };

    let first_seen = match row.get("first_seen") {
        None | Some(Value::Null) => None,
        Some(value) => {
            let timestamp = value.as_i64().or_else(|| value.as_f64()
                .filter(|number| number.is_finite() && *number >= 0.0 && *number <= 4_102_444_800.0)
                .map(|number| number as i64))
                .filter(|number| *number >= 0 && *number <= 4_102_444_800)
                .ok_or(MemoryError::InvalidInput("legacy first_seen timestamp is invalid"))?;
            Some(timestamp)
        }
    };
    let first_seen_date = match row.get("first_seen_date") {
        None | Some(Value::Null) => None,
        Some(Value::String(day)) if valid_legacy_day_key(day) => Some(day.clone()),
        Some(_) => return Err(MemoryError::InvalidInput("legacy first_seen_date is invalid")),
    };

    Ok(Some(HabitRecord {
        hour_counts: hours,
        messages,
        chars,
        first_seen,
        first_seen_date,
        days,
    }))
}

pub fn import_legacy_bundle(
    store: &MemoryStore,
    character: &CharacterId,
    bundle: Value,
    now: i64,
) -> Result<String, MemoryError> {
    let object = bundle.as_object().ok_or_else(|| MemoryError::InvalidInput("legacy bundle must be an object"))?;
    let facts = read_bundle_array(object, "facts")?;
    let summaries = read_bundle_array(object, "summaries")?;
    let voices = read_bundle_array(object, "voice")?;
    let quarantine = read_bundle_array(object, "quarantine")?;
    let habits = parse_legacy_habits(object.get("habits"))?;
    let metadata = object.get("metadata").and_then(Value::as_object).cloned().unwrap_or_default();
    validate_bundle_limits(&facts, &summaries, &voices, &quarantine)?;
    let mut fact_ids = std::collections::HashMap::<String, FactId>::new();
    let mut fact_count = 0usize;
    let mut evidence_count = 0usize;
    let mut rejected = 0usize;

    for item in facts.iter() {
        let Some(row) = item.as_object() else { rejected += 1; continue; };
        let legacy_id = row.get("legacy_id").and_then(Value::as_str).unwrap_or_default().trim();
        let subject = row.get("subject").and_then(Value::as_str).unwrap_or("user").to_owned();
        let predicate = row.get("predicate").and_then(Value::as_str).unwrap_or("note").to_owned();
        let value = row.get("value").and_then(Value::as_str).unwrap_or_default().to_owned();
        let text = row.get("text").and_then(Value::as_str).unwrap_or(&value).to_owned();
        if legacy_id.is_empty() || value.trim().is_empty() || text.trim().is_empty() { rejected += 1; continue; }
        let timestamp = |key: &str, fallback: i64| -> i64 {
            row.get(key).and_then(|v| v.as_i64().or_else(|| v.as_f64().filter(|n| n.is_finite()).map(|n| n as i64))).unwrap_or(fallback).max(0)
        };
        let category = match row.get("category").and_then(Value::as_str) {
            Some("permanent" | "temporary" | "event" | "unverified") => row.get("category").and_then(Value::as_str).unwrap_or("unverified"),
            _ => "unverified",
        };
        let status = match row.get("status").and_then(Value::as_str) {
            Some("active" | "superseded" | "uncertain" | "retracted") => row.get("status").and_then(Value::as_str).unwrap_or("active"),
            _ => "active",
        };
        let tier = if row.get("tier").and_then(Value::as_str) == Some("archive") { "archive" } else { "active" };
        let created_at = timestamp("created_at", timestamp("valid_from", now));
        let valid_to = row.get("valid_to").and_then(|v| v.as_i64().or_else(|| v.as_f64().filter(|n| n.is_finite()).map(|n| n as i64)));
        let draft = FactDraft {
            subject, predicate, value, text, category: category.to_owned(),
            status: status.to_owned(), tier: tier.to_owned(), source_kind: "legacy".to_owned(),
            valid_from: timestamp("valid_from", created_at), valid_to,
            supersedes: Vec::new(), legacy: true, origin_key: Some(legacy_id.to_owned()),
        };
        let record = store.create_fact(&character, &draft, timestamp("updated_at", created_at))?;
        if !legacy_fact_matches(&record, &draft) {
            return Err(MemoryError::InvalidInput("legacy fact origin conflicts with an existing native fact"));
        }
        fact_ids.insert(legacy_id.to_owned(), record.id.clone());
        if let Some(aliases) = row.get("legacy_aliases").and_then(Value::as_array) {
            for alias in aliases.iter().filter_map(Value::as_str) {
                if !alias.trim().is_empty() { fact_ids.insert(alias.to_owned(), record.id.clone()); }
            }
        }
        fact_count += 1;

        if let Some(evidence) = row.get("evidence").and_then(Value::as_array) {
            for proof in evidence.iter() {
                let Some(proof) = proof.as_object() else { rejected += 1; continue; };
                let quote = proof.get("quote").and_then(Value::as_str).unwrap_or_default();
                let speaker = proof.get("speaker").and_then(Value::as_str).unwrap_or("user");
                let source_text = proof.get("source_text").and_then(Value::as_str);
                if quote.trim().is_empty() || !matches!(speaker, "user" | "assistant" | "system" | "tool")
                    || source_text.is_some_and(|source| !crate::text::quote_in(quote, source)) {
                    rejected += 1; continue;
                }
                let message_id = proof.get("message_id").filter(|value| !value.is_null())
                    .map(|value| if let Some(text)=value.as_str(){text.to_owned()}else{value.to_string()});
                let evidence_at = proof.get("created_at")
                    .and_then(|v| v.as_i64().or_else(|| v.as_f64().filter(|n| n.is_finite()).map(|n| n as i64)))
                    .unwrap_or(created_at).max(0);
                store.add_evidence(&character, &record.id, message_id.as_deref(), speaker, quote, evidence_at)?;
                // Count validated source rows, not only new inserts. This keeps reports
                // stable when an interrupted migration is retried.
                evidence_count += 1;
            }
        }
    }

    // Resolve legacy supersedes IDs only after every fact has a stable native ID.
    for item in facts.iter() {
        let Some(row) = item.as_object() else { continue; };
        let legacy_id = row.get("legacy_id").and_then(Value::as_str).unwrap_or_default();
        let Some(fact_id) = fact_ids.get(legacy_id).cloned() else { continue; };
        let supersedes_value = row.get("supersedes");
        let supersedes_rows: Vec<String> = match supersedes_value {
            Some(Value::Array(values)) => values.iter().filter_map(Value::as_str).map(str::to_owned).collect(),
            Some(Value::String(raw)) => serde_json::from_str::<Vec<String>>(raw)?,
            _ => Vec::new(),
        };
        let mut supersedes = Vec::<FactId>::new();
        for old_id in &supersedes_rows {
            if let Some(native_id) = fact_ids.get(old_id) {
                if native_id != &fact_id && !supersedes.contains(native_id) {
                    supersedes.push(native_id.clone());
                }
            }
        }
        if supersedes.is_empty() { continue; }
        let timestamp = |key: &str, fallback: i64| -> i64 {
            row.get(key).and_then(|v| v.as_i64().or_else(|| v.as_f64().filter(|n| n.is_finite()).map(|n| n as i64))).unwrap_or(fallback).max(0)
        };
        let created_at = timestamp("created_at", timestamp("valid_from", now));
        let valid_to = row.get("valid_to").and_then(|v| v.as_i64().or_else(|| v.as_f64().filter(|n| n.is_finite()).map(|n| n as i64)));
        let draft = FactDraft {
            subject: row.get("subject").and_then(Value::as_str).unwrap_or("user").to_owned(),
            predicate: row.get("predicate").and_then(Value::as_str).unwrap_or("note").to_owned(),
            value: row.get("value").and_then(Value::as_str).unwrap_or_default().to_owned(),
            text: row.get("text").and_then(Value::as_str).unwrap_or_default().to_owned(),
            category: match row.get("category").and_then(Value::as_str) {
                Some("permanent" | "temporary" | "event" | "unverified") => row.get("category").and_then(Value::as_str).unwrap_or("unverified").to_owned(),
                _ => "unverified".to_owned(),
            },
            status: match row.get("status").and_then(Value::as_str) {
                Some("active" | "superseded" | "uncertain" | "retracted") => row.get("status").and_then(Value::as_str).unwrap_or("active").to_owned(),
                _ => "active".to_owned(),
            },
            tier: (if row.get("tier").and_then(Value::as_str) == Some("archive") {"archive"} else {"active"}).to_owned(),
            source_kind: "legacy".to_owned(), valid_from: timestamp("valid_from", created_at), valid_to,
            supersedes, legacy: true, origin_key: Some(legacy_id.to_owned()),
        };
        store.update_fact(&character, &fact_id, &draft, timestamp("updated_at", created_at))?;
    }

    let mut summary_count = 0usize;
    for item in summaries.iter() {
        let Some(row) = item.as_object() else { rejected += 1; continue; };
        let id = row.get("id").and_then(Value::as_str).unwrap_or_default();
        let text = row.get("text").and_then(Value::as_str).unwrap_or_default();
        if id.trim().is_empty() || text.trim().is_empty() { rejected += 1; continue; }
        let source_ids = row.get("source_ids").map(|v| if v.is_string(){v.as_str().unwrap_or("[]").to_owned()}else{v.to_string()}).unwrap_or_else(|| "[]".to_owned());
        let count = row.get("count").and_then(Value::as_i64).unwrap_or(0).max(0);
        let ts = row.get("ts").and_then(|v| v.as_i64().or_else(|| v.as_f64().filter(|n| n.is_finite()).map(|n| n as i64))).unwrap_or(now).max(0);
        store.put_summary(&character, &SummaryRecord { id:id.to_owned(), text:text.to_owned(), ts, count, source_ids })?;
        summary_count += 1;
    }

    let mut voice_count = 0usize;
    for item in voices.iter() {
        let (id, text, ts) = if let Some(row) = item.as_object() {
            (row.get("id").and_then(Value::as_str).unwrap_or_default().to_owned(),
             row.get("text").and_then(Value::as_str).unwrap_or_default().to_owned(),
             row.get("ts").and_then(|v| v.as_i64().or_else(|| v.as_f64().filter(|n| n.is_finite()).map(|n| n as i64))).unwrap_or(now).max(0))
        } else if let Some(text) = item.as_str() {
            (stable_voice_id(text), text.to_owned(), now)
        } else { rejected += 1; continue; };
        if id.trim().is_empty() || text.trim().is_empty() { rejected += 1; continue; }
        store.put_voice_sample(&character, &VoiceSampleRecord { id, text, ts })?;
        voice_count += 1;
    }

    if let Some(habits) = habits.as_ref() {
        store.set_habits(&character, habits)?;
    }
    let mut quarantine_count = 0usize;
    for item in quarantine.iter() {
        let Some(row) = item.as_object() else { rejected += 1; continue; };
        let reason = row.get("reason").and_then(Value::as_str).unwrap_or("legacy quarantine");
        let payload = row.get("payload").and_then(Value::as_str).unwrap_or("{}");
        let created_at = row.get("created_at").and_then(|v| v.as_i64().or_else(|| v.as_f64().filter(|n| n.is_finite()).map(|n| n as i64))).unwrap_or(now).max(0);
        store.quarantine(&character, reason, payload, created_at)?;
        quarantine_count += 1;
    }
    for (key, value) in metadata {
        if matches!(key.as_str(), "writer_cursor" | "history_watermark" | "summarized") {
            let value = if let Some(text) = value.as_str() { text.to_owned() } else { value.to_string() };
            store.set_meta(&character, &key, &value)?;
        }
    }
    Ok(json!({"facts":fact_count,"evidence":evidence_count,"summaries":summary_count,"voice":voice_count,"quarantine":quarantine_count,"rejected":rejected}).to_string())
}

pub fn verification(store: &MemoryStore, character: &CharacterId) -> Result<String, MemoryError> {
    let fact_origins = store.list_legacy_fact_origins(&character)?;
    let counts = store.memory_counts(&character)?;
    let facts = counts.active_facts + counts.archived_facts;
    let evidence = store.evidence_count(&character)?;
    let summary_ids = store.list_summary_ids(&character)?;
    let summaries = summary_ids.len();
    let voice_ids = store.list_voice_sample_ids(&character)?;
    let voice = voice_ids.len();
    let habits = store.get_habits(&character)?.is_some();
    let quarantine = lifecycle::stats(&store, &character)?.quarantine_items;
    Ok(json!({
        "facts":facts,"fact_origins":fact_origins,"evidence":evidence,
        "summaries":summaries,"summary_ids":summary_ids,
        "voice":voice,"voice_ids":voice_ids,"quarantine":quarantine,"habits":habits
    }).to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn legacy_origin_replay_rejects_conflicting_fact_content() {
        let character = CharacterId::new("kira").expect("valid test character");
        let draft = FactDraft {
            subject: "user".to_owned(),
            predicate: "likes".to_owned(),
            value: "tea".to_owned(),
            text: "User likes tea".to_owned(),
            category: "permanent".to_owned(),
            status: "active".to_owned(),
            tier: "active".to_owned(),
            source_kind: "legacy".to_owned(),
            valid_from: 10,
            valid_to: None,
            supersedes: Vec::new(),
            legacy: true,
            origin_key: Some("persona:tea".to_owned()),
        };
        let record = FactRecord {
            id: FactId::generate(&character),
            character_id: character.as_str().to_owned(),
            subject: draft.subject.clone(),
            predicate: draft.predicate.clone(),
            value: draft.value.clone(),
            text: draft.text.clone(),
            category: draft.category.clone(),
            status: draft.status.clone(),
            tier: draft.tier.clone(),
            source_kind: draft.source_kind.clone(),
            valid_from: draft.valid_from,
            valid_to: draft.valid_to,
            supersedes: Vec::new(),
            legacy: true,
            origin_key: draft.origin_key.clone(),
            created_at: 10,
            updated_at: 10,
        };
        assert!(legacy_fact_matches(&record, &draft));
        let mut conflicting = draft;
        conflicting.value = "coffee".to_owned();
        assert!(!legacy_fact_matches(&record, &conflicting));
    }

    #[test]
    fn legacy_supersession_links_reject_malformed_shapes() {
        let malformed_json = vec![json!({"supersedes": "not-json"})];
        assert!(validate_bundle_limits(&malformed_json, &[], &[], &[]).is_err());

        let malformed_ids = vec![json!({"supersedes": ["fact-1", 7]})];
        assert!(validate_bundle_limits(&malformed_ids, &[], &[], &[]).is_err());

        let malformed_aliases = vec![json!({"legacy_aliases": ["old-id", " "]})];
        assert!(validate_bundle_limits(&malformed_aliases, &[], &[], &[]).is_err());
    }

    #[test]
    fn legacy_habits_reject_invalid_counters_and_dates() {
        let invalid_hours = json!({"hours": vec![1; 23]});
        assert!(parse_legacy_habits(Some(&invalid_hours)).is_err());

        let invalid_counter = json!({"hours": vec![0; 24], "messages": -1});
        assert!(parse_legacy_habits(Some(&invalid_counter)).is_err());

        let invalid_date = json!({"hours": vec![0; 24], "days": ["2025-02-30"]});
        assert!(parse_legacy_habits(Some(&invalid_date)).is_err());

        let duplicate_days = json!({"hours": vec![0; 24], "days": ["2025-01-01", "2025-01-01"]});
        assert!(parse_legacy_habits(Some(&duplicate_days)).is_err());

        let year_zero = json!({"hours": vec![0; 24], "first_seen_date": "0000-01-01"});
        assert!(parse_legacy_habits(Some(&year_zero)).is_err());
    }

    #[test]
    fn absent_legacy_habits_remain_absent() {
        assert!(parse_legacy_habits(None).expect("missing habits are valid").is_none());
        assert!(parse_legacy_habits(Some(&Value::Null)).expect("null habits are valid").is_none());
    }

    #[test]
    fn migration_collection_limit_accepts_boundary() {
        assert!(validate_collection_limit(MAX_MIGRATION_ITEMS, MAX_MIGRATION_ITEMS, "too many").is_ok());
    }
    #[test]
    fn migration_collection_limit_rejects_truncation() {
        assert!(validate_collection_limit(MAX_MIGRATION_ITEMS + 1, MAX_MIGRATION_ITEMS, "too many").is_err());
    }
    #[test]
    fn evidence_limit_is_checked_before_import() {
        let facts = vec![json!({"legacy_id": "fact-1", "evidence": vec![Value::Null; MAX_EVIDENCE_PER_FACT + 1]})];
        assert!(validate_bundle_limits(&facts, &[], &[], &[]).is_err());
    }

    #[test]
    fn malformed_evidence_collection_is_rejected() {
        let facts = vec![json!({"legacy_id": "fact-1", "evidence": "not-an-array"})];
        assert!(validate_bundle_limits(&facts, &[], &[], &[]).is_err());
    }

    #[test]
    fn malformed_top_level_collection_is_rejected() {
        let object = json!({"facts": "not-an-array"});
        assert!(read_bundle_array(object.as_object().expect("test object"), "facts").is_err());
    }
}
