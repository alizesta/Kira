//! Atomic message observation and deterministic fact ingestion.
use crate::{
    extract::{
        self, ExtractedFact, ExtractedMoment, LanguageRule, MAX_HABIT_DAYS, MAX_VOICE_SAMPLES,
    },
    store::{insert_fact, query_fact_by_origin, validate_supersedes},
    text, CharacterId, FactDraft, FactId, HabitRecord, MemoryError, MemoryStore,
};
use rusqlite::{params, OptionalExtension, Transaction};
use serde_json::{json, Value};
use std::collections::HashMap;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ObservationFlags {
    /// Local calendar date and hour are supplied by Python to preserve host timezone/DST.
    pub local_date: String,
    pub local_hour: u8,
    /// Result of style_probe.classify for the assistant reply; Rust does not classify style.
    pub assistant_style_ok: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ObservationReport {
    pub facts_added: usize,
    pub moments_added: usize,
    pub language_rules_added: usize,
    pub voice_sample_added: bool,
    pub joke_added: bool,
    pub habit_updated: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ModelSource {
    pub source_id: String,
    pub speaker: String,
    pub text: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ModelIngestReport {
    pub accepted: usize,
    pub rejected: Vec<String>,
}

fn stable_hash(value: &str) -> String {
    let mut first = 0xcbf29ce484222325_u64;
    let mut second = 0x84222325cbf29ce4_u64;
    for byte in value.as_bytes() {
        first ^= u64::from(*byte);
        first = first.wrapping_mul(0x100000001b3);
        second ^= u64::from(*byte).wrapping_add(0x9d);
        second = second.wrapping_mul(0x100000001b3);
    }
    format!("{first:016x}{second:016x}")
}

fn origin_key(namespace: &str, subject: &str, predicate: &str, value: &str) -> String {
    format!(
        "{namespace}:{}",
        stable_hash(&format!("{subject}\u{1f}{predicate}\u{1f}{}", text::normalize(value)))
    )
}

fn truncate_chars(value: &str, limit: usize) -> String {
    value.chars().take(limit).collect()
}

fn quarantine_tx(
    transaction: &Transaction<'_>,
    character_id: &CharacterId,
    reason: &str,
    payload: &str,
    now: i64,
) -> Result<(), MemoryError> {
    transaction.execute(
        "INSERT INTO quarantine(character_id, reason, payload, created_at) VALUES(?1, ?2, ?3, ?4)",
        params![
            character_id.as_str(),
            truncate_chars(reason, 300),
            truncate_chars(payload, 800),
            now
        ],
    )?;
    Ok(())
}

fn add_evidence_tx(
    transaction: &Transaction<'_>,
    character_id: &CharacterId,
    fact_id: &FactId,
    message_id: Option<&str>,
    speaker: &str,
    quote: &str,
    now: i64,
) -> Result<(), MemoryError> {
    transaction.execute(
        "INSERT OR IGNORE INTO evidence(character_id, fact_id, message_id, speaker, quote, created_at) VALUES(?1, ?2, ?3, ?4, ?5, ?6)",
        params![character_id.as_str(), fact_id.as_str(), message_id, speaker, quote, now],
    )?;
    Ok(())
}

fn supersession_candidates(
    transaction: &Transaction<'_>,
    character_id: &CharacterId,
    draft: &FactDraft,
    exclude: Option<&FactId>,
) -> Result<Vec<FactId>, MemoryError> {
    if draft.status != "active" {
        return Ok(Vec::new());
    }
    let predicate = match draft.predicate.as_str() {
        "name" | "age" | "job" | "place" | "nick" | "pref_len" => Some(draft.predicate.as_str()),
        "like" => Some("dislike"),
        "dislike" => Some("like"),
        _ => None,
    };
    let Some(predicate) = predicate else {
        return Ok(Vec::new());
    };
    let mut statement = transaction.prepare(
        "SELECT id, value FROM facts WHERE character_id=?1 AND subject=?2 AND predicate=?3 AND status IN ('active','uncertain')",
    )?;
    let rows = statement.query_map(
        params![character_id.as_str(), draft.subject, predicate],
        |row| Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?)),
    )?;
    let mut candidates = Vec::new();
    for row in rows {
        let (raw_id, value) = row?;
        if exclude.is_some_and(|fact_id| fact_id.as_str() == raw_id) {
            continue;
        }
        if matches!(draft.predicate.as_str(), "like" | "dislike")
            && !text::same_thing(&value, &draft.value)
        {
            continue;
        }
        candidates.push(FactId::parse(character_id, raw_id)?);
    }
    Ok(candidates)
}

fn ingest_fact_tx(
    transaction: &Transaction<'_>,
    character_id: &CharacterId,
    mut draft: FactDraft,
    message_id: Option<&str>,
    speaker: &str,
    quote: &str,
    source_text: &str,
    now: i64,
) -> Result<bool, MemoryError> {
    if !text::quote_in(quote, source_text) {
        quarantine_tx(
            transaction,
            character_id,
            "quote is not a literal substring of its source message",
            &json!({"predicate":draft.predicate,"quote":quote}).to_string(),
            now,
        )?;
        return Ok(false);
    }
    let key = draft.origin_key.as_deref()
        .ok_or(MemoryError::InvalidInput("ingested facts require a stable origin key"))?;
    if let Some(existing) = query_fact_by_origin(transaction, character_id, key)? {
        if matches!(existing.status.as_str(), "active" | "uncertain") {
            let status = if existing.status == "uncertain" && draft.status == "active" {
                "active"
            } else {
                existing.status.as_str()
            };
            transaction.execute(
                "UPDATE facts SET status=?3, updated_at=?4 WHERE character_id=?1 AND id=?2",
                params![character_id.as_str(), existing.id.as_str(), status, now],
            )?;
            add_evidence_tx(transaction, character_id, &existing.id, message_id, speaker, quote, now)?;
            return Ok(false);
        }

        draft.supersedes = supersession_candidates(
            transaction, character_id, &draft, Some(&existing.id),
        )?;
        validate_supersedes(transaction, character_id, &draft.supersedes, Some(&existing.id))?;
        for old_id in &draft.supersedes {
            transaction.execute(
                "UPDATE facts SET status='superseded', updated_at=?3 WHERE character_id=?1 AND id=?2",
                params![character_id.as_str(), old_id.as_str(), now],
            )?;
        }
        let supersedes = serde_json::to_string(&draft.supersedes)?;
        transaction.execute(
            "UPDATE facts SET subject=?3, predicate=?4, value=?5, text=?6, category=?7, status=?8, tier=?9, source_kind=?10, valid_from=?11, valid_to=?12, supersedes=?13, legacy=0, origin_key=?14, created_at=?15, updated_at=?15 WHERE character_id=?1 AND id=?2",
            params![
                character_id.as_str(), existing.id.as_str(), draft.subject, draft.predicate,
                draft.value, draft.text, draft.category, draft.status, draft.tier,
                draft.source_kind, draft.valid_from, draft.valid_to, supersedes, draft.origin_key, now
            ],
        )?;
        add_evidence_tx(transaction, character_id, &existing.id, message_id, speaker, quote, now)?;
        return Ok(true);
    }

    draft.supersedes = supersession_candidates(transaction, character_id, &draft, None)?;
    validate_supersedes(transaction, character_id, &draft.supersedes, None)?;
    for old_id in &draft.supersedes {
        transaction.execute(
            "UPDATE facts SET status='superseded', updated_at=?3 WHERE character_id=?1 AND id=?2",
            params![character_id.as_str(), old_id.as_str(), now],
        )?;
    }
    let fact_id = FactId::generate(character_id);
    insert_fact(transaction, character_id, &fact_id, &draft, now)?;
    add_evidence_tx(transaction, character_id, &fact_id, message_id, speaker, quote, now)?;
    Ok(true)
}

fn fact_draft(
    subject: &str,
    predicate: &str,
    value: &str,
    display_text: &str,
    category: &str,
    status: &str,
    source_kind: &str,
    now: i64,
    valid_to: Option<i64>,
    namespace: &str,
) -> FactDraft {
    FactDraft {
        subject: subject.to_owned(),
        predicate: predicate.to_owned(),
        value: value.to_owned(),
        text: display_text.to_owned(),
        category: category.to_owned(),
        status: status.to_owned(),
        tier: "active".to_owned(),
        source_kind: source_kind.to_owned(),
        valid_from: now,
        valid_to,
        supersedes: Vec::new(),
        legacy: false,
        origin_key: Some(origin_key(namespace, subject, predicate, value)),
    }
}

fn record_extracted_fact(
    transaction: &Transaction<'_>,
    character_id: &CharacterId,
    fact: &ExtractedFact,
    message_id: &str,
    source_text: &str,
    now: i64,
) -> Result<bool, MemoryError> {
    let status = if fact.uncertain && !fact.correction { "uncertain" } else { "active" };
    let draft = fact_draft(
        "user", &fact.kind, &fact.value, &fact.label, "permanent", status,
        "user_message", now, None, "fact",
    );
    ingest_fact_tx(
        transaction, character_id, draft, Some(message_id), "user", &fact.quote, source_text, now,
    )
}

fn record_moment(
    transaction: &Transaction<'_>,
    character_id: &CharacterId,
    moment: &ExtractedMoment,
    message_id: &str,
    source_text: &str,
    local_date: &str,
    now: i64,
) -> Result<bool, MemoryError> {
    let valid_to = now.checked_add(extract::moment_ttl_seconds(&moment.kind).unwrap_or(0))
        .ok_or(MemoryError::InvalidInput("moment expiration timestamp overflow"))?;
    let display = extract::label_moment(&moment.kind, &moment.sentence, local_date);
    let draft = fact_draft(
        "user", &moment.kind, &moment.sentence, &display,
        extract::moment_category(&moment.kind), "active", "user_moment",
        now, Some(valid_to), "moment",
    );
    ingest_fact_tx(
        transaction, character_id, draft, Some(message_id), "user", &moment.sentence, source_text, now,
    )
}

fn record_language_rule(
    transaction: &Transaction<'_>,
    character_id: &CharacterId,
    rule: &LanguageRule,
    message_id: &str,
    source_text: &str,
    now: i64,
) -> Result<bool, MemoryError> {
    let value = format!("{} = {}", rule.term, rule.meaning);
    let display = extract::language_rule_text(rule);
    let draft = fact_draft(
        "user", "language_rule", &value, &display, "permanent", "active",
        "explicit_language_correction", now, None, "language",
    );
    ingest_fact_tx(
        transaction, character_id, draft, Some(message_id), "user", &rule.quote, source_text, now,
    )
}

fn update_habits_tx(
    transaction: &Transaction<'_>,
    character_id: &CharacterId,
    content: &str,
    now: i64,
    flags: &ObservationFlags,
) -> Result<(), MemoryError> {
    let row: Option<(String, i64, i64, Option<i64>, Option<String>, String)> = transaction.query_row(
        "SELECT hour_counts, messages, chars, first_seen, first_seen_date, days FROM habits WHERE character_id=?1",
        params![character_id.as_str()],
        |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?, row.get(4)?, row.get(5)?)),
    ).optional()?;
    let (mut hours, messages, chars, first_seen, first_seen_date, mut days) = match row {
        Some((hours, messages, chars, first_seen, first_seen_date, days)) => (
            serde_json::from_str::<Vec<u64>>(&hours)?, messages, chars, first_seen, first_seen_date,
            serde_json::from_str::<Vec<String>>(&days)?,
        ),
        None => (vec![0; 24], 0, 0, None, None, Vec::new()),
    };
    if hours.len() != 24 || messages < 0 || chars < 0 || days.len() > MAX_HABIT_DAYS {
        return Err(MemoryError::CorruptDatabase("stored habit counters are invalid".to_owned()));
    }
    hours[usize::from(flags.local_hour)] = hours[usize::from(flags.local_hour)]
        .checked_add(1).ok_or(MemoryError::InvalidInput("habit hour counter overflow"))?;
    let next_messages = messages.checked_add(1)
        .ok_or(MemoryError::InvalidInput("habit message counter overflow"))?;
    let next_chars = chars.checked_add(content.chars().count().min(400) as i64)
        .ok_or(MemoryError::InvalidInput("habit character counter overflow"))?;
    if !days.iter().any(|day| day == &flags.local_date) {
        days.push(flags.local_date.clone());
        if days.len() > MAX_HABIT_DAYS {
            days.remove(0);
        }
    }
    let first_seen = first_seen.or(Some(now));
    let first_seen_date = first_seen_date.or_else(|| Some(flags.local_date.clone()));
    transaction.execute(
        "INSERT INTO habits(character_id, hour_counts, messages, chars, first_seen, first_seen_date, days) VALUES(?1, ?2, ?3, ?4, ?5, ?6, ?7) ON CONFLICT(character_id) DO UPDATE SET hour_counts=excluded.hour_counts, messages=excluded.messages, chars=excluded.chars, first_seen=excluded.first_seen, first_seen_date=excluded.first_seen_date, days=excluded.days",
        params![
            character_id.as_str(), serde_json::to_string(&hours)?, next_messages,
            next_chars, first_seen, first_seen_date, serde_json::to_string(&days)?
        ],
    )?;
    Ok(())
}

