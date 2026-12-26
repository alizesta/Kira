use regex::Regex;
use std::collections::HashSet;
use std::sync::OnceLock;
use crate::normalize::normalize_fa;

fn hallucination_rx() -> Option<&'static Regex> {
    static RX: OnceLock<Option<Regex>> = OnceLock::new();
    RX.get_or_init(|| Regex::new(r"(?i)زیرنویس|ترجمه\s*(?:و|ی)?\s*زیرنویس|امارا|amara\.org|subtitles?\s+by|thanks?\s+for\s+watching|thank\s+you\s+for\s+watching|please\s+subscribe|like\s+and\s+subscribe|www\.|\.com\b|در\s+ویدیو\s+بعدی|ویدئو\s+بعدی|لطفا?\s+مشترک|مشترک\s+شوید|♪|\[music\]|\[موسیقی\]").ok()).as_ref()
}
fn words_rx() -> Option<&'static Regex> {
    static RX: OnceLock<Option<Regex>> = OnceLock::new();
    RX.get_or_init(|| Regex::new(r"\w+").ok()).as_ref()
}
const CONNECTORS: &[&str] = &["و","که","اما","ولی","چون","یعنی","تا","با","برای","از","به","در","اگه","اگر","یا","پس","بعدش","بعد","اینکه","آخه","خب","ببین","مثلا","مثلاً","هم","این","اون","یه","یک","and","but","so","because","to","the","a","of","or","if","then"];

pub fn is_hallucination(input: &str) -> bool {
    let text = input.trim();
    if text.is_empty() { return true; }
    let Some(words_rx)=words_rx() else { return false; };
    if !words_rx.is_match(text) { return true; }
    if text.chars().count() <= 90 && hallucination_rx().map(|rx|rx.is_match(text)).unwrap_or(false) { return true; }
    let lowered = text.to_lowercase();
    let words: Vec<String> = words_rx.find_iter(&lowered).map(|m| m.as_str().to_owned()).collect();
    words.len() >= 4 && words.iter().collect::<HashSet<_>>().len() == 1
}
pub fn grace_for(input: &str) -> f32 {
    let text = input.trim();
    if text.is_empty() { return 0.0; }
    let last = text.chars().last().unwrap_or(' ');
    let tail = text.split_whitespace().last().unwrap_or("").trim_matches(|c: char| ".!?؟… ,،؛:;'\"".contains(c)).to_lowercase();
    let mut grace: f32 = if ".!?؟…".contains(last) { 0.30 } else if ",،؛:;".contains(last) { 0.85 } else { 0.60 };
    if CONNECTORS.contains(&tail.as_str()) { grace = grace.max(0.95); }
    if text.split_whitespace().count() <= 2 && !".!?؟…".contains(last) { grace = grace.max(0.75); }
    grace
}
pub fn merge_text(first: &str, second: &str) -> String {
    let a = first.trim(); let b = second.trim();
    match (a.is_empty(), b.is_empty()) {
        (true, true) => String::new(), (false, true) => a.to_owned(),
        (true, false) => b.to_owned(), (false, false) => format!("{a} {b}"),
    }
}
pub fn clean_transcript(input: &str, language: Option<&str>) -> String {
    let text = if language.is_none() || language == Some("fa") { normalize_fa(input) }
        else { input.split_whitespace().collect::<Vec<_>>().join(" ") };
    if is_hallucination(&text) { String::new() } else { text }
}
