use super::*;

pub(super) fn select_facts(
    facts: &[FactRecord],
    query: Option<&str>,
    limit: usize,
    now: i64,
) -> Vec<FactRecord> {
    let current: Vec<_> = facts
        .iter()
        .filter(|fact| {
            fact.status != "retracted"
                && fact.valid_to.is_none_or(|expiry| expiry > now)
                && !matches!(
                    fact.predicate.as_str(),
                    "event" | "promise" | "joke" | "moment"
                )
                && fact.category != "event"
        })
        .cloned()
        .collect();
    if query.is_none() {
        let mut recent = current;
        recent.sort_by_key(|fact| fact.created_at);
        if recent.len() > limit {
            recent.drain(..recent.len() - limit);
        }
        return recent;
    }
    let mut pinned: Vec<_> = current
        .iter()
        .filter(|fact| {
            matches!(fact.predicate.as_str(), "name" | "nick" | "pref_len")
                && fact.status == "active"
        })
        .cloned()
        .collect();
    pinned.sort_by_key(|fact| std::cmp::Reverse(fact.created_at));
    pinned.truncate(3);
    let pinned_ids: std::collections::HashSet<_> = pinned
        .iter()
        .map(|fact| fact.id.as_str().to_owned())
        .collect();
    let remaining: Vec<_> = current
        .into_iter()
        .filter(|fact| {
            !pinned_ids.contains(fact.id.as_str())
                && fact.status != "retracted"
                && !matches!(
                    fact.predicate.as_str(),
                    "event" | "promise" | "joke" | "moment"
                )
                && fact.category != "event"
        })
        .collect();
    let mut ranked = rank_facts(remaining, query);
    pinned.extend(ranked.drain(..).take(limit.saturating_sub(pinned.len())));
    pinned
}

pub(super) fn rank_facts(facts: Vec<FactRecord>, query: Option<&str>) -> Vec<FactRecord> {
    let Some(query) = query else {
        let mut ordered = facts;
        ordered.sort_by_key(|fact| fact.created_at);
        return ordered;
    };
    let texts = facts
        .iter()
        .map(|fact| fact.text.clone())
        .collect::<Vec<_>>();
    crate::index::rank_texts(&texts, query)
        .into_iter()
        .filter_map(|index| facts.get(index).cloned())
        .collect()
}

pub(super) fn interest_line(
    facts: &[FactRecord],
    character_id: &CharacterId,
    query: &str,
    max_chars: usize,
) -> String {
    if max_chars < 40 || !crate::text::needs_recall(query) {
        return String::new();
    }
    let mut sections = Vec::new();
    let mut used = 0usize;
    let (likes_label, dislikes_label) = if character_id.as_str() == "kira" {
        ("He likes:", "He dislikes:")
    } else {
        ("The user likes:", "The user dislikes:")
    };
    for (predicate, label, limit) in [
        ("like", likes_label, 4usize),
        ("dislike", dislikes_label, 3usize),
    ] {
        let values = facts
            .iter()
            .filter(|fact| fact.predicate == predicate && fact.status == "active")
            .map(|fact| fact.value.clone())
            .collect::<Vec<_>>();
        let indices = crate::index::rank_texts(&values, query);
        let mut selected = Vec::new();
        for index in indices.into_iter().take(limit) {
            let Some(value) = values.get(index) else {
                continue;
            };
            let candidate = format!(
                "{label} {}",
                selected
                    .iter()
                    .chain(std::iter::once(value))
                    .cloned()
                    .collect::<Vec<_>>()
                    .join("; ")
            );
            let extra = candidate.chars().count() + if sections.is_empty() { 0 } else { 3 };
            if used + extra <= max_chars {
                selected.push(value.clone());
            }
        }
        if !selected.is_empty() {
            let section = format!("{label} {}", selected.join("; "));
            used += section.chars().count() + if sections.is_empty() { 0 } else { 3 };
            sections.push(section);
        }
    }
    sections.join(" | ")
}

pub(super) fn render_fact(
    character_id: &CharacterId,
    fact: &FactRecord,
    now: i64,
    earlier: Option<&str>,
    evidence_render: bool,
) -> String {
    let mut value = fact.text.split_whitespace().collect::<Vec<_>>().join(" ");
    if value.is_empty() {
        value = format!("{}: {}", fact.subject, fact.value);
    }
    if !evidence_render {
        return value;
    }
    let date = format_date(fact.created_at);
    if !date.is_empty() {
        value.push_str(&format!(" [{date}]"));
    }
    if fact.status == "uncertain" {
        value.push_str(if character_id.as_str() == "kira" {
            " (he sounded unsure)"
        } else {
            " (the user sounded unsure)"
        });
    }
    if let Some(previous) = earlier {
        let changed_by = if character_id.as_str() == "kira" {
            "he changed this"
        } else {
            "the user changed this"
        };
        value.push_str(&format!(
            " ({changed_by}; earlier: {})",
            previous.chars().take(60).collect::<String>()
        ));
    } else if fact.status == "superseded" {
        value.push_str(" (changed)");
    }
    if fact.valid_to.is_some_and(|expiry| expiry <= now)
        || matches!(fact.category.as_str(), "event" | "temporary")
    {
        value.push_str(" (may be over by now)");
    }
    value
}

pub fn format_date(timestamp: i64) -> String {
    if timestamp < 0 {
        return String::new();
    }
    let days = timestamp / 86_400;
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let mut year = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = mp + if mp < 10 { 3 } else { -9 };
    year += if month <= 2 { 1 } else { 0 };
    format!("{year:04}-{month:02}-{day:02}")
}