fn insert_voice_sample_tx(
    transaction: &Transaction<'_>,
    character_id: &CharacterId,
    reply: &str,
    now: i64,
) -> Result<bool, MemoryError> {
    let exists: bool = transaction.query_row(
        "SELECT EXISTS(SELECT 1 FROM voice_samples WHERE character_id=?1 AND text=?2)",
        params![character_id.as_str(), reply],
        |row| row.get(0),
    )?;
    if exists {
        return Ok(false);
    }
    let id = format!("voice_{}", stable_hash(&format!("{}|{}", character_id.as_str(), reply)));
    transaction.execute(
        "INSERT INTO voice_samples(id, character_id, text, ts) VALUES(?1, ?2, ?3, ?4)",
        params![id, character_id.as_str(), reply, now],
    )?;
    transaction.execute(
        "DELETE FROM voice_samples WHERE character_id=?1 AND id NOT IN (SELECT id FROM voice_samples WHERE character_id=?1 ORDER BY ts DESC, id LIMIT ?2)",
        params![character_id.as_str(), MAX_VOICE_SAMPLES as i64],
    )?;
    Ok(true)
}

fn read_meta_tx(transaction: &Transaction<'_>, key: &str) -> Result<Option<String>, MemoryError> {
    Ok(transaction.query_row(
        "SELECT value FROM meta WHERE key=?1",
        params![key],
        |row| row.get(0),
    ).optional()?)
}

