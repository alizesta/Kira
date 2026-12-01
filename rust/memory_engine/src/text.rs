//! Persian-aware normalization and deterministic lexical indexing primitives.
use std::collections::{HashMap, HashSet};

const STOP_WORDS: &[&str] = &[
    "و", "در", "به", "از", "که", "را", "این", "آن", "با", "برای", "من", "تو", "او", "ما", "شما",
    "هم", "یا", "اما", "اگر", "هست", "است", "بود", "می", "رو", "ها", "های", "یه", "یک", "تا", "بر",
    "the", "a", "an", "is", "are", "was", "were", "to", "of", "and", "in", "on", "for", "it", "i",
    "you", "he", "she", "my", "me", "that", "this", "be", "do", "does", "did",
];

const BM25_K1: f64 = 1.4;
const BM25_B: f64 = 0.75;
pub const MIN_BM25_RATIO: f64 = 0.35;

fn is_mark(character: char) -> bool {
    matches!(
        character,
        '\u{0640}' | '\u{0670}' | '\u{200d}' | '\u{200e}' | '\u{200f}'
    ) || ('\u{064b}'..='\u{065f}').contains(&character)
}

fn map_character(character: char) -> char {
    match character {
        'ي' => 'ی',
        'ك' => 'ک',
        'ۀ' | 'ة' => 'ه',
        'أ' | 'إ' | 'ٱ' => 'ا',
        'ؤ' => 'و',
        'ئ' => 'ی',
        '۰'..='۹' => {
            char::from_u32('0' as u32 + (character as u32 - '۰' as u32)).unwrap_or(character)
        }
        '٠'..='٩' => {
            char::from_u32('0' as u32 + (character as u32 - '٠' as u32)).unwrap_or(character)
        }
        _ => character,
    }
}

