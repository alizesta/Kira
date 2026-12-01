use super::*;

pub(super) const MAX_QUARANTINE_ITEMS_PER_CHARACTER: i64 = 500;

pub(super) fn stable_hash(value: &str) -> String {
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

pub(super) fn origin_key(namespace: &str, subject: &str, predicate: &str, value: &str) -> String {
    format!(
        "{namespace}:{}",
        stable_hash(&format!(
            "{subject}\u{1f}{predicate}\u{1f}{}",
            text::normalize(value)
        ))
    )
}

pub(super) fn truncate_chars(value: &str, limit: usize) -> String {
    value.chars().take(limit).collect()
}

pub(super) fn collapse_spaces(value: &str) -> String {
    value.split_whitespace().collect::<Vec<_>>().join(" ")
}

pub(super) fn quarantine_tx(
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
    transaction.execute(
        "DELETE FROM quarantine WHERE character_id=?1 AND id NOT IN (
            SELECT id FROM quarantine
            WHERE character_id=?1
            ORDER BY created_at DESC, id DESC
            LIMIT ?2
        )",
        params![character_id.as_str(), MAX_QUARANTINE_ITEMS_PER_CHARACTER],
    )?;
    Ok(())
}

pub(super) fn add_evidence_tx(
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
        return Err(MemoryError::InvalidInput(
            "evidence speaker and quote must be non-empty",
        ));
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

pub(super) fn supersession_candidates(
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

#[allow(clippy::too_many_arguments)]
pub(super) fn ingest_fact_tx(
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
    let key = draft
        .origin_key
        .as_deref()
        .ok_or(MemoryError::InvalidInput(
            "ingested facts require a stable origin key",
        ))?;
    if let Some(existing) = query_fact_by_origin(transaction, character_id, key)? {
        if matches!(existing.status.as_str(), "active" | "uncertain") {
            let promote = existing.status == "uncertain" && draft.status == "active";
            if promote {
                draft.supersedes =
                    supersession_candidates(transaction, character_id, &draft, Some(&existing.id))?;
                validate_supersedes(
                    transaction,
                    character_id,
                    &draft.supersedes,
                    Some(&existing.id),
                )?;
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
            add_evidence_tx(
                transaction,
                character_id,
                &existing.id,
                message_id,
                speaker,
                quote,
                now,
            )?;
            return Ok(false);
        }

        draft.supersedes =
            supersession_candidates(transaction, character_id, &draft, Some(&existing.id))?;
        validate_supersedes(
            transaction,
            character_id,
            &draft.supersedes,
            Some(&existing.id),
        )?;
        for old_id in &draft.supersedes {
            transaction.execute(
                "UPDATE facts SET status='superseded', updated_at=?3 WHERE character_id=?1 AND id=?2",
                params![character_id.as_str(), old_id.as_str(), now],
            )?;
            crate::index::refresh_fact(transaction, character_id, old_id.as_str())?;
        }
        let supersedes = serde_json::to_string(&draft.supersedes)?;
        transaction.execute(
            "UPDATE facts SET subject=?3, predicate=?4, value=?5, text=?6, category=?7, status=?8, tier=?9, source_kind=?10, valid_from=?11, valid_to=?12, supersedes=?13, origin_key=?14, created_at=?15, updated_at=?15 WHERE character_id=?1 AND id=?2",
            params![
                character_id.as_str(), existing.id.as_str(), draft.subject, draft.predicate,
                draft.value, draft.text, draft.category, draft.status, draft.tier,
                draft.source_kind, draft.valid_from, draft.valid_to, supersedes, draft.origin_key, now
            ],
        )?;
        crate::index::refresh_fact(transaction, character_id, existing.id.as_str())?;
        add_evidence_tx(
            transaction,
            character_id,
            &existing.id,
            message_id,
            speaker,
            quote,
            now,
        )?;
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
    add_evidence_tx(
        transaction,
        character_id,
        &fact_id,
        message_id,
        speaker,
        quote,
        now,
    )?;
    Ok(true)
}

#[allow(clippy::too_many_arguments)]
pub(super) fn fact_draft(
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
        origin_key: Some(origin_key(namespace, subject, predicate, value)),
    }
}

pub(super) fn record_extracted_fact(
    transaction: &Transaction<'_>,
    character_id: &CharacterId,
    fact: &ExtractedFact,
    message_id: &str,
    source_text: &str,
    now: i64,
) -> Result<bool, MemoryError> {
    let status = if fact.uncertain && !fact.correction {
        "uncertain"
    } else {
        "active"
    };
    let draft = fact_draft(
        "user",
        &fact.kind,
        &fact.value,
        &fact.label,
        "permanent",
        status,
        "user_message",
        now,
        None,
        "fact",
    );
    ingest_fact_tx(
        transaction,
        character_id,
        draft,
        Some(message_id),
        "user",
        &fact.quote,
        source_text,
        false,
        now,
    )
}

pub(super) fn record_moment(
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
    let valid_to = now.checked_add(ttl).ok_or(MemoryError::InvalidInput(
        "moment expiration timestamp overflow",
    ))?;
    let display = extract::label_moment(&moment.kind, &moment.sentence, local_date);
    let draft = fact_draft(
        "user",
        &moment.kind,
        &moment.sentence,
        &display,
        extract::moment_category(&moment.kind),
        "active",
        "user_moment",
        now,
        Some(valid_to),
        "moment",
    );
    ingest_fact_tx(
        transaction,
        character_id,
        draft,
        Some(message_id),
        "user",
        &moment.sentence,
        source_text,
        false,
        now,
    )
}

pub(super) fn record_language_rule(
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
        "user",
        "language_rule",
        &value,
        &display,
        "permanent",
        "active",
        "explicit_language_correction",
        now,
        None,
        "language",
    );
    ingest_fact_tx(
        transaction,
        character_id,
        draft,
        Some(message_id),
        "user",
        &rule.quote,
        source_text,
        false,
        now,
    )
}

pub(super) fn update_habits_tx(
    transaction: &Transaction<'_>,
    character_id: &CharacterId,
    content: &str,
    now: i64,
    flags: &ObservationFlags,
) -> Result<(), MemoryError> {
    #[allow(clippy::type_complexity)]
    let row: Option<(String, i64, i64, Option<i64>, Option<String>, String)> = transaction.query_row(
        "SELECT hour_counts, messages, chars, first_seen, first_seen_date, days FROM habits WHERE character_id=?1",
        params![character_id.as_str()],
        |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?, row.get(4)?, row.get(5)?)),
    ).optional()?;
    let (mut hours, messages, chars, first_seen, first_seen_date, mut days) = match row {
        Some((hours, messages, chars, first_seen, first_seen_date, days)) => (
            serde_json::from_str::<Vec<u64>>(&hours)?,
            messages,
            chars,
            first_seen,
            first_seen_date,
            serde_json::from_str::<Vec<String>>(&days)?,
        ),
        None => (vec![0; 24], 0, 0, None, None, Vec::new()),
    };
    if hours.len() != 24 || messages < 0 || chars < 0 || days.len() > MAX_HABIT_DAYS {
        return Err(MemoryError::CorruptDatabase(
            "stored habit counters are invalid".to_owned(),
        ));
    }
    hours[usize::from(flags.local_hour)] = hours[usize::from(flags.local_hour)]
        .checked_add(1)
        .ok_or(MemoryError::InvalidInput("habit hour counter overflow"))?;
    let next_messages = messages
        .checked_add(1)
        .ok_or(MemoryError::InvalidInput("habit message counter overflow"))?;
    let next_chars = chars
        .checked_add(content.chars().count().min(400) as i64)
        .ok_or(MemoryError::InvalidInput(
            "habit character counter overflow",
        ))?;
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

pub(super) fn insert_voice_sample_tx(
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
    let id = format!(
        "voice_{}",
        stable_hash(&format!("{}|{}", character_id.as_str(), reply))
    );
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

pub(super) fn read_meta_tx(
    transaction: &Transaction<'_>,
    key: &str,
) -> Result<Option<String>, MemoryError> {
    Ok(transaction
        .query_row("SELECT value FROM meta WHERE key=?1", params![key], |row| {
            row.get(0)
        })
        .optional()?)
}

pub(super) fn write_meta_tx(
    transaction: &Transaction<'_>,
    key: &str,
    value: &str,
) -> Result<(), MemoryError> {
    transaction.execute(
        "INSERT INTO meta(key, value) VALUES(?1, ?2) ON CONFLICT(key) DO UPDATE SET value=excluded.value",
        params![key, value],
    )?;
    Ok(())
}
