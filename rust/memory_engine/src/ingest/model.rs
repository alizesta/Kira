use super::*;

const MAX_MODEL_FACTS: usize = 12;
const MAX_MODEL_SOURCES: usize = 256;
const MAX_MODEL_BATCH_CHARS: usize = 64_000;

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
    value
        .as_i64()
        .or_else(|| value.as_str().and_then(|value| value.parse::<i64>().ok()))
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
    if value.is_empty() {
        "note".to_owned()
    } else {
        value
    }
}

fn strip_json_fence(raw: &str) -> &str {
    let mut value = raw.trim();
    if let Some(rest) = value.strip_prefix("\x60\x60\x60") {
        value = rest.trim_start();
        if value
            .get(..4)
            .is_some_and(|prefix| prefix.eq_ignore_ascii_case("json"))
        {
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
    let object = item
        .as_object()
        .ok_or_else(|| "fact item is not an object".to_owned())?;
    let raw_quotes = object
        .get("quotes")
        .and_then(Value::as_array)
        .ok_or_else(|| "fact has no quotes array".to_owned())?;
    if raw_quotes.is_empty() {
        return Err("fact has no quotes".to_owned());
    }
    let subject = object
        .get("subject")
        .and_then(json_scalar_string)
        .filter(|value| !value.trim().is_empty())
        .unwrap_or_else(|| "user".to_owned())
        .to_lowercase();
    let subject: String = subject.chars().take(30).collect();
    let mut quotes = Vec::with_capacity(raw_quotes.len());
    for quote in raw_quotes {
        let quote_object = quote
            .as_object()
            .ok_or_else(|| "quote item is not an object".to_owned())?;
        let source_id = quote_object
            .get("source_id")
            .and_then(json_source_id)
            .ok_or_else(|| "quote source_id is invalid".to_owned())?;
        let speaker = quote_object
            .get("speaker")
            .and_then(Value::as_str)
            .ok_or_else(|| "quote speaker is missing".to_owned())?;
        let quote_text = quote_object
            .get("quote")
            .and_then(Value::as_str)
            .ok_or_else(|| "quote text is missing".to_owned())?;
        let source = sources
            .get(&source_id)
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
        object
            .get("predicate")
            .and_then(json_scalar_string)
            .as_deref()
            .unwrap_or("note"),
    );
    let value = object
        .get("value")
        .and_then(json_scalar_string)
        .map(|value| collapse_spaces(value.trim()))
        .filter(|value| !value.is_empty())
        .ok_or_else(|| "fact value is empty or missing".to_owned())?;
    let display = object
        .get("text")
        .and_then(json_scalar_string)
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
        Some(Value::String(value)) => Some(
            parse_date_epoch(value)
                // Valid through the named day, not until its first second.
                .map(|midnight| midnight.saturating_add(86_399))
                .map_err(|_| "valid_to must be a valid YYYY-MM-DD calendar date".to_owned())?,
        ),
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
    let mut source_map: HashMap<i64, &ModelSource> = HashMap::new();
    let mut source_error = if sources.len() > MAX_MODEL_SOURCES {
        Some("model source batch exceeds the supported limit".to_owned())
    } else {
        None
    };
    for source in sources {
        let source_id = match source.source_id.parse::<i64>() {
            Ok(id) if id >= 0 => id,
            _ => {
                source_error.get_or_insert_with(|| "model source ID is invalid".to_owned());
                continue;
            }
        };
        if source.speaker.trim().is_empty() || source.text.trim().is_empty() {
            source_error.get_or_insert_with(|| "model source speaker or text is empty".to_owned());
            continue;
        }
        if source_map.insert(source_id, source).is_some() {
            source_error.get_or_insert_with(|| "model source IDs are duplicated".to_owned());
        }
    }
    store.run_idempotent(character_id, batch_id, now, |transaction| {
        let mut report = ModelIngestReport::default();
        if let Some(reason) = source_error.as_deref() {
            quarantine_tx(transaction, character_id, reason, raw_json, now)?;
            report.rejected.push(reason.to_owned());
            return Ok(report);
        }
        if raw_json.chars().count() > MAX_MODEL_BATCH_CHARS {
            let reason = "model fact batch exceeds the supported size";
            quarantine_tx(transaction, character_id, reason, raw_json, now)?;
            report.rejected.push(reason.to_owned());
            return Ok(report);
        }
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
        if items.len() > MAX_MODEL_FACTS {
            let reason = format!(
                "model fact batch contains {} facts; maximum is {}",
                items.len(),
                MAX_MODEL_FACTS
            );
            quarantine_tx(transaction, character_id, &reason, raw_json, now)?;
            report.rejected.push(truncate_chars(&reason, 120));
            return Ok(report);
        }
        for item in items {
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
            let origin = draft.origin_key.clone().ok_or(MemoryError::InvalidInput(
                "model fact origin key is missing",
            ))?;
            let first = &quotes[0];
            let _inserted = ingest_fact_tx(
                transaction,
                character_id,
                draft,
                Some(&first.source_id.to_string()),
                &first.speaker,
                &first.quote,
                &first.source_text,
                false,
                now,
            )?;
            let fact_id = query_fact_by_origin(transaction, character_id, &origin)?
                .ok_or_else(|| {
                    MemoryError::CorruptDatabase(
                        "ingested model fact could not be read back".to_owned(),
                    )
                })?
                .id;
            for quote in quotes.iter().skip(1) {
                add_evidence_tx(
                    transaction,
                    character_id,
                    &fact_id,
                    Some(&quote.source_id.to_string()),
                    &quote.speaker,
                    &quote.quote,
                    now,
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
    if bytes[4] != b'-'
        || bytes[7] != b'-'
        || bytes
            .iter()
            .enumerate()
            .any(|(index, byte)| index != 4 && index != 7 && !byte.is_ascii_digit())
    {
        return Err(MemoryError::InvalidInput("date must use YYYY-MM-DD"));
    }
    let year = value[0..4]
        .parse::<i64>()
        .map_err(|_| MemoryError::InvalidInput("invalid date year"))?;
    let month = value[5..7]
        .parse::<i64>()
        .map_err(|_| MemoryError::InvalidInput("invalid date month"))?;
    let day = value[8..10]
        .parse::<i64>()
        .map_err(|_| MemoryError::InvalidInput("invalid date day"))?;
    if year < 1 || !(1..=12).contains(&month) {
        return Err(MemoryError::InvalidInput("invalid calendar date"));
    }
    let leap = year % 4 == 0 && (year % 100 != 0 || year % 400 == 0);
    let month_days: [i64; 12] = [
        31,
        if leap { 29 } else { 28 },
        31,
        30,
        31,
        30,
        31,
        31,
        30,
        31,
        30,
        31,
    ];
    if day < 1 || day > month_days[(month - 1) as usize] {
        return Err(MemoryError::InvalidInput("invalid calendar day"));
    }
    let adjusted_year = year - if month <= 2 { 1 } else { 0 };
    let era = if adjusted_year >= 0 {
        adjusted_year
    } else {
        adjusted_year - 399
    } / 400;
    let year_of_era = adjusted_year - era * 400;
    let adjusted_month = month + if month > 2 { -3 } else { 9 };
    let day_of_year = (153 * adjusted_month + 2) / 5 + day - 1;
    let day_of_era = year_of_era * 365 + year_of_era / 4 - year_of_era / 100 + day_of_year;
    let days_since_epoch = era * 146_097 + day_of_era - 719_468;
    days_since_epoch
        .checked_mul(86_400)
        .ok_or(MemoryError::InvalidInput("date timestamp overflow"))
}

pub(super) fn valid_local_date(value: &str) -> bool {
    parse_date_epoch(value).is_ok()
}
