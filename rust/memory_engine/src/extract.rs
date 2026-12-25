//! Deterministic conversation extraction ported from kira/persona_memory.py.
use crate::{text, MemoryError};
use regex::Regex;
use std::sync::OnceLock;

pub const HABIT_MIN_MESSAGES: u64 = 15;
pub const MAX_VOICE_SAMPLES: usize = 30;
pub const MAX_HABIT_DAYS: usize = 400;
pub const DAY_SECONDS: i64 = 86_400;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExtractedFact {
    pub kind: String,
    pub label: String,
    pub value: String,
    pub quote: String,
    pub uncertain: bool,
    pub correction: bool,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExtractedMoment {
    pub kind: String,
    pub sentence: String,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LanguageRule {
    pub term: String,
    pub meaning: String,
    pub quote: String,
}

struct FactRule {
    regex: Regex,
    kind: &'static str,
}
struct PreferenceRule {
    regex: Regex,
    kind: &'static str,
    template: &'static str,
}
struct Patterns {
    fact_rules: Vec<FactRule>,
    preference_rules: Vec<PreferenceRule>,
    question: Regex,
    uncertain: Regex,
    correction: Regex,
    time: Regex,
    event: Regex,
    promise: Regex,
    laugh: Regex,
    sentence: Regex,
    explicit_meaning: Regex,
    meaning_question: Regex,
    tag: Regex,
    wish_question: Regex,
}
static PATTERNS: OnceLock<Result<Patterns, String>> = OnceLock::new();

fn patterns() -> Result<&'static Patterns, MemoryError> {
    match PATTERNS.get_or_init(|| build_patterns().map_err(|error| error.to_string())) {
        Ok(patterns) => Ok(patterns),
        Err(error) => Err(MemoryError::Regex(error.clone())),
    }
}

fn build_patterns() -> Result<Patterns, regex::Error> {
    let fact_rules = vec![
        FactRule {
            regex: Regex::new(
                r"(?i)(?:یادت\s*باشه|یادت\s*باشد|یادت\s*نره|remember\s+that|remember\s+this[:,]?)\s*[:،,]?\s*(.{3,140})",
            )?,
            kind: "note",
        },
        FactRule {
            regex: Regex::new(
                // The separator is required: without it "اسم منو ..." saved "نو" as the name.
                r"(?:(?:اسم|نام)\s*(?:من|م|خودم))(?:\s+|\s*[:،]\s*)(?:رو\s+)?(?:(?:هست|است|ـه)\s+)?[:،]?\s*([^\s.,!؟?،]{2,20})",
            )?,
            kind: "name",
        },
        FactRule {
            regex: Regex::new(r"(?i)my\s+name\s+is\s+([A-Za-z][\w'-]{1,20})")?,
            kind: "name",
        },
        FactRule {
            regex: Regex::new(r"(?:من\s+)?(\d{1,2})\s*سالمه")?,
            kind: "age",
        },
        FactRule {
            regex: Regex::new(r"(?i)i\s*(?:am|'m)\s+(\d{1,2})\s+years?\s+old")?,
            kind: "age",
        },
        FactRule {
            regex: Regex::new(r"(?:دوست\s*دارم|عاشق\s+(.{2,60}?)\s+هستم)\s*(.{0,60})")?,
            kind: "like",
        },
        FactRule {
            regex: Regex::new(r"(?i)(?:i\s+(?:really\s+)?(?:love|like|enjoy))\s+(.{2,60})")?,
            kind: "like",
        },
        FactRule {
            regex: Regex::new(r"(?:ازش\s*متنفرم|متنفرم\s+از|بدم\s*میاد\s+از)\s*(.{2,60})")?,
            kind: "dislike",
        },
        FactRule {
            regex: Regex::new(r"(?i)i\s+(?:really\s+)?(?:hate|can't stand)\s+(.{2,60})")?,
            kind: "dislike",
        },
        FactRule {
            regex: Regex::new(r"(?:شغلم|کارم)\s*(?:رو\s*)?(.{2,40})\s*(?:هست|ـه|است)")?,
            kind: "job",
        },
        FactRule {
            regex: Regex::new(r"(?i)i\s+work\s+as\s+(?:an?\s+)?(.{2,40})")?,
            kind: "job",
        },
        FactRule {
            regex: Regex::new(r"(?:اهل|ساکن)\s+([^\s.,!؟?،]{2,25})\s*(?:هستم|م|ام)")?,
            kind: "place",
        },
        FactRule {
            regex: Regex::new(r"(?i)i\s+live\s+in\s+([A-Za-z][\w\s'-]{1,25})")?,
            kind: "place",
        },
    ];
    let preference_rules = vec![
        PreferenceRule {
            regex: Regex::new(
                r"(?i)(?:کوتاه(?:\s*تر)?|مختصر)\s*(?:جواب|پاسخ)?\s*(?:بده|بگو)|keep\s+(?:it|answers?|replies)\s+short",
            )?,
            kind: "pref_len",
            template: "He prefers short answers",
        },
        PreferenceRule {
            regex: Regex::new(
                r"(?i)(?:مفصل|کامل|طولانی)(?:\s*تر)?\s*(?:جواب|پاسخ)?\s*(?:بده|بگو)|more\s+detail",
            )?,
            kind: "pref_len",
            template: "He prefers detailed answers",
        },
        PreferenceRule {
            regex: Regex::new(
                // The name must end the clause: "بهم بگو چطور ..." or "call me when ..." are not nicknames.
                r"(?i)(?:(?:صدام\s*کن|بهم\s*بگو|منو\s*صدا\s*کن)\s+([^\s.,!؟?،]{2,20})|call\s+me\s+([A-Za-z][\w'-]{1,20}))(?:\s+(?:جان|جون|از\s+این\s+به\s+بعد|لطفا|لطفاً|please|from\s+now\s+on))*\s*(?:[،,]|$)",
            )?,
            kind: "nick",
            template: "He likes to be called {}",
        },
    ];
    Ok(Patterns {
        fact_rules,
        preference_rules,
        question: Regex::new(
            r"(?i)(?:^|\s)(?:چیه|چیست|چی\s*هست|کیه|کجاست|چنده|کجام|کدومه|چند\s*سالمه|یادته|یادت\s*هست|می\s*دونی|میدونی|می\s*دانی|آیا)(?:\s|$)|^(?:do|does|did|can|could|would|will|what|what's|who|where|how|why|is|are|am)\b|\bdo\s+you\s+(?:know|remember)\b",
        )?,
        uncertain: Regex::new(
            r"(?i)شاید|فکر\s*کنم|احتمالا|احتمالاً|مطمئن\s*نیستم|یادم\s*نیست|\bmaybe\b|\bperhaps\b|i\s+think\b|not\s+sure|\bprobably\b",
        )?,
        correction: Regex::new(
            r"(?i)^(?:نه|نخیر|اشتباه|در\s*واقع|راستش|ببخشید|درستش|correction|actually|no)\b|اشتباه\s*گفتم|منظورم\s*این\s*بود|\bi\s+meant\b",
        )?,
        time: Regex::new(
            r"(?i)امروز|دیروز|دیشب|امشب|فردا|پس\s*فردا|هفته\s*(?:ی\s*)?(?:پیش|بعد|آینده|گذشته)|آخر\s*هفته|\btoday\b|\byesterday\b|\btonight\b|\btomorrow\b|\blast\s+week\b|\bnext\s+week\b",
        )?,
        event: Regex::new(
            r"(?i)امتحان|مصاحبه|قرار|تولد|سفر|عروسی|جلسه|کنکور|دکتر|پروژه|تحویل|نتیجه|\bexam\b|\binterview\b|\bbirthday\b|\btrip\b|\bwedding\b|\bmeeting\b|\bdoctor\b|\bdeadline\b|\bproject\b",
        )?,
        promise: Regex::new(
            r"(?i)قول\s*(?:می\s*دم|میدم|دادم)|بهت\s*(?:خبر\s*)?می\s*دم|بعداً?\s*بهت\s*می\s*گم|\bi\s+promise\b",
        )?,
        laugh: Regex::new(r"(?i)😂|🤣|هاها|ههه|هه\s*هه|\blol\b|\blmao\b")?,
        sentence: Regex::new(r"([^\n.!؟?？]+)([.!؟?？]*)")?,
        explicit_meaning: Regex::new(
            r"(?P<term>[^\s،,؛.!؟?\n]+(?:\s+[^\s،,؛.!؟?\n]+)?)\s+یعنی\s+(?P<meaning>[^،,؛.!؟?\n]{2,60})",
        )?,
        meaning_question: Regex::new(r"(?i)^(?:چی|چیه|چیست|چه|چطور|چگونه|what|why|how)\b")?,
        tag: Regex::new(r"^\s*\[[^\]\n]{1,30}\]\s*")?,
        wish_question: Regex::new(
            r"(?i)^(?:to\s+(?:know|ask|understand|see|find)|what|why|how|when|where|who|if|whether)\b",
        )?,
    })
}

const NOT_A_NICK: &[&str] = &[
    "چی", "چیه", "چرا", "چطور", "کی", "کجا", "وقتی", "اگه", "اگر", "بعدا", "بعداً", "فردا",
    "امشب", "ساعت", "جوک", "later", "tomorrow", "tonight", "back", "when", "if", "now",
];

fn normalize_part(text: &str) -> String {
    text.replace('ي', "ی")
        .replace('ك', "ک")
        .replace('\u{200c}', " ")
}
fn collapse(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}
fn captures_value(captures: &regex::Captures<'_>) -> String {
    captures
        .iter()
        .skip(1)
        .filter_map(|capture| {
            capture
                .map(|value| value.as_str().trim())
                .filter(|value| !value.is_empty())
        })
        .collect::<Vec<_>>()
        .join(" ")
}
fn clean_value(kind: &str, raw: &str, patterns: &Patterns) -> String {
    let mut value = raw
        .trim_matches(|character| " ,.:؛،".contains(character))
        .to_owned();
    let words: Vec<String> = normalize_part(&value)
        .split_whitespace()
        .map(str::to_owned)
        .collect();
    if words.is_empty() {
        return String::new();
    }
    const NOT_A_NAME: &[&str] = &[
        "چیه",
        "چیست",
        "چی",
        "کیه",
        "کی",
        "هست",
        "است",
        "رو",
        "را",
        "چطوره",
        "یادت",
        "یاد",
        "بذار",
        "عوض",
        "تغییر",
        "بگو",
        "صدا",
    ];
    const WISH_VERBS: &[&str] = &[
        "بدونم",
        "بدانم",
        "بپرسم",
        "بفهمم",
        "ببینم",
        "بگم",
        "بگویم",
        "برم",
        "بروم",
        "بیام",
        "بیایم",
        "بخونم",
        "بخوانم",
        "بخرم",
        "بنویسم",
        "بکنم",
        "بکشم",
        "بمونم",
        "بشنوم",
        "بخوابم",
        "باشم",
        "بزنم",
        "بسازم",
        "بخورم",
        "بیارم",
        "ببرم",
        "بذارم",
        "بشینم",
        "بخندم",
        "بشم",
        "بدم",
        "بتونم",
        "بتوانم",
        "بگیرم",
        "بفرستم",
        "بشناسم",
        "بیاموزم",
        "یاد بگیرم",
    ];
    const ASKING_WORDS: &[&str] = &[
        "چی",
        "چیه",
        "چرا",
        "چطور",
        "چگونه",
        "کی",
        "کجا",
        "کجاست",
        "چه",
        "کدوم",
        "آیا",
        "که",
    ];
    if kind == "name" {
        if value.ends_with("ست") && value.chars().count() >= 4 {
            value.truncate(value.len() - "ست".len());
        }
        if NOT_A_NAME.contains(&value.as_str()) {
            return String::new();
        }
    } else if kind == "place" && ASKING_WORDS.contains(&value.as_str()) {
        return String::new();
    } else if kind == "like" || kind == "dislike" {
        let lower = words.join(" ").to_lowercase();
        if words
            .iter()
            .any(|word| ASKING_WORDS.contains(&word.as_str()))
            || words.iter().any(|word| WISH_VERBS.contains(&word.as_str()))
            || lower.contains("یاد بگیرم")
            || patterns.wish_question.is_match(&lower)
        {
            return String::new();
        }
    }
    value
}
pub fn extract_facts_detailed(text: &str) -> Result<Vec<ExtractedFact>, MemoryError> {
    let patterns = patterns()?;
    let mut found = Vec::new();
    for captures in patterns.sentence.captures_iter(text) {
        let part = captures
            .get(1)
            .map(|value| value.as_str().trim())
            .unwrap_or_default();
        let ending = captures
            .get(2)
            .map(|value| value.as_str())
            .unwrap_or_default();
        let length = part.chars().count();
        if !(4..=160).contains(&length)
            || ending.contains('?')
            || ending.contains('؟')
            || ending.contains('\u{ff1f}')
            || patterns.question.is_match(&normalize_part(part))
        {
            continue;
        }
        let normalized = text::normalize(part);
        let uncertain = patterns.uncertain.is_match(&normalized);
        let correction = patterns.correction.is_match(&normalized);
        let mut preference_found = false;
        for rule in &patterns.preference_rules {
            if let Some(captures) = rule.regex.captures(&normalize_part(part)) {
                let value = captures_value(&captures);
                if rule.kind == "nick"
                    && (value.is_empty() || NOT_A_NICK.contains(&value.to_lowercase().as_str()))
                {
                    continue;
                }
                let label = if rule.template.contains("{}") {
                    rule.template.replace("{}", &value)
                } else {
                    rule.template.to_owned()
                };
                found.push(ExtractedFact {
                    kind: rule.kind.to_owned(),
                    label: label.clone(),
                    value: if value.is_empty() { label } else { value },
                    quote: part.to_owned(),
                    uncertain,
                    correction,
                });
                preference_found = true;
                break;
            }
        }
        if preference_found {
            continue;
        }
        for rule in &patterns.fact_rules {
            if let Some(captures) = rule.regex.captures(part) {
                let raw_value = captures_value(&captures);
                let value = if raw_value.is_empty() {
                    String::new()
                } else {
                    clean_value(rule.kind, &raw_value, patterns)
                };
                if !value.is_empty() {
                    found.push(ExtractedFact {
                        kind: rule.kind.to_owned(),
                        label: fact_label(rule.kind, &value),
                        value,
                        quote: part.to_owned(),
                        uncertain,
                        correction,
                    });
                }
                break;
            }
        }
    }
    Ok(found)
}
fn fact_label(kind: &str, value: &str) -> String {
    let template = match kind {
        "nick" => "He likes to be called {}",
        "name" => "His name is {}",
        "age" => "He is {} years old",
        "like" => "He likes {}",
        "dislike" => "He dislikes {}",
        "job" => "His work: {}",
        "place" => "He is from/lives in {}",
        "note" => "He asked her to remember: {}",
        _ => "{}",
    };
    template.replace("{}", value)
}

pub fn extract_moments(text: &str) -> Result<Vec<ExtractedMoment>, MemoryError> {
    let patterns = patterns()?;
    let mut moments = Vec::new();
    for captures in patterns.sentence.captures_iter(text) {
        let part = captures
            .get(1)
            .map(|value| value.as_str().trim())
            .unwrap_or_default();
        let ending = captures
            .get(2)
            .map(|value| value.as_str())
            .unwrap_or_default();
        let length = part.chars().count();
        if !(8..=160).contains(&length)
            || ending.contains('?')
            || ending.contains('؟')
            || ending.contains('\u{ff1f}')
            || patterns.question.is_match(&normalize_part(part))
        {
            continue;
        }
        let normalized = normalize_part(part);
        let kind = if patterns.promise.is_match(&normalized) {
            Some("promise")
        } else if patterns.time.is_match(&normalized) && patterns.event.is_match(&normalized) {
            Some("event")
        } else {
            None
        };
        if let Some(kind) = kind {
            moments.push(ExtractedMoment {
                kind: kind.to_owned(),
                sentence: part.to_owned(),
            });
            if moments.len() == 2 {
                break;
            }
        }
    }
    Ok(moments)
}

pub fn extract_language_rules(text: &str) -> Result<Vec<LanguageRule>, MemoryError> {
    let patterns = patterns()?;
    let mut rules = Vec::new();
    const TERM_STOP: &[&str] = &[
        "من",
        "تو",
        "او",
        "ما",
        "شما",
        "اونا",
        "این",
        "اون",
        "آن",
        "همین",
        "همون",
        "که",
        "پس",
        "خب",
        "حالا",
        "ولی",
        "اگه",
        "اگر",
        "وقتی",
        "یعنی",
        "هم",
        "همه",
        "هیچی",
        "اینکه",
        "آیا",
        "i",
        "you",
        "it",
        "this",
        "that",
    ];
    const TERM_CONDITIONAL: &[&str] = &[
        "اگه", "اگر", "وقتی", "هر", "تا", "چون", "if", "when", "because",
    ];
    for captures in patterns.explicit_meaning.captures_iter(text) {
        let term = captures
            .name("term")
            .map(|value| collapse(value.as_str()))
            .unwrap_or_default();
        let meaning = captures
            .name("meaning")
            .map(|value| collapse(value.as_str()))
            .unwrap_or_default();
        if term.is_empty()
            || meaning.is_empty()
            || term.chars().count() > 48
            || meaning.chars().count() > 60
        {
            continue;
        }
        let last_term = term
            .split_whitespace()
            .last()
            .unwrap_or_default()
            .to_lowercase();
        let first_term = term
            .split_whitespace()
            .next()
            .unwrap_or_default()
            .to_lowercase();
        let end = captures
            .get(0)
            .map(|value| value.end())
            .unwrap_or(text.len());
        let tail = text[end..].chars().take(2).collect::<String>();
        if TERM_STOP.contains(&last_term.as_str())
            || TERM_CONDITIONAL.contains(&first_term.as_str())
            || patterns.meaning_question.is_match(&meaning)
            || tail.trim_start().starts_with('؟')
            || tail.trim_start().starts_with('?')
        {
            continue;
        }
        let quote = captures
            .get(0)
            .map(|value| value.as_str().trim().to_owned())
            .unwrap_or_default();
        rules.push(LanguageRule {
            term,
            meaning,
            quote,
        });
    }
    Ok(rules)
}

pub fn clean_reply(raw: &str) -> Result<String, MemoryError> {
    Ok(patterns()?.tag.replace(raw, "").trim().to_owned())
}

pub fn voice_sample_allowed(text: &str, style_ok: bool) -> Result<bool, MemoryError> {
    let text = text.trim();
    if !style_ok || !(12..=240).contains(&text.chars().count()) {
        return Ok(false);
    }
    const BAD_VOICE: &[&str] = &[
        "http://",
        "https://",
        "\x60\x60\x60",
        "[نتایج",
        "language model",
        "as an ai",
        "مدل زبانی",
        "به عنوان یک هوش",
        "how can i help",
        "چطور می‌توانم کمک",
    ];
    let lower = text.to_lowercase();
    Ok(!BAD_VOICE.iter().any(|needle| lower.contains(needle)))
}

pub fn contains_laughter(text: &str) -> Result<bool, MemoryError> {
    Ok(patterns()?.laugh.is_match(text))
}

pub fn label_moment(kind: &str, text: &str, local_date: &str) -> String {
    if kind == "joke" {
        return text.to_owned();
    }
    let sentence: String = text.chars().take(140).collect();
    format!(
        "{local_date}: he said \"{sentence}\"{}",
        if kind == "promise" {
            " (a promise)"
        } else {
            ""
        }
    )
}

pub fn moment_ttl_seconds(kind: &str) -> Option<i64> {
    match kind {
        "event" => Some(45 * DAY_SECONDS),
        "promise" => Some(30 * DAY_SECONDS),
        "joke" => Some(120 * DAY_SECONDS),
        _ => None,
    }
}
pub fn moment_category(kind: &str) -> &'static str {
    match kind {
        "event" | "joke" => "event",
        "promise" => "temporary",
        _ => "event",
    }
}
pub fn language_rule_text(rule: &LanguageRule) -> String {
    format!("In this user's colloquial usage, «{}» means «{}»; interpret it using the surrounding context.", rule.term, rule.meaning)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::Value;

    #[test]
    fn extracts_explicit_persian_name_declarations() {
        for (input, expected) in [
            ("اسمم علیرضاست.", "علیرضا"),
            ("اسم من علی است.", "علی"),
            ("اسم خودم سارا است.", "سارا"),
            ("نامم رضاست.", "رضا"),
            ("نام من نیما است.", "نیما"),
        ] {
            let facts = extract_facts_detailed(input).expect("name extraction");
            assert!(
                facts.iter().any(|fact| fact.kind == "name" && fact.value == expected),
                "input: {input}; extracted: {facts:?}"
            );
        }

        let question = extract_facts_detailed("اسمم چیه؟").expect("question extraction");
        assert!(
            !question.iter().any(|fact| fact.kind == "name"),
            "a question must not be learned as a name: {question:?}"
        );
    }

    #[test]
    fn frozen_python_extraction_fixture_matches() {
        let fixture: Value =
            serde_json::from_str(include_str!("../fixtures/memory_task2_parity.json")).unwrap();
        let reference = &fixture["extraction"];

        for (input, expected) in reference["facts"].as_object().unwrap() {
            let actual = extract_facts_detailed(input).unwrap();
            assert_eq!(
                actual.len(),
                expected.as_array().unwrap().len(),
                "input: {input}"
            );
            for (fact, expected) in actual.iter().zip(expected.as_array().unwrap()) {
                assert_eq!(
                    fact.kind,
                    expected["kind"].as_str().unwrap(),
                    "input: {input}"
                );
                assert_eq!(
                    fact.label,
                    expected["label"].as_str().unwrap(),
                    "input: {input}"
                );
                assert_eq!(
                    fact.value,
                    expected["value"].as_str().unwrap(),
                    "input: {input}"
                );
                assert_eq!(
                    fact.quote,
                    expected["quote"].as_str().unwrap(),
                    "input: {input}"
                );
                assert_eq!(
                    fact.uncertain,
                    expected["uncertain"].as_bool().unwrap(),
                    "input: {input}"
                );
                assert_eq!(
                    fact.correction,
                    expected["correction"].as_bool().unwrap(),
                    "input: {input}"
                );
            }
        }

        for (input, expected) in reference["moments"].as_object().unwrap() {
            let actual = extract_moments(input).unwrap();
            let expected = expected.as_array().unwrap();
            assert_eq!(actual.len(), expected.len(), "input: {input}");
            for (moment, expected) in actual.iter().zip(expected) {
                assert_eq!(moment.kind, expected[0].as_str().unwrap(), "input: {input}");
                assert_eq!(
                    moment.sentence,
                    expected[1].as_str().unwrap(),
                    "input: {input}"
                );
            }
        }

        for (input, expected) in reference["language_rules"].as_object().unwrap() {
            let actual = extract_language_rules(input).unwrap();
            let expected = expected.as_array().unwrap();
            assert_eq!(actual.len(), expected.len(), "input: {input}");
            for (rule, expected) in actual.iter().zip(expected) {
                assert_eq!(
                    rule.term,
                    expected["term"].as_str().unwrap(),
                    "input: {input}"
                );
                assert_eq!(
                    rule.meaning,
                    expected["meaning"].as_str().unwrap(),
                    "input: {input}"
                );
                assert_eq!(
                    rule.quote,
                    expected["quote"].as_str().unwrap(),
                    "input: {input}"
                );
            }
        }

        let voice = &reference["voice"];
        let valid_reply = "This is a natural and sufficiently long assistant response.";
        assert_eq!(
            voice_sample_allowed(valid_reply, true).unwrap(),
            voice["valid"].as_bool().unwrap()
        );
        assert_eq!(
            voice_sample_allowed(valid_reply, false).unwrap(),
            voice["style_rejected"].as_bool().unwrap()
        );
        assert_eq!(
            voice_sample_allowed("https://example.com/a sufficiently long response", true).unwrap(),
            voice["bad_content"].as_bool().unwrap()
        );

        for (input, expected) in reference["jokes"].as_object().unwrap() {
            assert_eq!(
                contains_laughter(input).unwrap(),
                expected.as_bool().unwrap(),
                "input: {input}"
            );
        }

        for case in reference["joke_link"].as_array().unwrap() {
            let last_reply = case["last_assistant_reply"].as_str().unwrap();
            let admitted = case["last_reply_style_ok"].as_bool().unwrap()
                && voice_sample_allowed(last_reply, true).unwrap()
                && contains_laughter(case["user_message"].as_str().unwrap()).unwrap();
            assert_eq!(admitted, case["expected"].as_bool().unwrap());
        }
    }
}

#[cfg(test)]
mod name_separator_tests {
    use super::*;
    fn names(text: &str) -> Vec<String> {
        extract_facts_detailed(text)
            .unwrap()
            .into_iter()
            .filter(|fact| fact.kind == "name")
            .map(|fact| fact.value)
            .collect()
    }
    #[test]
    fn object_form_is_not_a_name() {
        assert!(names("اسم منو فراموش نکن").is_empty());
        assert_eq!(names("اسم من علی است"), ["علی"]);
        assert_eq!(names("اسمم: علی"), ["علی"]);
    }
    #[test]
    fn requests_are_not_nicknames() {
        let nicks = |text: &str| {
            extract_facts_detailed(text)
                .unwrap()
                .into_iter()
                .filter(|fact| fact.kind == "nick")
                .map(|fact| fact.value)
                .collect::<Vec<_>>()
        };
        assert!(nicks("بهم بگو چطور اینو درست کنم").is_empty());
        assert!(nicks("call me when it is done").is_empty());
        assert!(nicks("صدام کن وقتی تموم شد").is_empty());
        assert_eq!(nicks("صدام کن رئیس از این به بعد"), ["رئیس"]);
        assert_eq!(nicks("call me Ali"), ["Ali"]);
    }
}
