//! Prompt projection for the Rust-owned long-term memory store.
use crate::{CharacterId, MemoryError, MemoryStore};
use crate::store::FactRecord;

pub const DEFAULT_BLOCK_BUDGET: usize = 4_200;
pub const FACTS_SHOWN: usize = 14;
pub const MOMENTS_SHOWN: usize = 8;
pub const SUMMARIES_SHOWN: usize = 3;
pub const VOICE_SHOWN: usize = 5;
pub const DIGEST_LINES: usize = 8;

const KIRA_HEADER: &str = "Kira's own memory (real, stored on this computer; it stays the same whichever model is writing the reply). Use it naturally and sparingly; never recite it or mention that it is a list. It is everything she knows about him: anything not listed here she does not know, and she must not pretend to.";
const KIRA_RELEVANT_HEADER: &str = "Kira's own memory (real, stored on this computer; it stays the same whichever model is writing the reply). Use it naturally and sparingly; never recite it or mention that it is a list. The facts below are only the ones that fit this message; if he asks about something that is not listed, she does not remember it and must say so instead of guessing.";

#[derive(Clone, Debug, Default)]
pub struct OlderMessage {
    pub role: String,
    pub content: String,
}

pub fn build_block(
    store: &MemoryStore,
    character_id: &CharacterId,
    older: &[OlderMessage],
    voice_samples: bool,
    now: i64,
    query: Option<&str>,
    budget: usize,
) -> Result<String, MemoryError> {
    build_block_hybrid(store, character_id, older, voice_samples, now, query, None, None, 1, budget)
}