/// Normalize exactly the legacy Persian/Arabic letter and digit variants,
/// remove diacritics/tatweel/directional marks, and collapse whitespace.
pub fn normalize(text: &str) -> String {
    let mut output = String::with_capacity(text.len());
    for lowered in text.chars().flat_map(char::to_lowercase) {
        if lowered == '\u{200c}' {
            output.push(' ');
            continue;
        }
        let mapped = map_character(lowered);
        if !is_mark(mapped) {
            output.push(mapped);
        }
    }
    output.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn words_from_normalized(normalized: &str) -> Vec<String> {
    let mut words = Vec::new();
    let mut current = String::new();
    for character in normalized.chars() {
        if character.is_alphanumeric() || character == '_' {
            current.push(character);
        } else if !current.is_empty() {
            words.push(std::mem::take(&mut current));
        }
    }
    if !current.is_empty() {
        words.push(current);
    }
    words
}

fn is_stop_word(word: &str) -> bool {
    STOP_WORDS.contains(&word)
}

fn base_words(text: &str) -> Vec<String> {
    words_from_normalized(&normalize(text))
        .into_iter()
        .filter(|word| {
            !is_stop_word(word)
                && (word.chars().count() >= 2
                    || word.chars().all(|character| character.is_numeric()))
        })
        .collect()
}

/// Return content words followed by character trigrams for words of 4+ characters.
pub fn tokens(text: &str) -> Vec<String> {
    let words = base_words(text);
    let mut features = words.clone();
    for word in words {
        let characters: Vec<char> = word.chars().collect();
        if characters.len() >= 4 {
            for window in characters.windows(3) {
                features.push(format!("#{}", window.iter().collect::<String>()));
            }
        }
    }
    features
}

/// Synonym-expand query words without changing their original order.
pub fn query_terms(text: &str) -> Vec<String> {
    let words = base_words(text);
    let mut expanded = words.clone();
    let mut seen: HashSet<String> = words.into_iter().collect();
    for word in expanded.clone() {
        let synonyms: &[&str] = match word.as_str() {
            "امتحان" => &["آزمون"],
            "آزمون" => &["امتحان"],
            "سفر" => &["مسافرت"],
            "مسافرت" => &["سفر"],
            "دکتر" => &["پزشک"],
            "پزشک" => &["دکتر"],
            "نگرانی" => &["اضطراب"],
            "اضطراب" => &["نگرانی", "استرس"],
            "استرس" => &["اضطراب", "نگرانی"],
            "گرافیک" => &["gpu"],
            "gpu" => &["گرافیک"],
            _ => &[],
        };
        for synonym in synonyms {
            if seen.insert((*synonym).to_owned()) {
                expanded.push((*synonym).to_owned());
            }
        }
    }
    expanded
}

/// Expand query synonyms and emit each lexical/trigram feature once in first-seen order.
pub fn query_tokens(text: &str) -> Vec<String> {
    let mut expanded = Vec::new();
    let mut seen = HashSet::new();
    for term in query_terms(text) {
        for feature in tokens(&term) {
            if seen.insert(feature.clone()) {
                expanded.push(feature);
            }
        }
    }
    expanded
}

/// A quote is accepted only when its normalized form is at least three characters
/// and appears literally inside the normalized source message.
pub fn quote_in(quote: &str, source: &str) -> bool {
    let normalized = normalize(quote);
    normalized.chars().count() >= 3 && normalize(source).contains(&normalized)
}

fn is_smalltalk(text: &str) -> bool {
    let compact: String = text
        .to_lowercase()
        .chars()
        .filter(|character| {
            !character.is_whitespace() && !matches!(*character, '.' | '!' | '?' | '؟' | '،' | ',')
        })
        .collect();
    matches!(
        compact.as_str(),
        "سلام"
            | "درود"
            | "هی"
            | "های"
            | "صبحبخیر"
            | "شببخیر"
            | "خوبی"
            | "چطوری"
            | "چهخبر"
            | "ممنون"
            | "مرسی"
            | "مچکر"
            | "باشه"
            | "اوکی"
            | "آره"
            | "اره"
            | "نه"
            | "خب"
            | "خوب"
            | "عالی"
            | "بای"
            | "خداحافظ"
            | "hi"
            | "hello"
            | "hey"
            | "thanks"
            | "thankyou"
            | "ok"
            | "okay"
            | "yes"
            | "yeah"
            | "no"
            | "nope"
            | "bye"
            | "goodmorning"
            | "goodnight"
            | "howareyou"
    )
}

/// Avoid recall for small talk, empty input, and messages without a content word.
pub fn needs_recall(text: &str) -> bool {
    let value = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if value.is_empty() || is_smalltalk(&value) {
        return false;
    }
    let content_words = words_from_normalized(&normalize(&value))
        .into_iter()
        .filter(|word| !is_stop_word(word))
        .count();
    content_words >= 1 && value.chars().count() >= 4
}

/// BM25 scores for tokenized documents keyed by their stable IDs.
pub fn bm25(documents: &HashMap<String, Vec<String>>, query: &[String]) -> HashMap<String, f64> {
    let count = documents.len();
    if count == 0 || query.is_empty() {
        return HashMap::new();
    }
    let average_length =
        (documents.values().map(Vec::len).sum::<usize>() as f64 / count as f64).max(1.0);
    let mut document_frequency: HashMap<&str, usize> = HashMap::new();
    for values in documents.values() {
        let unique: HashSet<&str> = values.iter().map(String::as_str).collect();
        for token in unique {
            *document_frequency.entry(token).or_default() += 1;
        }
    }
    let unique_query: HashSet<&str> = query.iter().map(String::as_str).collect();
    let mut scores = HashMap::new();
    for (fact_id, values) in documents {
        let mut term_frequency: HashMap<&str, usize> = HashMap::new();
        for token in values {
            *term_frequency.entry(token.as_str()).or_default() += 1;
        }
        let length = values.len() as f64;
        let mut score = 0.0;
        for term in &unique_query {
            let frequency = match term_frequency.get(term) {
                Some(frequency) => *frequency as f64,
                None => continue,
            };
            let df = *document_frequency.get(term).unwrap_or(&0) as f64;
            let inverse = (1.0 + (count as f64 - df + 0.5) / (df + 0.5)).ln();
            score += inverse * frequency * (BM25_K1 + 1.0)
                / (frequency + BM25_K1 * (1.0 - BM25_B + BM25_B * length / average_length));
        }
        if score > 0.0 {
            scores.insert(fact_id.clone(), score);
        }
    }
    scores
}

/// Return source indices ranked by lexical relevance, retaining all hits above
/// the configured fraction of the best score.
pub fn rank_texts(texts: &[String], query: &str) -> Vec<usize> {
    rank_texts_with_ratio(texts, query, MIN_BM25_RATIO)
}

/// Rank with an explicit minimum fraction of the best BM25 score.
pub fn rank_texts_with_ratio(texts: &[String], query: &str, min_ratio: f64) -> Vec<usize> {
    if !needs_recall(query) {
        return Vec::new();
    }
    let features = query_tokens(query);
    if features.is_empty() || texts.is_empty() {
        return Vec::new();
    }
    let documents: HashMap<String, Vec<String>> = texts
        .iter()
        .enumerate()
        .map(|(index, text)| (index.to_string(), tokens(text)))
        .collect();
    let scores = bm25(&documents, &features);
    let best = match scores.values().copied().reduce(f64::max) {
        Some(best) => best,
        None => return Vec::new(),
    };
    let threshold = best * min_ratio.clamp(0.0, 1.0);
    let mut ranked: Vec<(usize, f64)> = scores
        .into_iter()
        .filter_map(|(id, score)| {
            (score >= threshold)
                .then(|| id.parse::<usize>().ok().map(|index| (index, score)))
                .flatten()
        })
        .collect();
    ranked.sort_by(|left, right| {
        right
            .1
            .total_cmp(&left.1)
            .then_with(|| left.0.cmp(&right.0))
    });
    ranked.into_iter().map(|(index, _)| index).collect()
}

/// Match the Python repository's conservative normalized substring/Jaccard rule.
pub fn same_thing(left: &str, right: &str) -> bool {
    let left = normalize(left);
    let right = normalize(right);
    if left.is_empty() || right.is_empty() {
        return false;
    }
    if left.contains(&right) || right.contains(&left) {
        return true;
    }
    let left_words: HashSet<String> = words_from_normalized(&left)
        .into_iter()
        .filter(|word| !is_stop_word(word))
        .collect();
    let right_words: HashSet<String> = words_from_normalized(&right)
        .into_iter()
        .filter(|word| !is_stop_word(word))
        .collect();
    if left_words.is_empty() || right_words.is_empty() {
        return false;
    }
    let intersection = left_words.intersection(&right_words).count() as f64;
    let union = left_words.union(&right_words).count() as f64;
    intersection / union >= 0.5
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn python_normalization_and_token_fixture() {
        assert_eq!(
            normalize("ي و ك و ۱۲۳ و نیم‌فاصله"),
            "ی و ک و 123 و نیم فاصله"
        );
        assert_eq!(
            tokens("من فردا آزمون دارم و نگرانم"),
            vec![
                "فردا",
                "آزمون",
                "دارم",
                "نگرانم",
                "#فرد",
                "#ردا",
                "#آزم",
                "#زمو",
                "#مون",
                "#دار",
                "#ارم",
                "#نگر",
                "#گرا",
                "#ران",
                "#انم"
            ]
        );
        assert!(!needs_recall("سلام"));
        assert!(quote_in(
            "اسمم علی است",
            "اسمم علی است و در تهران زندگی می‌کنم"
        ));
        assert!(!quote_in("اسمم رضا است", "اسمم علی است"));
    }

    #[test]
    fn frozen_python_index_fixture_matches() {
        let fixture: serde_json::Value =
            serde_json::from_str(include_str!("../fixtures/memory_task2_parity.json")).unwrap();
        let text_fixture = &fixture["text"];
        let normalization = &text_fixture["normalization"];
        assert_eq!(
            normalize(normalization["input"].as_str().unwrap()),
            normalization["expected"].as_str().unwrap()
        );
        let tokenization = &text_fixture["tokenization"];
        let expected_tokens: Vec<String> =
            serde_json::from_value(tokenization["expected"].clone()).unwrap();
        assert_eq!(
            tokens(tokenization["input"].as_str().unwrap()),
            expected_tokens
        );
        let query = &text_fixture["query_expansion"];
        let expected_terms: Vec<String> = serde_json::from_value(query["terms"].clone()).unwrap();
        let expected_query_tokens: Vec<String> =
            serde_json::from_value(query["tokens"].clone()).unwrap();
        assert_eq!(
            query_terms(query["input"].as_str().unwrap()),
            expected_terms
        );
        assert_eq!(
            query_tokens(query["input"].as_str().unwrap()),
            expected_query_tokens
        );
        for case in text_fixture["smalltalk"].as_array().unwrap() {
            assert_eq!(
                needs_recall(case["input"].as_str().unwrap()),
                case["expected"].as_bool().unwrap()
            );
        }
        for case in text_fixture["quote_validation"].as_array().unwrap() {
            assert_eq!(
                quote_in(
                    case["quote"].as_str().unwrap(),
                    case["source"].as_str().unwrap()
                ),
                case["expected"].as_bool().unwrap()
            );
        }
    }
}
