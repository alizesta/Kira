pub fn build_block(
    store: &MemoryStore,
    character_id: &CharacterId,
    older: &[OlderMessage],
    voice_samples: bool,
    now: i64,
    query: Option<&str>,
    budget: usize,
) -> Result<String, MemoryError> {
    build_block_hybrid(store, character_id, older, voice_samples, now, query, None, None, 1, FACTS_SHOWN, budget)
}

#[allow(clippy::too_many_arguments)]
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
    top_k: usize,
    budget: usize,
) -> Result<String, MemoryError> {
    if now < 0 { return Err(MemoryError::InvalidInput("prompt timestamp must be non-negative")); }
    if budget == 0 { return Ok(String::new()); }
    let top_k = top_k.clamp(1, 50);
    let all_facts = store.list_facts(character_id, false, 10_000)?;
    let query = query.filter(|value| !value.trim().is_empty());
    let mut earlier_values = std::collections::HashMap::<String, String>::new();
    let facts = if let Some(q) = query {
        let recalled = store.retrieve_hybrid(
            character_id, q, query_vector, model_tag, index_version,
            top_k, now, 2_000, 20_000,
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
            let mut pinned: Vec<_> = all_facts.iter()
                .filter(|fact| matches!(fact.predicate.as_str(), "name" | "nick" | "pref_len") && fact.status == "active")
                .cloned()
                .collect();
            for fact in pinned.drain(..).rev() {
                if !selected.iter().any(|existing| existing.id == fact.id) { selected.insert(0, fact); }
            }
            selected
        }
    } else { all_facts.clone() };
    let mut parts = Vec::new();

    let selected_facts = select_facts(&facts, query, top_k, now);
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