pub fn build_block_hybrid(
    store: &MemoryStore,
    character_id: &CharacterId,
    older: &[OlderMessage],
    voice_samples: bool,
    now: i64,
    query: Option<&str>,
    query_vector: Option<&[f32]>,
    model_tag: Option<&str>,
    index_version: u32,
    budget: usize,
) -> Result<String, MemoryError> {
    if now < 0 { return Err(MemoryError::InvalidInput("prompt timestamp must be non-negative")); }
    if budget == 0 { return Ok(String::new()); }
    let all_facts = store.list_facts(character_id, false, 10_000)?;
    let query = query.filter(|value| !value.trim().is_empty());
    let mut earlier_values = std::collections::HashMap::<String, String>::new();
    let facts = if let Some(q) = query {
        let recalled = store.retrieve_hybrid(
            character_id, q, query_vector, model_tag, index_version,
            FACTS_SHOWN, now, 2_000, 20_000,
        )?;
        for item in &recalled {
            if let Some(earlier) = item.earlier_value.as_ref() {
                earlier_values.insert(item.id.clone(), earlier.clone());
            }
        }
        let positions: std::collections::HashMap<String, usize> = recalled.iter().enumerate()
            .map(|(index, item)| (item.id.clone(), index)).collect();
        let mut selected: Vec<_> = all_facts.iter()
            .filter(|fact| positions.contains_key(fact.id.as_str())).cloned().collect();
        selected.sort_by_key(|fact| positions.get(fact.id.as_str()).copied().unwrap_or(usize::MAX));
        if !crate::text::needs_recall(q) {
            all_facts.iter().filter(|fact| matches!(fact.predicate.as_str(), "name" | "nick" | "pref_len") && fact.status == "active").cloned().collect()
        } else {
            // Keep identity facts available even when lexical recall is narrow.
            // Do not fall back to ranking the entire corpus: that can inject
            // unrelated memories when retrieval intentionally returns no match.
            let mut pinned: Vec<_> = all_facts.iter().cloned()
                .filter(|fact| matches!(fact.predicate.as_str(), "name" | "nick" | "pref_len") && fact.status == "active")
                .collect();
            for fact in pinned.drain(..).rev() {
                if !selected.iter().any(|existing| existing.id == fact.id) { selected.insert(0, fact); }
            }
            selected
        }
    } else { all_facts.clone() };
    let mut parts = Vec::new();

    let selected_facts = select_facts(&facts, query, FACTS_SHOWN, now);
    if !selected_facts.is_empty() {
        let heading = match (character_id.as_str(), query.is_some()) {
            ("kira", true) => "What she knows about him that fits this message (each item comes from something he really wrote; the date is when he said it):".to_owned(),
            ("kira", false) => "What she knows about him:".to_owned(),
            ("ren", true) => "What Ren knows about the user that fits this message (each item comes from something the user really wrote; the date is when it was said):".to_owned(),
            ("mika", true) => "What Mika knows about the user that fits this message (each item comes from something the user really wrote; the date is when it was said):".to_owned(),
            ("ren", false) => "What Ren knows about the user:".to_owned(),
            ("mika", false) => "What Mika knows about the user:".to_owned(),
            _ => "What the character knows about the user:".to_owned(),
        };
        let mut section = heading.to_owned();
        for fact in selected_facts {
            section.push_str("\n- ");
            section.push_str(&render_fact(character_id, &fact, now, earlier_values.get(fact.id.as_str()).map(String::as_str), query.is_some()));
        }
        parts.push(section);
    }

    if let Some(q) = query {
        let max_chars = if budget >= 1_200 { 140 } else { 0 };
        let line = interest_line(&all_facts, character_id, q, max_chars);
        if !line.is_empty() {
            if let Some(section) = parts.first_mut() {
                section.push('\n');
                section.push_str(&line);
            } else {
                let heading = match character_id.as_str() {
                    "kira" => "What she knows about him that fits this message (each item comes from something he really wrote; the date is when he said it):",
                    "ren" => "What Ren knows about the user that fits this message (each item comes from something the user really wrote; the date is when it was said):",
                    "mika" => "What Mika knows about the user that fits this message (each item comes from something the user really wrote; the date is when it was said):",
                    _ => "What the character knows about the user that fits this message:",
                };
                parts.push(format!("{heading}\n{line}"));
            }
        }
    }

    let mut moments: Vec<FactRecord> = facts.iter()
        .filter(|f| f.status != "retracted")
        .filter(|f| voice_samples || f.predicate != "joke")
        .filter(|f| matches!(f.predicate.as_str(), "event" | "promise" | "joke" | "moment")
            || f.category == "event")
        .filter(|f| f.valid_to.is_none_or(|expiry| expiry > now))
        .cloned().collect();
    moments = rank_facts(moments, query);
    if moments.len() > MOMENTS_SHOWN { moments.drain(..moments.len() - MOMENTS_SHOWN); }
    if !moments.is_empty() {
        let heading = if character_id.as_str() == "kira" { "Moments and things he told her (dated; they may be over by now, so ask rather than assume):" } else { "Moments this character remembers (dated; they may be over by now, so ask rather than assume):" };
        let mut section = heading.to_owned();
        for fact in moments {
            section.push_str("\n- ");
            section.push_str(&render_fact(character_id, &fact, now, earlier_values.get(fact.id.as_str()).map(String::as_str), true));
        }
        parts.push(section);
    }

    let mut summaries = store.list_summaries(character_id, 10_000)?;
    if let Some(q) = query {
        let texts = summaries.iter().map(|summary| summary.text.clone()).collect::<Vec<_>>();
        let indices = crate::index::rank_texts(&texts, q);
        summaries = indices.into_iter().filter_map(|index| summaries.get(index).cloned()).collect();
    } else {
        summaries.truncate(SUMMARIES_SHOWN);
        summaries.reverse();
    }
    summaries.truncate(SUMMARIES_SHOWN);
    if !summaries.is_empty() {
        let mut section = "Older conversations (compressed summaries; may be incomplete):".to_owned();
        for item in summaries { section.push_str("\n- "); section.push_str(&item.text); }
        parts.push(section);
    }

    // Chat-history rows do not carry a character id. Never attach them to Ren or Mika.
    if character_id.as_str() == "kira" {
        let digest = digest(older, query);
        if !digest.is_empty() {
            let mut section = "Earlier topics he raised (older than the messages below):".to_owned();
            for line in digest { section.push_str("\n- "); section.push_str(&line); }
            parts.push(section);
        }
    }

    if voice_samples {
        let mut samples = store.list_voice_samples(character_id, 10)?;
        let mut selected = samples.into_iter().step_by(2).take(VOICE_SHOWN).collect::<Vec<_>>();
        selected.reverse();
        samples = selected;
        if !samples.is_empty() {
            let name = match character_id.as_str() { "kira" => "Kira", "ren" => "Ren", "mika" => "Mika", _ => "Character" };
            let mut section = format!("How {name} really sounds (their own recent lines). Match this rhythm, slang, attitude and length in your reply; do not copy the sentences:");
            for sample in samples { section.push_str("\n- "); section.push_str(&sample.text); }
            parts.push(section);
        }
    }

    if let Some(habits) = store.get_habits(character_id)? {
        if habits.messages >= 15 {
            let lines = crate::ingest::habit_lines_from_record(&habits);
            let lines = if let Some(q) = query {
                let indices = crate::index::rank_texts(&lines, q);
                indices.into_iter().take(2).filter_map(|index| lines.get(index).cloned()).collect::<Vec<_>>()
            } else { lines };
            if !lines.is_empty() {
                let heading = if character_id.as_str() == "kira" { "The relationship and his habits:" } else { "The user's observed habits:" };
                parts.push(format!("{heading}\n- {}", lines.join("\n- ")));
            }
        }
    }

    if parts.is_empty() { return Ok(String::new()); }
    let header = if character_id.as_str() == "kira" {
        if query.is_some() { KIRA_RELEVANT_HEADER.to_owned() } else { KIRA_HEADER.to_owned() }
    } else {
        let name = match character_id.as_str() { "ren" => "Ren", "mika" => "Mika", _ => "Character" };
        format!("{name}'s own memory (real, stored on this computer and isolated from other characters). Use it naturally and sparingly; never recite it or mention that it is a list. It contains only what this character knows about the user; anything not listed here is not remembered and must not be guessed.")
    };
    Ok(fit_memory_block(&header, &parts, budget))
}

