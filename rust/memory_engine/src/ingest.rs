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

fn collapse_spaces(value: &str) -> String {
    value.split_whitespace().collect::<Vec<_>>().join(" ")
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
    let quote = collapse_spaces(quote);
    if quote.is_empty() || speaker.trim().is_empty() {
        return Err(MemoryError::InvalidInput("evidence speaker and quote must be non-empty"));
    }
    let changed = transaction.execute(
        "INSERT OR IGNORE INTO evidence(character_id, fact_id, message_id, speaker, quote, created_at) VALUES(?1, ?2, ?3, ?4, ?5, ?6)",
        params![character_id.as_str(), fact_id.as_str(), message_id, speaker, quote, now],
    )?;
    if changed > 0 {
        crate::index::refresh_fact(transaction, character_id, fact_id.as_str())?;
    }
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
    allow_exact_short_source: bool,
    now: i64,
) -> Result<bool, MemoryError> {
    let quote_valid = text::quote_in(quote, source_text)
        || (allow_exact_short_source
            && !quote.trim().is_empty()
            && text::normalize(quote) == text::normalize(source_text));
    if !quote_valid {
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
            let promote = existing.status == "uncertain" && draft.status == "active";
            if promote {
                draft.supersedes = supersession_candidates(
                    transaction, character_id, &draft, Some(&existing.id),
                )?;
                validate_supersedes(transaction, character_id, &draft.supersedes, Some(&existing.id))?;
                for old_id in &draft.supersedes {
                    transaction.execute(
                        "UPDATE facts SET status='superseded', updated_at=?3 WHERE character_id=?1 AND id=?2",
                        params![character_id.as_str(), old_id.as_str(), now],
                    )?;
                    crate::index::refresh_fact(transaction, character_id, old_id.as_str())?;
                }
                transaction.execute(
                    "UPDATE facts SET status='active', supersedes=?3, updated_at=?4 WHERE character_id=?1 AND id=?2",
                    params![
                        character_id.as_str(), existing.id.as_str(),
                        serde_json::to_string(&draft.supersedes)?, now
                    ],
                )?;
            } else {
                transaction.execute(
                    "UPDATE facts SET updated_at=?3 WHERE character_id=?1 AND id=?2",
                    params![character_id.as_str(), existing.id.as_str(), now],
                )?;
            }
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
            crate::index::refresh_fact(transaction, character_id, old_id.as_str())?;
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
        crate::index::refresh_fact(transaction, character_id, existing.id.as_str())?;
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
        crate::index::refresh_fact(transaction, character_id, old_id.as_str())?;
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
        value: collapse_spaces(value),
        text: collapse_spaces(display_text),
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
        transaction, character_id, draft, Some(message_id), "user", &fact.quote, source_text, false, now,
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
    let ttl = extract::moment_ttl_seconds(&moment.kind)
        .ok_or(MemoryError::InvalidInput("unsupported moment kind"))?;
    let valid_to = now.checked_add(ttl)
        .ok_or(MemoryError::InvalidInput("moment expiration timestamp overflow"))?;
    let display = extract::label_moment(&moment.kind, &moment.sentence, local_date);
    let draft = fact_draft(
        "user", &moment.kind, &moment.sentence, &display,
        extract::moment_category(&moment.kind), "active", "user_moment",
        now, Some(valid_to), "moment",
    );
    ingest_fact_tx(
        transaction, character_id, draft, Some(message_id), "user", &moment.sentence, source_text, false, now,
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
        transaction, character_id, draft, Some(message_id), "user", &rule.quote, source_text, false, now,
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
        // A forget-all operation advances this watermark in the same writer
        // transaction that clears memory. Queued observations from before that
        // operation must not repopulate the store when their worker runs later.
        if let Ok(source_id) = message_id.parse::<i64>() {
            if source_id < 0 {
                return Err(MemoryError::InvalidInput("message ID must be non-negative"));
            }
            let watermark = read_meta_tx(transaction, "history_watermark")?
                .unwrap_or_else(|| "0".to_owned())
                .parse::<i64>()
                .map_err(|_| MemoryError::CorruptDatabase("history watermark is not numeric".to_owned()))?;
            if watermark < 0 {
                return Err(MemoryError::CorruptDatabase("history watermark is negative".to_owned()));
            }
            if source_id <= watermark {
                return Ok(ObservationReport::default());
            }
        }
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
                let ttl = extract::moment_ttl_seconds("joke")
                    .ok_or(MemoryError::InvalidInput("joke expiration policy is missing"))?;
                let valid_to = now.checked_add(ttl)
                    .ok_or(MemoryError::InvalidInput("joke expiration timestamp overflow"))?;
                let draft = fact_draft(
                    "user", "joke", &display, &display, "event", "active", "user_laughter",
                    now, Some(valid_to), "joke",
                );
                report.joke_added = ingest_fact_tx(
                    transaction, character_id, draft, Some(message_id), "user", content, content, true, now,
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


const MAX_MODEL_FACTS: usize = 12;

struct ValidatedQuote {
    source_id: i64,
    speaker: String,
    quote: String,
    source_text: String,
}

struct ValidatedModelFact {
    draft: FactDraft,
    quotes: Vec<ValidatedQuote>,
}

fn json_scalar_string(value: &Value) -> Option<String> {
    match value {
        Value::String(value) => Some(value.clone()),
        Value::Number(value) => Some(value.to_string()),
        Value::Bool(value) => Some(value.to_string()),
        _ => None,
    }
}

fn json_source_id(value: &Value) -> Option<i64> {
    value.as_i64().or_else(|| value.as_str().and_then(|value| value.parse::<i64>().ok()))
}

fn sanitize_predicate(value: &str) -> String {
    let mut output = String::new();
    let mut underscore = false;
    for character in value.to_lowercase().chars() {
        if character.is_ascii_lowercase() || character.is_ascii_digit() || character == '_' {
            output.push(character);
            underscore = character == '_';
        } else if !underscore {
            output.push('_');
            underscore = true;
        }
    }
    let trimmed = output.trim_matches('_');
    let value: String = trimmed.chars().take(40).collect();
    if value.is_empty() { "note".to_owned() } else { value }
}

fn strip_json_fence(raw: &str) -> &str {
    let mut value = raw.trim();
    if let Some(rest) = value.strip_prefix("\x60\x60\x60") {
        value = rest.trim_start();
        if value.get(..4).is_some_and(|prefix| prefix.eq_ignore_ascii_case("json")) {
            value = value[4..].trim_start();
        }
        if let Some(rest) = value.strip_suffix("\x60\x60\x60") {
            value = rest.trim_end();
        }
    }
    value
}

fn validate_model_fact(
    item: &Value,
    sources: &HashMap<i64, &ModelSource>,
    now: i64,
) -> Result<ValidatedModelFact, String> {
    let object = item.as_object().ok_or_else(|| "fact item is not an object".to_owned())?;
    let raw_quotes = object.get("quotes").and_then(Value::as_array)
        .ok_or_else(|| "fact has no quotes array".to_owned())?;
    if raw_quotes.is_empty() {
        return Err("fact has no quotes".to_owned());
    }
    let subject = object.get("subject").and_then(json_scalar_string)
        .filter(|value| !value.trim().is_empty()).unwrap_or_else(|| "user".to_owned())
        .to_lowercase();
    let subject: String = subject.chars().take(30).collect();
    let mut quotes = Vec::with_capacity(raw_quotes.len());
    for quote in raw_quotes {
        let quote_object = quote.as_object().ok_or_else(|| "quote item is not an object".to_owned())?;
        let source_id = quote_object.get("source_id").and_then(json_source_id)
            .ok_or_else(|| "quote source_id is invalid".to_owned())?;
        let speaker = quote_object.get("speaker").and_then(Value::as_str)
            .ok_or_else(|| "quote speaker is missing".to_owned())?;
        let quote_text = quote_object.get("quote").and_then(Value::as_str)
            .ok_or_else(|| "quote text is missing".to_owned())?;
        let source = sources.get(&source_id)
            .ok_or_else(|| "quote source message was not supplied".to_owned())?;
        if speaker != source.speaker {
            return Err("quote speaker does not match its cited message".to_owned());
        }
        if !text::quote_in(quote_text, &source.text) {
            return Err("quote is not a literal substring of its cited message".to_owned());
        }
        if subject == "user" && speaker == "assistant" {
            return Err("assistant-sourced claims about the user are not accepted".to_owned());
        }
        quotes.push(ValidatedQuote {
            source_id,
            speaker: speaker.to_owned(),
            quote: quote_text.to_owned(),
            source_text: source.text.clone(),
        });
    }

    let predicate = sanitize_predicate(
        object.get("predicate").and_then(json_scalar_string).as_deref().unwrap_or("note"),
    );
    let value = object.get("value").and_then(json_scalar_string)
        .map(|value| collapse_spaces(value.trim()))
        .filter(|value| !value.is_empty())
        .ok_or_else(|| "fact value is empty or missing".to_owned())?;
    let display = object.get("text").and_then(json_scalar_string)
        .map(|value| collapse_spaces(value.trim()))
        .filter(|value| !value.is_empty())
        .ok_or_else(|| "fact text is empty or missing".to_owned())?;
    let category = match object.get("category").and_then(Value::as_str) {
        Some("permanent") => "permanent",
        Some("temporary") => "temporary",
        Some("event") => "event",
        Some("unverified") => "unverified",
        _ => "unverified",
    };
    let status = match object.get("status").and_then(Value::as_str) {
        Some("active") => "active",
        Some("uncertain") => "uncertain",
        _ => "uncertain",
    };
    let valid_to = match object.get("valid_to") {
        None | Some(Value::Null) => None,
        Some(Value::String(value)) if value.trim().is_empty() => None,
        Some(Value::String(value)) => {
            let date = value.get(..10).ok_or_else(|| "valid_to must begin with YYYY-MM-DD".to_owned())?;
            Some(parse_date_epoch(date).map_err(|_| "valid_to is not a valid calendar date".to_owned())?)
        }
        _ => return Err("valid_to must be an ISO date string".to_owned()),
    };
    if valid_to.is_some_and(|value| value < 0) {
        return Err("valid_to is outside the supported timestamp range".to_owned());
    }
    let draft = FactDraft {
        subject: subject.clone(),
        predicate: predicate.clone(),
        value: value.clone(),
        text: display,
        category: category.to_owned(),
        status: status.to_owned(),
        tier: "active".to_owned(),
        source_kind: "model".to_owned(),
        valid_from: now,
        valid_to,
        supersedes: Vec::new(),
        legacy: false,
        origin_key: Some(origin_key("fact", &subject, &predicate, &value)),
    };
    Ok(ValidatedModelFact { draft, quotes })
}

/// Validate and atomically ingest a bounded JSON fact batch produced by the
/// Python-owned LLM writer. No assistant-authored quote can become a user fact.
pub fn ingest_model_facts(
    store: &MemoryStore,
    character_id: &CharacterId,
    batch_id: &str,
    raw_json: &str,
    sources: &[ModelSource],
    now: i64,
) -> Result<Option<ModelIngestReport>, MemoryError> {
    let source_map: HashMap<i64, &ModelSource> = sources.iter()
        .filter_map(|source| source.source_id.parse::<i64>().ok().map(|id| (id, source)))
        .collect();
    store.run_idempotent(character_id, batch_id, now, |transaction| {
        let mut report = ModelIngestReport::default();
        let data = match serde_json::from_str::<Value>(strip_json_fence(raw_json)) {
            Ok(data) => data,
            Err(error) => {
                let reason = format!("unreadable model fact JSON: {error}");
                quarantine_tx(transaction, character_id, &reason, raw_json, now)?;
                report.rejected.push(truncate_chars(&reason, 120));
                return Ok(report);
            }
        };
        let Some(items) = data.get("facts").and_then(Value::as_array) else {
            let reason = "model response has no facts list";
            quarantine_tx(transaction, character_id, reason, raw_json, now)?;
            report.rejected.push(reason.to_owned());
            return Ok(report);
        };
        for item in items.iter().take(MAX_MODEL_FACTS) {
            let validated = match validate_model_fact(item, &source_map, now) {
                Ok(validated) => validated,
                Err(reason) => {
                    let message = truncate_chars(&reason, 120);
                    quarantine_tx(
                        transaction,
                        character_id,
                        &format!("model fact rejected: {reason}"),
                        &item.to_string(),
                        now,
                    )?;
                    report.rejected.push(message);
                    continue;
                }
            };
            let ValidatedModelFact { draft, quotes } = validated;
            let origin = draft.origin_key.clone()
                .ok_or(MemoryError::InvalidInput("model fact origin key is missing"))?;
            let first = &quotes[0];
            let _inserted = ingest_fact_tx(
                transaction, character_id, draft, Some(&first.source_id.to_string()),
                &first.speaker, &first.quote, &first.source_text, false, now,
            )?;
            let fact_id = query_fact_by_origin(transaction, character_id, &origin)?
                .ok_or_else(|| MemoryError::CorruptDatabase("ingested model fact could not be read back".to_owned()))?
                .id;
            for quote in quotes.iter().skip(1) {
                add_evidence_tx(
                    transaction, character_id, &fact_id, Some(&quote.source_id.to_string()),
                    &quote.speaker, &quote.quote, now,
                )?;
            }
            report.accepted += 1;
        }
        Ok(report)
    })
}

/// Convert an ISO calendar date to UTC midnight. The Python implementation
/// used host-local mktime; UTC removes host/DST-dependent expiry differences.
fn parse_date_epoch(value: &str) -> Result<i64, MemoryError> {
    if value.len() != 10 {
        return Err(MemoryError::InvalidInput("date must use YYYY-MM-DD"));
    }
    let bytes = value.as_bytes();
    if bytes[4] != b'-' || bytes[7] != b'-'
        || bytes.iter().enumerate().any(|(index, byte)| {
            index != 4 && index != 7 && !byte.is_ascii_digit()
        })
    {
        return Err(MemoryError::InvalidInput("date must use YYYY-MM-DD"));
    }
    let year = value[0..4].parse::<i64>().map_err(|_| MemoryError::InvalidInput("invalid date year"))?;
    let month = value[5..7].parse::<i64>().map_err(|_| MemoryError::InvalidInput("invalid date month"))?;
    let day = value[8..10].parse::<i64>().map_err(|_| MemoryError::InvalidInput("invalid date day"))?;
    if year < 1 || !(1..=12).contains(&month) {
        return Err(MemoryError::InvalidInput("invalid calendar date"));
    }
    let leap = year % 4 == 0 && (year % 100 != 0 || year % 400 == 0);
    let month_days: [i64; 12] = [31, if leap { 29 } else { 28 }, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31];
    if day < 1 || day > month_days[(month - 1) as usize] {
        return Err(MemoryError::InvalidInput("invalid calendar day"));
    }
    let adjusted_year = year - if month <= 2 { 1 } else { 0 };
    let era = if adjusted_year >= 0 { adjusted_year } else { adjusted_year - 399 } / 400;
    let year_of_era = adjusted_year - era * 400;
    let adjusted_month = month + if month > 2 { -3 } else { 9 };
    let day_of_year = (153 * adjusted_month + 2) / 5 + day - 1;
    let day_of_era = year_of_era * 365 + year_of_era / 4 - year_of_era / 100 + day_of_year;
    let days_since_epoch = era * 146_097 + day_of_era - 719_468;
    days_since_epoch.checked_mul(86_400)
        .ok_or(MemoryError::InvalidInput("date timestamp overflow"))
}

fn valid_local_date(value: &str) -> bool {
    parse_date_epoch(value).is_ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{json, Value};
    use std::time::{SystemTime, UNIX_EPOCH};

    fn test_store(label: &str, character_name: &str) -> (std::path::PathBuf, CharacterId, MemoryStore) {
        let nonce = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
        let root = std::env::temp_dir().join(format!("kira-memory-{label}-{nonce}"));
        let character = CharacterId::new(character_name).unwrap();
        let store = MemoryStore::open(&root, &character).unwrap();
        (root, character, store)
    }

    #[test]
    fn frozen_python_habit_observation_fixture_matches_and_replay_is_idempotent() {
        let fixture: Value =
            serde_json::from_str(include_str!("../fixtures/memory_task2_parity.json")).unwrap();
        let habits_fixture = &fixture["habits"];
        let (root, character, store) = test_store("habit-fixture", "kira");

        let steps = habits_fixture["observation_steps"].as_array().unwrap();
        for (index, step) in steps.iter().enumerate() {
            let content = step["content"].as_str().unwrap();
            let timestamp = step["timestamp"].as_i64().unwrap();
            let flags = ObservationFlags {
                local_date: step["local_date"].as_str().unwrap().to_owned(),
                local_hour: step["local_hour"].as_u64().unwrap() as u8,
                assistant_style_ok: false,
            };
            let report = observe_message(
                &store, &character, &format!("habit-message-{index}"),
                "user", content, timestamp, &flags,
            ).unwrap().unwrap();
            assert!(report.habit_updated);

            let actual = store.get_habits(&character).unwrap().unwrap();
            let expected = &step["expected"];
            assert_eq!(actual.messages, expected["messages"].as_u64().unwrap());
            assert_eq!(actual.chars, expected["chars"].as_u64().unwrap());
            assert_eq!(actual.first_seen, expected["first_seen"].as_i64());
            assert_eq!(
                actual.days,
                serde_json::from_value::<Vec<String>>(expected["days"].clone()).unwrap()
            );
        }

        let final_habits = store.get_habits(&character).unwrap().unwrap();
        let expected_final = &habits_fixture["observation_final"];
        assert_eq!(
            final_habits.hour_counts,
            serde_json::from_value::<Vec<u64>>(expected_final["hours"].clone()).unwrap()
        );
        assert_eq!(final_habits.messages, expected_final["messages"].as_u64().unwrap());
        assert_eq!(final_habits.chars, expected_final["chars"].as_u64().unwrap());

        let last = steps.last().unwrap();
        let replay_flags = ObservationFlags {
            local_date: last["local_date"].as_str().unwrap().to_owned(),
            local_hour: last["local_hour"].as_u64().unwrap() as u8,
            assistant_style_ok: false,
        };
        assert!(observe_message(
            &store, &character, "habit-message-2", "user",
            last["content"].as_str().unwrap(),
            last["timestamp"].as_i64().unwrap(), &replay_flags,
        ).unwrap().is_none());
        assert_eq!(store.get_habits(&character).unwrap().unwrap(), final_habits);

        drop(store);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn assistant_messages_are_never_extracted_as_user_facts() {
        let (root, character, store) = test_store("assistant-source", "ren");
        let flags = ObservationFlags {
            local_date: "2024-01-01".to_owned(),
            local_hour: 12,
            assistant_style_ok: true,
        };
        observe_message(
            &store, &character, "assistant-1", "assistant",
            "My name is Alex. I work as a software engineer.",
            1_704_110_400, &flags,
        ).unwrap().unwrap();

        assert!(store.list_facts(&character, true, 100).unwrap().is_empty());
        assert_eq!(store.list_voice_samples(&character, 30).unwrap().len(), 1);

        drop(store);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn corrupt_history_watermark_rejects_observation_instead_of_repopulating_memory() {
        let (root, character, store) = test_store("corrupt-history-watermark", "mika");
        store.set_meta(&character, "history_watermark", "not-a-number").unwrap();
        let flags = ObservationFlags {
            local_date: "2024-01-01".to_owned(),
            local_hour: 12,
            assistant_style_ok: false,
        };

        let result = observe_message(
            &store, &character, "123", "user", "My name is Alex.", 10, &flags,
        );
        assert!(matches!(result, Err(MemoryError::CorruptDatabase(_))));
        assert!(store.list_facts(&character, true, 100).unwrap().is_empty());

        drop(store);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn model_fact_fixture_policy_requires_user_quotes_and_quarantines_invalid_claims() {
        let fixture: Value =
            serde_json::from_str(include_str!("../fixtures/memory_task2_parity.json")).unwrap();
        let expected = &fixture["ingestion"]["model_validation"];
        let (root, character, store) = test_store("model-validation", "mika");
        let sources = vec![
            ModelSource {
                source_id: "1".to_owned(),
                speaker: "user".to_owned(),
                text: "My name is Alex".to_owned(),
            },
            ModelSource {
                source_id: "2".to_owned(),
                speaker: "user".to_owned(),
                text: "I live in Amsterdam".to_owned(),
            },
            ModelSource {
                source_id: "3".to_owned(),
                speaker: "assistant".to_owned(),
                text: "I am telling you that your name is Sam".to_owned(),
            },
            ModelSource {
                source_id: "4".to_owned(),
                speaker: "user".to_owned(),
                text: "I live in Brussels".to_owned(),
            },
        ];
        let raw = json!({
            "facts": [
                {
                    "subject": "user", "predicate": "name", "value": "Alex",
                    "text": "His name is Alex", "category": "permanent", "status": "active",
                    "quotes": [{"source_id": "1", "speaker": "user", "quote": "My name is Alex"}]
                },
                {
                    "subject": "user", "predicate": "place", "value": "Amsterdam",
                    "text": "He lives in Amsterdam", "category": "unverified", "status": "active",
                    "quotes": [{"source_id": "2", "speaker": "user", "quote": "I live in Amsterdam"}]
                },
                {
                    "subject": "user", "predicate": "name", "value": "Sam",
                    "text": "His name is Sam", "category": "permanent", "status": "active",
                    "quotes": [{"source_id": "3", "speaker": "assistant", "quote": "your name is Sam"}]
                },
                {
                    "subject": "user", "predicate": "place", "value": "Antwerp",
                    "text": "He lives in Antwerp", "category": "permanent", "status": "active",
                    "quotes": [{"source_id": "4", "speaker": "user", "quote": "I live in Antwerp"}]
                }
            ]
        }).to_string();

        let report = ingest_model_facts(&store, &character, "model-batch-1", &raw, &sources, 100).unwrap().unwrap();
        assert_eq!(report.accepted, expected["accepted"].as_u64().unwrap() as usize);
        assert_eq!(
            report.rejected.len(),
            expected["rejected"].as_array().unwrap().len() + 1,
            "Rust additionally rejects assistant-origin claims per the documented safety deviation"
        );
        assert!(report.rejected.iter().any(|reason| reason.contains("assistant-sourced")));
        assert_eq!(store.list_facts(&character, true, 100).unwrap().len(), 2);

        assert!(ingest_model_facts(
            &store, &character, "model-batch-1", &raw, &sources, 101
        ).unwrap().is_none());
        assert_eq!(store.list_facts(&character, true, 100).unwrap().len(), 2);

        drop(store);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn uncertainty_correction_and_like_dislike_supersession_match_policy() {
        let (root, character, store) = test_store("supersession-policy", "kira");
        let flags = ObservationFlags {
            local_date: "2024-01-01".to_owned(),
            local_hour: 12,
            assistant_style_ok: false,
        };

        observe_message(&store, &character, "name-1", "user", "My name is Alex.", 10, &flags)
            .unwrap().unwrap();
        let alex = store.list_facts(&character, true, 100).unwrap()
            .into_iter().find(|fact| fact.predicate == "name" && fact.value == "Alex").unwrap();
        assert_eq!(alex.status, "active");

        observe_message(&store, &character, "name-2", "user", "Maybe my name is Bob.", 11, &flags)
            .unwrap().unwrap();
        let after_uncertain = store.list_facts(&character, true, 100).unwrap();
        let bob = after_uncertain.iter()
            .find(|fact| fact.predicate == "name" && fact.value == "Bob").unwrap();
        assert_eq!(bob.status, "uncertain");
        assert_eq!(
            after_uncertain.iter().find(|fact| fact.id == alex.id).unwrap().status,
            "active",
            "an uncertain replacement must not supersede an established value"
        );

        observe_message(&store, &character, "name-3", "user", "Actually, my name is Alice.", 12, &flags)
            .unwrap().unwrap();
        let after_correction = store.list_facts(&character, true, 100).unwrap();
        let alice = after_correction.iter()
            .find(|fact| fact.predicate == "name" && fact.value == "Alice").unwrap();
        assert_eq!(alice.status, "active");
        assert_eq!(alice.supersedes.len(), 2);
        for old in [&alex, bob] {
            assert_eq!(
                after_correction.iter().find(|fact| fact.id == old.id).unwrap().status,
                "superseded"
            );
        }

        observe_message(&store, &character, "like-1", "user", "I really like green tea.", 13, &flags)
            .unwrap().unwrap();
        observe_message(&store, &character, "like-2", "user", "I really hate tea.", 14, &flags)
            .unwrap().unwrap();
        let final_facts = store.list_facts(&character, true, 100).unwrap();
        assert_eq!(
            final_facts.iter().find(|fact| fact.predicate == "like" && fact.value == "green tea").unwrap().status,
            "superseded"
        );
        assert_eq!(
            final_facts.iter().find(|fact| fact.predicate == "dislike" && fact.value == "tea").unwrap().status,
            "active"
        );

        drop(store);
        std::fs::remove_dir_all(root).unwrap();
    }


    #[test]
    fn habit_lines_match_frozen_python_cases_and_preserve_tie_order() {
        let fixture: Value =
            serde_json::from_str(include_str!("../fixtures/memory_task2_parity.json")).unwrap();
        let cases = &fixture["habits"]["lines"];

        let make_record = |messages: u64, chars: u64, hours: Vec<u64>| HabitRecord {
            hour_counts: hours,
            messages,
            chars,
            first_seen: Some(1_704_110_400),
            first_seen_date: Some("2024-01-01".to_owned()),
            days: vec!["2024-01-01".to_owned(), "2024-01-02".to_owned()],
        };

        let mut night = vec![0; 24];
        night[0] = 20;
        let mut evening = vec![0; 24];
        evening[18] = 20;
        let mut tied = vec![0; 24];
        tied[0] = 10;
        tied[6] = 10;

        let fixtures = [
            ("insufficient_messages", make_record(3, 52, vec![0; 24])),
            ("night_short", make_record(20, 200, night)),
            ("evening_long", make_record(20, 4_000, evening)),
            ("tied_bands", make_record(20, 2_000, tied)),
        ];

        for (name, record) in fixtures {
            let actual = habit_lines_from_record(&record);
            let expected: Vec<String> =
                serde_json::from_value(cases[name].clone()).unwrap();
            assert_eq!(actual, expected, "habit-line fixture: {name}");
        }
    }

}