fn write_meta_tx(transaction: &Transaction<'_>, key: &str, value: &str) -> Result<(), MemoryError> {
    transaction.execute(
        "INSERT INTO meta(key, value) VALUES(?1, ?2) ON CONFLICT(key) DO UPDATE SET value=excluded.value",
        params![key, value],
    )?;
    Ok(())
}

/// Observe one saved chat message. Message effects and the idempotency marker
/// commit together; a replay returns None without incrementing habits or facts.
pub fn observe_message(
    store: &MemoryStore,
    character_id: &CharacterId,
    message_id: &str,
    role: &str,
    content: &str,
    now: i64,
    flags: &ObservationFlags,
) -> Result<Option<ObservationReport>, MemoryError> {
    if !matches!(role, "user" | "assistant" | "system" | "tool") {
        return Err(MemoryError::InvalidInput("unsupported message role"));
    }
    if flags.local_hour > 23 || !valid_local_date(&flags.local_date) || now < 0 {
        return Err(MemoryError::InvalidInput("invalid local date, hour, or message timestamp"));
    }
    store.run_idempotent(character_id, message_id, now, |transaction| {
        let mut report = ObservationReport::default();
        if role == "assistant" {
            let reply = extract::clean_reply(content)?;
            let style_ok = flags.assistant_style_ok;
            if extract::voice_sample_allowed(&reply, style_ok)? {
                report.voice_sample_added = insert_voice_sample_tx(transaction, character_id, &reply, now)?;
            }
            write_meta_tx(transaction, "last_reply", &reply)?;
            write_meta_tx(transaction, "last_reply_style_ok", if style_ok { "1" } else { "0" })?;
        } else if role == "user" {
            let facts = extract::extract_facts_detailed(content)?;
            for fact in &facts {
                if record_extracted_fact(transaction, character_id, fact, message_id, content, now)? {
                    report.facts_added += 1;
                }
            }
            let moments = extract::extract_moments(content)?;
            for moment in &moments {
                if record_moment(transaction, character_id, moment, message_id, content, &flags.local_date, now)? {
                    report.moments_added += 1;
                }
            }
            let rules = extract::extract_language_rules(content)?;
            for rule in &rules {
                if record_language_rule(transaction, character_id, rule, message_id, content, now)? {
                    report.language_rules_added += 1;
                }
            }

            let last_reply = read_meta_tx(transaction, "last_reply")?.unwrap_or_default();
            let style_ok = read_meta_tx(transaction, "last_reply_style_ok")?.as_deref() == Some("1");
            if style_ok
                && extract::contains_laughter(content)?
                && extract::voice_sample_allowed(&last_reply, true)?
            {
                let display = format!(
                    "A line of {} that made the user laugh: \"{}\"",
                    title_character(character_id),
                    truncate_chars(&last_reply, 140)
                );
                let valid_to = now.checked_add(extract::moment_ttl_seconds("joke").unwrap_or(0))
                    .ok_or(MemoryError::InvalidInput("joke expiration timestamp overflow"))?;
                let draft = fact_draft(
                    "user", "joke", &display, &display, "event", "active", "user_laughter",
                    now, Some(valid_to), "joke",
                );
                report.joke_added = ingest_fact_tx(
                    transaction, character_id, draft, Some(message_id), "user", content, content, now,
                )?;
            }
            update_habits_tx(transaction, character_id, content, now, flags)?;
            report.habit_updated = true;
        }
        Ok(report)
    })
}