fn select_facts(facts: &[FactRecord], query: Option<&str>, limit: usize, now: i64) -> Vec<FactRecord> {
    let current: Vec<_> = facts.iter().filter(|fact| {
        fact.status != "retracted"
            && fact.valid_to.is_none_or(|expiry| expiry > now)
            && !matches!(fact.predicate.as_str(), "event" | "promise" | "joke" | "moment")
            && fact.category != "event"
    }).cloned().collect();
    if query.is_none() {
        let mut recent = current;
        recent.sort_by_key(|fact| fact.created_at);
        if recent.len() > limit { recent.drain(..recent.len() - limit); }
        return recent;
    }
    let mut pinned: Vec<_> = current.iter()
        .filter(|fact| matches!(fact.predicate.as_str(), "name" | "nick" | "pref_len") && fact.status == "active")
        .cloned().collect();
    pinned.sort_by_key(|fact| std::cmp::Reverse(fact.created_at));
    pinned.truncate(3);
    let pinned_ids: std::collections::HashSet<_> = pinned.iter().map(|fact| fact.id.as_str().to_owned()).collect();
    let remaining: Vec<_> = current.into_iter().filter(|fact| {
        !pinned_ids.contains(fact.id.as_str()) && fact.status != "retracted"
            && !matches!(fact.predicate.as_str(), "event" | "promise" | "joke" | "moment")
            && fact.category != "event"
    }).collect();
    let mut ranked = rank_facts(remaining, query);
    pinned.extend(ranked.drain(..).take(limit.saturating_sub(pinned.len())));
    pinned
}

fn rank_facts(facts: Vec<FactRecord>, query: Option<&str>) -> Vec<FactRecord> {
    let Some(query) = query else {
        let mut ordered = facts;
        ordered.sort_by_key(|fact| fact.created_at);
        return ordered;
    };
    let texts = facts.iter().map(|fact| fact.text.clone()).collect::<Vec<_>>();
    crate::index::rank_texts(&texts, query).into_iter()
        .filter_map(|index| facts.get(index).cloned()).collect()
}

