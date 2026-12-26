//! Native parsing of model-authored emotion metadata.
use serde::Serialize;
use serde_json::Value;

#[derive(Serialize)]
struct ParsedReply {
    text: String,
    emotions: Vec<String>,
    intensity: Option<u8>,
    source: &'static str,
}

fn name_key(value: &str) -> String {
    value
        .trim()
        .to_lowercase()
        .chars()
        .map(|ch| if ch == '-' || ch == ' ' { '_' } else { ch })
        .collect()
}

fn resolve_name(value: &str, library: &Value) -> Option<String> {
    let key = name_key(value);
    if key.is_empty() {
        return None;
    }
    for item in library.as_array()? {
        let id = item.get("id")?.as_str()?.trim().to_lowercase();
        if id == key {
            return Some(id);
        }
        let name = item.get("name").and_then(Value::as_str).unwrap_or("");
        if name_key(name) == key {
            return Some(id);
        }
        if item
            .get("aliases")
            .and_then(Value::as_array)
            .is_some_and(|aliases| {
                aliases
                    .iter()
                    .filter_map(Value::as_str)
                    .any(|alias| name_key(alias) == key)
            })
        {
            return Some(id);
        }
    }
    None
}

fn split_names(value: &str) -> Vec<String> {
    value
        .to_lowercase()
        .replace(" and ", "|")
        .split(['+', '&', '/', ',', '|'])
        .map(str::trim)
        .filter(|part| !part.is_empty())
        .map(str::to_owned)
        .collect()
}

fn parse_token(token: &str, library: &Value) -> Option<(Vec<String>, Option<u8>)> {
    let mut value = token.trim().to_lowercase();
    if let Some(rest) = value
        .strip_prefix("emotion=")
        .or_else(|| value.strip_prefix("emotion:"))
    {
        value = rest.trim().to_owned();
    }
    let mut intensity = None;
    let end = value.trim_end_matches('%').trim_end();
    let digit_start = end
        .char_indices()
        .rev()
        .take_while(|(_, c)| c.is_ascii_digit())
        .last()
        .map(|(i, _)| i);
    if let Some(start) = digit_start {
        let prefix = end[..start].trim_end();
        let boundary = prefix
            .chars()
            .last()
            .is_some_and(|c| matches!(c, ':' | '|' | ',' | '=' | ' '));
        if boundary {
            let digits = &end[start..];
            if let Ok(number) = digits.parse::<u16>() {
                intensity = Some(number.min(100) as u8);
                value = prefix
                    .trim_end_matches([':', '|', ',', '=', ' '])
                    .to_owned();
                if let Some(rest) = value.strip_suffix("intensity") {
                    value = rest.trim().to_owned();
                }
            }
        }
    }
    value = value
        .trim_matches(|c: char| matches!(c, ':' | '|' | ',' | '=' | ' ' | '-'))
        .to_owned();
    if value.is_empty() {
        return None;
    }
    let mut ids = Vec::new();
    for part in split_names(&value) {
        let id = resolve_name(&part, library)?;
        if !ids.contains(&id) {
            ids.push(id);
        }
    }
    if ids.is_empty() {
        None
    } else {
        Some((ids, intensity))
    }
}

fn clean_whitespace(value: &str) -> String {
    // Preserve Markdown/code indentation and intentional blank lines. Only remove
    // whitespace surrounding the complete reply; never rewrite its interior.
    value.trim().to_owned()
}

pub fn parse_reply_tags(value: &str, library: &Value) -> Result<String, String> {
    if !library.is_array() {
        return Err("emotion library projection must be an array".to_owned());
    }
    let mut raw = value.to_owned();
    while let Some(start) = raw.find("<think>") {
        if let Some(relative_end) = raw[start + 7..].find("</think>") {
            let end = start + 7 + relative_end + 8;
            raw.replace_range(start..end, "");
        } else {
            raw.truncate(start);
            break;
        }
    }

    let mut found: Option<(Vec<String>, Option<u8>)> = None;
    let mut remove = Vec::new();
    let mut cursor = 0;
    while let Some(relative_start) = raw[cursor..].find('[') {
        let start = cursor + relative_start;
        let Some(relative_end) = raw[start + 1..].find(']') else {
            break;
        };
        let end = start + 1 + relative_end;
        let token = &raw[start + 1..end];
        if token.len() <= 60 && !token.chars().any(|ch| matches!(ch, '[' | ']' | '\n')) {
            if let Some(parsed) = parse_token(token, library) {
                remove.push((start, end + 1));
                if found.is_none() {
                    found = Some(parsed);
                }
            }
        }
        cursor = end + 1;
    }
    for (start, end) in remove.into_iter().rev() {
        raw.replace_range(start..end, "");
    }

    let first = raw.trim_start().lines().next().unwrap_or("").trim();
    if found.is_none()
        && first.starts_with('[')
        && first.ends_with(']')
        && first.len() <= 52
        // A tag is a word; "[1, 2]" is part of the answer.
        && first.chars().any(char::is_alphabetic)
        && first
            .chars()
            .all(|c| c.is_alphanumeric() || " _+&/:|=,0123456789%.-[]".contains(c))
    {
        let trimmed = raw.trim_start();
        raw = trimmed
            .split_once('\n')
            .map(|(_, rest)| rest.to_owned())
            .unwrap_or_default();
    }

    let legacy_moods = [
        "neutral",
        "happy",
        "excited",
        "sad",
        "bored",
        "angry",
        "shy",
        "surprised",
        "thinking",
        "sleepy",
    ];
    let mut retained_lines = Vec::new();
    for line in raw.lines() {
        let bare = line
            .trim()
            .trim_end_matches(['.', '!', ',', ':', ';'])
            .trim();
        if legacy_moods
            .iter()
            .any(|mood| bare.eq_ignore_ascii_case(mood))
        {
            if found.is_none() {
                if let Some(id) = resolve_name(bare, library) {
                    found = Some((vec![id], None));
                }
            }
            continue;
        }
        let lower = line.trim().to_lowercase();
        if lower.starts_with("mood:")
            || lower.starts_with("mood=")
            || lower.starts_with("emotion:")
            || lower.starts_with("emotion=")
            || lower.starts_with("حالت:")
            || lower.starts_with("حالت=")
            || lower.starts_with("情绪：")
            || lower.starts_with("情绪:")
        {
            continue;
        }
        retained_lines.push(line);
    }
    raw = retained_lines.join("\n");
    let text = clean_whitespace(&raw);
    let parsed = match found {
        Some((emotions, intensity)) => ParsedReply {
            text,
            emotions,
            intensity,
            source: "tag",
        },
        None => ParsedReply {
            text,
            emotions: Vec::new(),
            intensity: None,
            source: "none",
        },
    };
    serde_json::to_string(&parsed).map_err(|error| error.to_string())
}
