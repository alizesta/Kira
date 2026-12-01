use super::*;

pub(super) fn digest(messages: &[OlderMessage], query: Option<&str>) -> Vec<String> {
    let mut rows: Vec<(usize, String)> = messages
        .iter()
        .enumerate()
        .filter(|(_, item)| item.role == "user")
        .filter_map(|(i, item)| {
            let text = item
                .content
                .split("--- فایل ضمیمه")
                .next()
                .unwrap_or(&item.content)
                .split_whitespace()
                .collect::<Vec<_>>()
                .join(" ");
            (text.chars().count() >= 8).then_some((i, text.chars().take(2_000).collect()))
        })
        .collect();
    if let Some(q) = query {
        let texts = rows
            .iter()
            .map(|(_, text)| text.clone())
            .collect::<Vec<_>>();
        let indices = crate::index::rank_texts(&texts, q);
        rows = indices
            .into_iter()
            .filter_map(|index| rows.get(index).cloned())
            .collect();
    } else if rows.len() > DIGEST_LINES {
        rows.drain(..rows.len() - DIGEST_LINES);
    }
    rows.into_iter()
        .take(DIGEST_LINES)
        .map(|(_, text)| compact_digest_line(&text, 240, query))
        .collect()
}

pub(super) fn compact_digest_line(text: &str, max_chars: usize, query: Option<&str>) -> String {
    let chars: Vec<char> = text.chars().collect();
    if chars.len() <= max_chars {
        return text.to_owned();
    }
    let mut start = 0usize;
    if let Some(q) = query {
        let normalized = crate::text::normalize(text);
        if let Some(position) = crate::text::query_terms(q)
            .iter()
            .filter(|term| term.chars().count() >= 3)
            .filter_map(|term| {
                normalized
                    .find(term.as_str())
                    .map(|byte| normalized[..byte].chars().count())
            })
            .min()
        {
            start = position
                .saturating_sub(max_chars / 3)
                .min(chars.len().saturating_sub(max_chars));
        }
    }
    let mut end = (start + max_chars).min(chars.len());
    let excerpt: String = chars[start..end].iter().collect();
    if let Some(boundary) = excerpt.rfind(|c: char| matches!(c, '.' | '!' | '?' | '؟' | '。')) {
        if boundary >= max_chars * 55 / 100 {
            end = start + excerpt[..=boundary].chars().count();
        }
    } else if let Some(boundary) = excerpt.rfind(' ') {
        if boundary >= max_chars * 65 / 100 {
            end = start + excerpt[..boundary].chars().count();
        }
    }
    format!(
        "{}{}{}",
        if start > 0 { "…" } else { "" },
        chars[start..end].iter().collect::<String>().trim_end(),
        if end < chars.len() { "…" } else { "" }
    )
}

/// Render the legacy habit observations; local dates were captured at ingestion.
pub(super) fn habit_lines(habits: &crate::store::HabitRecord) -> Vec<String> {
    let mut lines = Vec::new();
    if let Some((hour, count)) = habits
        .hour_counts
        .iter()
        .enumerate()
        .max_by_key(|(_, count)| *count)
    {
        if *count > 0 {
            lines.push(format!("Usually active around {hour:02}:00 (observed)"));
        }
    }
    if habits.days.len() >= 2 {
        lines.push(format!(
            "Active on {} distinct days (observed)",
            habits.days.len()
        ));
    }
    lines
}