fn interest_line(facts: &[FactRecord], character_id: &CharacterId, query: &str, max_chars: usize) -> String {
    if max_chars < 40 || !crate::text::needs_recall(query) { return String::new(); }
    let mut sections = Vec::new();
    let mut used = 0usize;
    let (likes_label, dislikes_label) = if character_id.as_str() == "kira" {
        ("He likes:", "He dislikes:")
    } else {
        ("The user likes:", "The user dislikes:")
    };
    for (predicate, label, limit) in [("like", likes_label, 4usize), ("dislike", dislikes_label, 3usize)] {
        let values = facts.iter().filter(|fact| fact.predicate == predicate && fact.status == "active")
            .map(|fact| fact.value.clone()).collect::<Vec<_>>();
        let indices = crate::index::rank_texts(&values, query);
        let mut selected = Vec::new();
        for index in indices.into_iter().take(limit) {
            let Some(value) = values.get(index) else { continue; };
            let candidate = format!("{label} {}", selected.iter().chain(std::iter::once(value)).cloned().collect::<Vec<_>>().join("; "));
            let extra = candidate.chars().count() + if sections.is_empty() { 0 } else { 3 };
            if used + extra <= max_chars { selected.push(value.clone()); }
        }
        if !selected.is_empty() {
            let section = format!("{label} {}", selected.join("; "));
            used += section.chars().count() + if sections.is_empty() { 0 } else { 3 };
            sections.push(section);
        }
    }
    sections.join(" | ")
}

fn render_fact(character_id: &CharacterId, fact: &FactRecord, now: i64, earlier: Option<&str>, evidence_render: bool) -> String {
    let mut value = fact.text.split_whitespace().collect::<Vec<_>>().join(" ");
    if value.is_empty() { value = format!("{}: {}", fact.subject, fact.value); }
    if !evidence_render { return value; }
    let date = format_date(fact.created_at);
    if !date.is_empty() { value.push_str(&format!(" [{date}]")); }
    if fact.status == "uncertain" {
        value.push_str(if character_id.as_str() == "kira" {
            " (he sounded unsure)"
        } else {
            " (the user sounded unsure)"
        });
    }
    if let Some(previous) = earlier {
        let changed_by = if character_id.as_str() == "kira" { "he changed this" } else { "the user changed this" };
        value.push_str(&format!(" ({changed_by}; earlier: {})", previous.chars().take(60).collect::<String>()));
    } else if fact.status == "superseded" {
        value.push_str(" (changed)");
    }
    if fact.valid_to.is_some_and(|expiry| expiry <= now) || matches!(fact.category.as_str(), "event" | "temporary") {
        value.push_str(" (may be over by now)");
    }
    value
}

pub fn format_date(timestamp: i64) -> String {
    if timestamp < 0 { return String::new(); }
    let days = timestamp / 86_400;
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe/1_460 + doe/36_524 - doe/146_096) / 365;
    let mut year = yoe + era * 400;
    let doy = doe - (365*yoe + yoe/4 - yoe/100);
    let mp = (5*doy + 2)/153;
    let day = doy - (153*mp+2)/5 + 1;
    let month = mp + if mp < 10 { 3 } else { -9 };
    year += if month <= 2 { 1 } else { 0 };
    format!("{year:04}-{month:02}-{day:02}")
}

fn digest(messages: &[OlderMessage], query: Option<&str>) -> Vec<String> {
    let mut rows: Vec<(usize, String)> = messages.iter().enumerate()
        .filter(|(_, item)| item.role == "user")
        .filter_map(|(i, item)| {
            let text = item.content.split("--- فایل ضمیمه").next().unwrap_or(&item.content)
                .split_whitespace().collect::<Vec<_>>().join(" ");
            (text.chars().count() >= 8).then_some((i, text.chars().take(2_000).collect()))
        }).collect();
    if let Some(q) = query {
        let texts = rows.iter().map(|(_, text)| text.clone()).collect::<Vec<_>>();
        let indices = crate::index::rank_texts(&texts, q);
        rows = indices.into_iter().filter_map(|index| rows.get(index).cloned()).collect();
    } else if rows.len() > DIGEST_LINES {
        rows.drain(..rows.len() - DIGEST_LINES);
    }
    rows.into_iter().take(DIGEST_LINES).map(|(_, text)| compact_digest_line(&text, 240, query)).collect()
}

