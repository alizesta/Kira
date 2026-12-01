use super::*;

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
        return Err(MemoryError::InvalidInput(
            "invalid local date, hour, or message timestamp",
        ));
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
                .map_err(|_| {
                    MemoryError::CorruptDatabase("history watermark is not numeric".to_owned())
                })?;
            if watermark < 0 {
                return Err(MemoryError::CorruptDatabase(
                    "history watermark is negative".to_owned(),
                ));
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
                report.voice_sample_added =
                    insert_voice_sample_tx(transaction, character_id, &reply, now)?;
            }
            write_meta_tx(transaction, "last_reply", &reply)?;
            write_meta_tx(
                transaction,
                "last_reply_style_ok",
                if style_ok { "1" } else { "0" },
            )?;
        } else if role == "user" {
            let facts = extract::extract_facts_detailed(content)?;
            for fact in &facts {
                if record_extracted_fact(transaction, character_id, fact, message_id, content, now)?
                {
                    report.facts_added += 1;
                }
            }
            let moments = extract::extract_moments(content)?;
            for moment in &moments {
                if record_moment(
                    transaction,
                    character_id,
                    moment,
                    message_id,
                    content,
                    &flags.local_date,
                    now,
                )? {
                    report.moments_added += 1;
                }
            }
            let rules = extract::extract_language_rules(content)?;
            for rule in &rules {
                if record_language_rule(transaction, character_id, rule, message_id, content, now)?
                {
                    report.language_rules_added += 1;
                }
            }

            let last_reply = read_meta_tx(transaction, "last_reply")?.unwrap_or_default();
            let style_ok =
                read_meta_tx(transaction, "last_reply_style_ok")?.as_deref() == Some("1");
            if style_ok
                && extract::contains_laughter(content)?
                && extract::voice_sample_allowed(&last_reply, true)?
            {
                let display = format!(
                    "A line of {} that made the user laugh: \"{}\"",
                    title_character(character_id),
                    truncate_chars(&last_reply, 140)
                );
                let ttl = extract::moment_ttl_seconds("joke").ok_or(MemoryError::InvalidInput(
                    "joke expiration policy is missing",
                ))?;
                let valid_to = now.checked_add(ttl).ok_or(MemoryError::InvalidInput(
                    "joke expiration timestamp overflow",
                ))?;
                let draft = fact_draft(
                    "user",
                    "joke",
                    &display,
                    &display,
                    "event",
                    "active",
                    "user_laughter",
                    now,
                    Some(valid_to),
                    "joke",
                );
                report.joke_added = ingest_fact_tx(
                    transaction,
                    character_id,
                    draft,
                    Some(message_id),
                    "user",
                    content,
                    content,
                    true,
                    now,
                )?;
            }
            update_habits_tx(transaction, character_id, content, now, flags)?;
            report.habit_updated = true;
        }
        Ok(report)
    })
}

/// Clear the previous assistant line when the active character changes.
pub fn reset_last_reply(
    store: &MemoryStore,
    character_id: &CharacterId,
) -> Result<(), MemoryError> {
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
pub fn habit_lines(
    store: &MemoryStore,
    character_id: &CharacterId,
) -> Result<Vec<String>, MemoryError> {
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
            (
                "at night (00-06)",
                habits.hour_counts[0..6].iter().sum::<u64>(),
            ),
            (
                "in the morning (06-12)",
                habits.hour_counts[6..12].iter().sum::<u64>(),
            ),
            (
                "in the afternoon (12-18)",
                habits.hour_counts[12..18].iter().sum::<u64>(),
            ),
            (
                "in the evening (18-24)",
                habits.hour_counts[18..24].iter().sum::<u64>(),
            ),
        ];
        let mut best = bands[0];
        for band in bands.iter().skip(1) {
            if band.1 > best.1 {
                best = *band;
            }
        }
        if best.1 as f64 / habits.messages as f64 >= 0.45 {
            lines.push(format!(
                "Observed (he never said it): he mostly talks to her {}.",
                best.0
            ));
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
