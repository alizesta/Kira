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