fn compact_digest_line(text: &str, max_chars: usize, query: Option<&str>) -> String {
    let chars: Vec<char> = text.chars().collect();
    if chars.len() <= max_chars { return text.to_owned(); }
    let mut start = 0usize;
    if let Some(q) = query {
        let normalized = crate::text::normalize(text);
        if let Some(position) = crate::text::query_terms(q).iter()
            .filter(|term| term.chars().count() >= 3)
            .filter_map(|term| normalized.find(term.as_str()).map(|byte| normalized[..byte].chars().count())).min() {
            start = position.saturating_sub(max_chars / 3).min(chars.len().saturating_sub(max_chars));
        }
    }
    let mut end = (start + max_chars).min(chars.len());
    let excerpt: String = chars[start..end].iter().collect();
    if let Some(boundary) = excerpt.rfind(|c: char| matches!(c, '.' | '!' | '?' | '؟' | '。')) {
        if boundary >= max_chars * 55 / 100 { end = start + excerpt[..=boundary].chars().count(); }
    } else if let Some(boundary) = excerpt.rfind(' ') {
        if boundary >= max_chars * 65 / 100 { end = start + excerpt[..boundary].chars().count(); }
    }
    format!("{}{}{}", if start > 0 { "…" } else { "" }, chars[start..end].iter().collect::<String>().trim_end(), if end < chars.len() { "…" } else { "" })
}

fn habit_lines(habits: &crate::store::HabitRecord) -> Vec<String> {
    let mut lines = Vec::new();
    if let Some((hour, count)) = habits.hour_counts.iter().enumerate().max_by_key(|(_, count)| *count) {
        if *count > 0 { lines.push(format!("Usually active around {hour:02}:00 (observed)")); }
    }
    if habits.days.len() >= 2 { lines.push(format!("Active on {} distinct days (observed)", habits.days.len())); }
    lines
}

/// Preserve only complete sections/items; later sections can still fit if an earlier one is oversized.
pub fn fit_memory_block(header: &str, parts: &[String], budget: usize) -> String {
    if budget == 0 || header.is_empty() || header.chars().count() > budget { return String::new(); }
    let mut selected = vec![header.to_owned()];
    let mut used = header.chars().count();
    for part in parts {
        let part = part.trim();
        if part.is_empty() { continue; }
        if used + 2 + part.chars().count() <= budget {
            selected.push(part.to_owned());
            used += 2 + part.chars().count();
            continue;
        }
        let mut lines = part.lines();
        let Some(heading) = lines.next() else { continue; };
        let mut fitting = vec![heading.to_owned()];
        for line in lines {
            let candidate = fitting.join("\n") + "\n" + line;
            if used + 2 + candidate.chars().count() <= budget { fitting.push(line.to_owned()); }
        }
        if fitting.len() > 1 {
            let fragment = fitting.join("\n");
            used += 2 + fragment.chars().count();
            selected.push(fragment);
        }
    }
    selected.join("\n\n")
}

