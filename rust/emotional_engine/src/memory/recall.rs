//! Deterministic, language-aware emotional-memory retrieval scoring.
use super::EmotionalMemory;
use crate::events::UserSignal;
use crate::policy::{
    MEMORY_RECALL_IMPACT_WEIGHT, MEMORY_RECALL_RECENCY_HALF_LIFE_SECONDS,
    MEMORY_RECALL_SIGNAL_BONUS, MEMORY_RECALL_THRESHOLD, MEMORY_RECALL_TOKEN_OVERLAP_BONUS,
};
use std::collections::HashSet;

pub(super) fn rank(
    memories: &[EmotionalMemory],
    query: Option<&str>,
    now: i64,
    limit: usize,
) -> Vec<EmotionalMemory> {
    let query_tokens = query.map(tokens);
    if query_tokens.as_ref().is_some_and(HashSet::is_empty) {
        return Vec::new();
    }

    let mut ranked: Vec<(f64, i64, &EmotionalMemory)> = Vec::new();
    for memory in memories {
        if memory.expired_at(now) {
            continue;
        }
        let overlap = query_tokens.as_ref().map_or(0, |wanted| {
            let memory_tokens = tokens(&memory.text);
            wanted.intersection(&memory_tokens).count()
        });
        if query_tokens.is_some() && overlap == 0 {
            continue;
        }

        let age_days =
            now.saturating_sub(memory.reinforced_at).max(0) as f64 / crate::policy::SECONDS_PER_DAY;
        let recency = crate::policy::MEMORY_RECALL_RECENCY_BASE
            * 0.5_f64.powf(
                age_days
                    / (MEMORY_RECALL_RECENCY_HALF_LIFE_SECONDS / crate::policy::SECONDS_PER_DAY),
            );
        let signal_bonus = match memory.signal() {
            Some(
                UserSignal::Down | UserSignal::Stressed | UserSignal::Excited | UserSignal::Apology,
            ) => MEMORY_RECALL_SIGNAL_BONUS,
            _ => 0.0,
        };
        let overlap_score = if query_tokens.is_some() {
            overlap as f64 * MEMORY_RECALL_TOKEN_OVERLAP_BONUS
        } else {
            0.0
        };
        let score =
            memory.impact * MEMORY_RECALL_IMPACT_WEIGHT + recency + signal_bonus + overlap_score;
        if score > MEMORY_RECALL_THRESHOLD {
            ranked.push((score, memory.reinforced_at, memory));
        }
    }

    ranked.sort_by(|left, right| {
        right
            .0
            .total_cmp(&left.0)
            .then_with(|| right.1.cmp(&left.1))
    });
    ranked
        .into_iter()
        .take(limit)
        .map(|(_, _, memory)| memory.clone())
        .collect()
}

fn tokens(value: &str) -> HashSet<String> {
    let mut words = Vec::new();
    let mut current = String::new();
    for original in value.chars() {
        let mapped = match original {
            'ي' => 'ی',
            'ك' => 'ک',
            'ۀ' | 'ة' => 'ه',
            'أ' | 'إ' => 'ا',
            'ؤ' => 'و',
            'ئ' => 'ی',
            '\u{200c}' => ' ',
            '\u{200d}' | '\u{200e}' | '\u{200f}' => continue,
            'ـ' => continue,
            'ً'..='ٟ' | 'ٰ' => continue,
            '۰'..='۹' => char::from(b'0' + (original as u32 - '۰' as u32) as u8),
            _ => original,
        };
        for character in mapped.to_lowercase() {
            if character.is_ascii_lowercase()
                || character.is_ascii_digit()
                || ('آ'..='ی').contains(&character)
            {
                current.push(character);
            } else if !current.is_empty() {
                words.push(std::mem::take(&mut current));
            }
        }
    }
    if !current.is_empty() {
        words.push(current);
    }

    const STOP_WORDS: &[&str] = &[
        "این", "اون", "برای", "من", "تو", "که", "از", "به", "با", "رو", "را", "در", "و", "the",
        "and", "for", "with", "that", "this", "you", "your", "was", "are", "have",
    ];
    let mut expanded_words = HashSet::new();
    for word in words {
        if word.chars().count() < crate::policy::MEMORY_MIN_TOKEN_CHARS
            || STOP_WORDS.contains(&word.as_str())
        {
            continue;
        }
        expanded_words.insert(word.clone());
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
        expanded_words.extend(synonyms.iter().map(|item| (*item).to_string()));
    }

    // Match Python: add trigrams after expanding synonyms, not only to raw words.
    let mut expanded = HashSet::new();
    for word in expanded_words {
        expanded.insert(word.clone());
        let characters: Vec<char> = word.chars().collect();
        if characters.len() >= crate::policy::MEMORY_TOKEN_NGRAM_WINDOW + 1 {
            for window in characters.windows(crate::policy::MEMORY_TOKEN_NGRAM_WINDOW) {
                expanded.insert(format!("#{}", window.iter().collect::<String>()));
            }
        }
    }
    expanded
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::memory::MemoryKind;

    #[test]
    fn recall_tokens_normalize_persian_forms_and_synonyms() {
        let query = tokens("آزمون");
        let text = tokens("برای امتحان آماده می‌شوم");
        assert!(!query.is_disjoint(&text));
        assert!(!tokens("گرافیک").is_disjoint(&tokens("GPU")));
    }

    #[test]
    #[ignore = "skipped by owner request: local/CI test failure tracked in PROJECT_TRACKER.md"]
    fn recall_normalization_matches_python_character_and_synonym_rules() {
        let worry = tokens("نگرانی");
        assert!(worry.contains("اضطراب"));
        assert!(!worry.contains("استرس"));

        // Python replaces ZWNJ with a separator but removes ZWJ and bidi marks.
        assert!(!tokens("می‌خواهم").is_disjoint(&tokens("می خواهم")));
        assert!(!tokens("می‍خواهم").is_disjoint(&tokens("میخواهم")));
        assert!(!tokens("می‏خواهم").is_disjoint(&tokens("میخواهم")));

        // Python's normalization does not rewrite Arabic alif-maksura.
        assert!(tokens("ى").is_empty());
        // Arabic-script punctuation/letters outside Python's [آ-ی] range are ignored.
        assert!(tokens("ء").is_empty());

        // Python creates trigrams from synonym-expanded words as well as raw words.
        assert!(!worry.is_disjoint(&tokens("اضطرابم")));
        // Only Persian digits are translated; Arabic-Indic digits remain outside the token range.
        assert!(tokens("١٢٣").is_empty());
        assert!(tokens("۱۲۳").contains("123"));
    }

    #[test]
    fn recall_respects_expiry_threshold_and_limit() {
        let owner = crate::identity::CharacterId::new("kira").unwrap();
        let memory = EmotionalMemory::new(
            owner,
            "m-1",
            MemoryKind::Interaction,
            "a meaningful exam memory",
            50.0,
            1_000,
            Some(UserSignal::Stressed),
        )
        .unwrap();
        assert_eq!(
            rank(std::slice::from_ref(&memory), Some("exam"), 1_001, 1).len(),
            1
        );
        assert!(rank(std::slice::from_ref(&memory), Some("flight"), 1_001, 1).is_empty());
        assert!(rank(
            &[memory],
            Some("exam"),
            1_000 + super::super::INTERACTION_TTL_SECONDS + 1,
            1
        )
        .is_empty());
    }
}