/// Clear the previous assistant line when the active character changes.
pub fn reset_last_reply(store: &MemoryStore, character_id: &CharacterId) -> Result<(), MemoryError> {
    store.set_meta(character_id, "last_reply", "")?;
    store.set_meta(character_id, "last_reply_style_ok", "0")?;
    Ok(())
}

fn title_character(character_id: &CharacterId) -> String {
    let mut value = character_id.as_str().to_owned();
    if let Some(first) = value.get_mut(0..1) {
        first.make_ascii_uppercase();
    }
    value
}

/// Render the legacy habit observations; local dates were captured at ingestion.
pub fn habit_lines(store: &MemoryStore, character_id: &CharacterId) -> Result<Vec<String>, MemoryError> {
    let Some(habits) = store.get_habits(character_id)? else {
        return Ok(Vec::new());
    };
    Ok(habit_lines_from_record(&habits))
}

pub fn habit_lines_from_record(habits: &HabitRecord) -> Vec<String> {
    let mut lines = Vec::new();
    if habits.first_seen.is_some() && habits.days.len() >= 2 {
        if let Some(date) = habits.first_seen_date.as_deref() {
            lines.push(format!(
                "They have been talking since {date}; he has chatted on {} different days.",
                habits.days.len()
            ));
        }
    }
    if habits.messages >= extract::HABIT_MIN_MESSAGES && habits.hour_counts.len() == 24 {
        let bands = [
            ("at night (00-06)", habits.hour_counts[0..6].iter().sum::<u64>()),
            ("in the morning (06-12)", habits.hour_counts[6..12].iter().sum::<u64>()),
            ("in the afternoon (12-18)", habits.hour_counts[12..18].iter().sum::<u64>()),
            ("in the evening (18-24)", habits.hour_counts[18..24].iter().sum::<u64>()),
        ];
        let mut best = bands[0];
        for band in bands.iter().skip(1) {
            if band.1 > best.1 {
                best = *band;
            }
        }
        if best.1 as f64 / habits.messages as f64 >= 0.45 {
            lines.push(format!("Observed (he never said it): he mostly talks to her {}.", best.0));
        }
        let average = habits.chars as f64 / habits.messages as f64;
        if average < 35.0 {
            lines.push("Observed: he usually writes short messages.".to_owned());
        } else if average > 180.0 {
            lines.push("Observed: he usually writes long, detailed messages.".to_owned());
        }
    }
    lines
}

fn valid_local_date(value: &str) -> bool {
    if value.len() != 10 {
        return false;
    }
    let bytes = value.as_bytes();
    bytes[4] == b'-' && bytes[7] == b'-'
        && bytes.iter().enumerate().all(|(index, byte)| {
            index == 4 || index == 7 || byte.is_ascii_digit()
        })
}