/// Join short anaphoric follow-ups to the preceding user turn; never join small talk.
pub fn query_from_context(previous_user: &str, current: &str) -> String {
    let query = current.chars().take(500).collect::<String>().split_whitespace().collect::<Vec<_>>().join(" ");
    let previous = previous_user.split_whitespace().collect::<Vec<_>>().join(" ");
    if query.is_empty() || query.chars().count() >= 25 || previous.is_empty() || !crate::text::needs_recall(&query) {
        return query;
    }
    let normalized = crate::text::normalize(&query)
        .trim_matches(|character: char| matches!(character, '.' | '!' | '?' | '؟' | '،' | ','))
        .to_owned();
    let pattern = regex::Regex::new(
        r"(?i)^(?:(?:و\s*)?(?:اون|آن|این|همون|همین)(?:\s+(?:یکی|مورد))?|اولی|دومی|سومی|قبلی|مورد\s+قبلی|that\s+one|the\s+other\s+one|what\s+about\s+(?:it|that)|and\s+(?:it|that))(?:[\s.!?؟،,]|$)"
    );
    let is_follow_up = pattern.is_ok_and(|regex| regex.is_match(&normalized));
    if !is_follow_up { return query; }
    let previous_chars: Vec<char> = previous.chars().collect();
    let context: String = previous_chars[previous_chars.len().saturating_sub(200)..].iter().collect();
    format!("{context} {query}").trim().to_owned()
}

