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
