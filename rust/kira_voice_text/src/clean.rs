use regex::Regex;
use std::sync::OnceLock;

pub fn clean_for_speech(input: &str) -> String {
    static URL: OnceLock<Regex> = OnceLock::new();
    static TAG: OnceLock<Regex> = OnceLock::new();
    static SPACE: OnceLock<Regex> = OnceLock::new();
    let mut text = strip_blocks(input);
    text = scrub_lines(&text);
    let tag = TAG.get_or_init(|| Regex::new(r"(?i)\[(neutral|happy|excited|sad|bored|angry|shy|surprised|thinking)\]").expect("static regex"));
    text = tag.replace_all(&text, "").into_owned();
    let url = URL.get_or_init(|| Regex::new(r"https?://\S+").expect("static regex"));
    text = url.replace_all(&text, "").into_owned();
    text.retain(|ch| !matches!(ch as u32, 0x1f000..=0x1faff | 0x2600..=0x27bf | 0xfe0f | 0x200d));
    text.retain(|ch| !"*_\x60#>~|".contains(ch));
    SPACE.get_or_init(|| Regex::new(r"\s+").expect("static regex"))
        .replace_all(&text, " ").trim().to_owned()
}

pub fn strip_blocks(input: &str) -> String {
    let mut text = input.to_owned();
    for tag in ["think","thinking","thought","thoughts","reasoning","reflection","analysis","scratchpad","internal","router","notes_to_self","reason"] {
        let open = format!("<{tag}");
        let close = format!("</{tag}>");
        if let Some(start) = text.to_lowercase().find(&open) {
            if let Some(end) = text.to_lowercase()[start..].find(&close) {
                text.replace_range(start..start+end+close.len(), "");
            } else { text.truncate(start); }
        }
    }
    if let Some(start) = text.find("<|channel|>") {
        if let Some(end) = text[start..].find("<|end|>") { text.replace_range(start..start+end+8, ""); }
        else { text.truncate(start); }
    }
    text
}

pub fn scrub_lines(input: &str) -> String {
    input.lines()
        .filter(|line| {
            let lower = line.trim().to_lowercase();
            !["[system note", "[router", "[route", "[internal", "[kira internal", "[debug", "[tool note", "[note to self", "(internal", "(router"]
                .iter().any(|prefix| lower.starts_with(prefix))
        })
        .collect::<Vec<_>>().join("\n")
}