pub fn summarize(messages: &[crate::lifecycle::HistoryMessage]) -> String {
    let users: Vec<(usize, String)> = messages.iter().enumerate()
        .filter(|(_, message)| message.role == "user")
        .map(|(index, message)| {
            let text = message.content.split("\n\n[فایل ضمیمه").next().unwrap_or(&message.content)
                .split("--- فایل ضمیمه").next().unwrap_or(&message.content)
                .split_whitespace().collect::<Vec<_>>().join(" ");
            (index, text)
        })
        .filter(|(_, text)| text.chars().count() >= 12)
        .collect();
    let mut ranked: Vec<usize> = (0..users.len()).collect();
    ranked.sort_by_key(|index| std::cmp::Reverse(users[*index].1.chars().count().min(120)));
    let mut picked: Vec<(usize, String)> = Vec::new();
    for index in ranked {
        let text = &users[index].1;
        let words: std::collections::HashSet<_> = crate::text::normalize(text).split_whitespace().map(str::to_owned).collect();
        let duplicate = picked.iter().any(|(_, existing)| {
            let other: std::collections::HashSet<_> = crate::text::normalize(existing).split_whitespace().map(str::to_owned).collect();
            let intersection = words.intersection(&other).count();
            let union = words.union(&other).count().max(1);
            intersection as f64 / union as f64 > 0.5
        });
        if !duplicate {
            let mut excerpt: String = text.chars().take(90).collect();
            if text.chars().count() > 90 { excerpt.push('…'); }
            picked.push((users[index].0, excerpt));
        }
        if picked.len() == 5 { break; }
    }
    picked.sort_by_key(|(index, _)| *index);
    let mut result = format!("{} of his messages. Things he brought up: {}", users.len(),
        picked.into_iter().map(|(_, text)| text).collect::<Vec<_>>().join("; "));
    let mut states = Vec::<(String, usize)>::new();
    for message in messages.iter().filter(|message| message.role == "user") {
        for state in &message.state_labels {
            if ["down","stressed","frustrated","excited","praise","flirt"].contains(&state.as_str()) {
                if let Some(entry) = states.iter_mut().find(|entry| entry.0.as_str() == state.as_str()) {
                    entry.1 += 1;
                } else {
                    states.push((state.clone(), 1));
                }
            }
        }
    }
    if !states.is_empty() {
        states.sort_by_key(|(_, count)| std::cmp::Reverse(*count));
        let rendered = states.into_iter().map(|(name,count)| format!("{name} x{count}")).collect::<Vec<_>>().join(", ");
        result.push_str(&format!(". He sounded: {rendered}"));
    }
    result.chars().take(700).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::FactDraft;
    use std::{fs, time::{SystemTime, UNIX_EPOCH}};

    fn test_store(character_id: &str) -> (std::path::PathBuf, MemoryStore, CharacterId) {
        let stamp = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_nanos());
        let root = std::env::temp_dir().join(format!("kira-memory-prompt-{}-{stamp}", std::process::id()));
        fs::create_dir_all(&root).unwrap();
        let character = CharacterId::new(character_id).unwrap();
        let store = MemoryStore::open(&root, &character).unwrap();
        (root, store, character)
    }

    fn draft(predicate: &str, text: &str, now: i64) -> FactDraft {
        FactDraft {
            subject: "user".to_owned(), predicate: predicate.to_owned(), value: text.to_owned(),
            text: text.to_owned(), category: "permanent".to_owned(), status: "active".to_owned(),
            tier: "active".to_owned(), source_kind: "user".to_owned(), valid_from: now,
            valid_to: None, supersedes: Vec::new(), legacy: false, origin_key: None,
        }
    }

    #[test]
    fn ren_rendering_uses_user_perspective_not_kira_pronouns() {
        let character = CharacterId::new("ren").unwrap();
        let mut record = crate::store::FactRecord {
            id: crate::FactId::new_for_test(),
            character_id: "ren".to_owned(),
            subject: "user".to_owned(),
            predicate: "note".to_owned(),
            value: "detail".to_owned(),
            text: "The user prefers concise answers".to_owned(),
            category: "permanent".to_owned(),
            status: "uncertain".to_owned(),
            tier: "active".to_owned(),
            source_kind: "user".to_owned(),
            valid_from: 1,
            valid_to: None,
            supersedes: Vec::new(),
            legacy: false,
            origin_key: None,
            created_at: 1,
            updated_at: 1,
        };
        let rendered = render_fact(&character, &record, 2, Some("older preference"), true);
        assert!(rendered.contains("the user sounded unsure"));
        assert!(rendered.contains("the user changed this"));
        assert!(!rendered.contains("he sounded"));
        record.status = "active".to_owned();
    }

    #[test]
    fn fitting_keeps_complete_lines_and_never_exceeds_budget() {
        let header = "H";
        let parts = vec!["Section\n- first\n- second".to_owned(), "Later\n- item".to_owned()];
        let result = fit_memory_block(header, &parts, 15);
        assert!(result.starts_with("H"));
        assert!(result.chars().count() <= 15);
        assert!(!result.contains("- second"));
    }

    #[test]
    fn query_followup_only_joins_anaphoric_short_turns() {
        assert_eq!(query_from_context("I have an exam tomorrow", "what about it"), "I have an exam tomorrow what about it");
        assert_eq!(query_from_context("I have an exam tomorrow", "hello"), "hello");
        assert_eq!(query_from_context("I have an exam tomorrow", "more details"), "more details");
    }

    #[test]
    fn prompt_is_character_isolated_and_query_relevance_is_applied() {
        let now = 1_800_000_000;
        let (root, kira_store, kira) = test_store("kira");
        let (ren_root, ren_store, ren) = test_store("ren");
        kira_store.create_fact(&kira, &draft("name", "His name is Arman", now - 100), now - 100).unwrap();
        kira_store.create_fact(&kira, &draft("note", "He has an exam tomorrow", now - 90), now - 90).unwrap();
        ren_store.create_fact(&ren, &draft("note", "The user is a robotics engineer", now - 80), now - 80).unwrap();

        let kira_block = build_block(&kira_store, &kira, &[], false, now, None, DEFAULT_BLOCK_BUDGET).unwrap();
        let ren_block = build_block(&ren_store, &ren, &[], false, now, None, DEFAULT_BLOCK_BUDGET).unwrap();
        assert!(kira_block.contains("His name is Arman"));
        assert!(!kira_block.contains("robotics engineer"));
        assert!(ren_block.contains("robotics engineer"));
        assert!(!ren_block.contains("Arman"));

        let relevant = build_block(&kira_store, &kira, &[], false, now, Some("exam tomorrow"), DEFAULT_BLOCK_BUDGET).unwrap();
        assert!(relevant.contains("He has an exam tomorrow"));
        assert!(relevant.contains("["));
        let small_talk = build_block(&kira_store, &kira, &[], false, now, Some("hello"), DEFAULT_BLOCK_BUDGET).unwrap();
        assert!(small_talk.contains("His name is Arman"));
        assert!(!small_talk.contains("exam tomorrow"));

        drop(kira_store);
        drop(ren_store);
        let _ = fs::remove_dir_all(root);
        let _ = fs::remove_dir_all(ren_root);
    }
}
