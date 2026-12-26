//! Deterministic user-state and explicit-feedback classification.
//!
//! This module accepts raw text but owns no character state. Its typed output is
//! consumed by the Rust emotional engine; Python never classifies emotional input.
use crate::events::{FeedbackCategory, UserSignal};

/// Classify weak reply-text emotion hints from the validated, data-driven emotion library.
/// Iteration order is significant: equal hit counts and priorities retain the first emotion.
pub fn classify_reply_emotion(
    value: &str,
    emotions: &serde_json::Value,
    config: &serde_json::Value,
) -> Option<(String, i64)> {
    let text = value.to_lowercase();
    let entries = emotions.as_array()?;
    let mut best: Option<(String, usize, i64)> = None;

    for entry in entries {
        let id = entry.get("id").and_then(serde_json::Value::as_str)?;
        if id == "neutral" {
            continue;
        }
        let priority = entry
            .get("priority")
            .and_then(serde_json::Value::as_i64)
            .unwrap_or(crate::policy::DEFAULT_EMOTION_PRIORITY);
        let keywords = entry.get("keywords").and_then(serde_json::Value::as_array);
        let hits = keywords.map_or(0, |items| {
            items
                .iter()
                .filter(|item| {
                    item.as_str().is_some_and(|keyword| {
                        !keyword.is_empty()
                            && contains_reply_keyword(&text, &keyword.to_lowercase())
                    })
                })
                .count()
        });
        if hits == 0 {
            continue;
        }
        let replace = best.as_ref().is_none_or(|(_, best_hits, best_priority)| {
            hits > *best_hits || (hits == *best_hits && priority > *best_priority)
        });
        if replace {
            best = Some((id.to_owned(), hits, priority));
        }
    }

    let (id, hits, _) = best?;
    let integer = |key: &str, default: i64| match config.get(key) {
        Some(serde_json::Value::Number(number)) => number
            .as_i64()
            .or_else(|| number.as_f64().map(|value| value.trunc() as i64))
            .unwrap_or(default),
        Some(serde_json::Value::String(value)) => value
            .parse::<i64>()
            .or_else(|_| value.parse::<f64>().map(|number| number.trunc() as i64))
            .unwrap_or(default),
        Some(serde_json::Value::Bool(value)) => {
            if *value {
                1
            } else {
                0
            }
        }
        _ => default,
    };
    let min_hits = integer("min_hits", crate::policy::CLASSIFIER_MIN_KEYWORD_HITS);
    if (hits as i64) < min_hits {
        return None;
    }
    let base = integer("base", crate::policy::CLASSIFIER_KEYWORD_BASE_SCORE);
    let per_hit = integer("per_hit", crate::policy::CLASSIFIER_KEYWORD_PER_HIT_SCORE);
    let maximum = integer("max", crate::policy::CLASSIFIER_KEYWORD_MAX_SCORE);
    let scaled = per_hit.saturating_mul((hits.saturating_sub(1)) as i64);
    Some((id, maximum.min(base.saturating_add(scaled))))
}

fn normalize(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for ch in value.chars() {
        match ch {
            '\u{200c}' | '\u{200d}' | '\u{0640}' => out.push(' '),
            'ي' | 'ى' => out.push('ی'),
            'ك' => out.push('ک'),
            'ۀ' => out.push('ه'),
            '\u{064B}'..='\u{065F}' | '\u{0670}' => {}
            _ => out.extend(ch.to_lowercase()),
        }
    }
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn clause_start(text: &str, start: usize) -> usize {
    let prefix = &text[..start];
    let punctuation = prefix
        .char_indices()
        .filter(|(_, ch)| matches!(ch, '.' | ',' | '!' | '?' | '؟' | '،' | ';' | ':' | '\n'))
        .map(|(index, ch)| index + ch.len_utf8())
        .max()
        .unwrap_or(0);
    let mut boundary = punctuation;
    for marker in [" ولی ", " اما ", " but "] {
        if let Some(index) = prefix.rfind(marker) {
            boundary = boundary.max(index + marker.len());
        }
    }
    boundary
}

fn negated(text: &str, start: usize, end: usize) -> bool {
    let clause = clause_start(text, start);
    let before = text[clause..start].trim_end();
    if [
        "بدون", "نه", "بی", "not", "never", "no", "don't", "dont", "doesn't", "isn't", "aren't",
    ]
    .iter()
    .any(|marker| {
        // Whole word only: "خونه" or "domino" must not read as a negation.
        before
            .strip_suffix(marker)
            .is_some_and(|head| head.chars().next_back().is_none_or(|c| !c.is_alphanumeric()))
    }) {
        return true;
    }
    // Count Unicode scalar values rather than bytes so the look-ahead end
    // always lands on a valid UTF-8 character boundary.
    let after = text[end..].chars().take(32).collect::<String>();
    let after = after.trim_start();
    if [
        "نیستم",
        "نیستی",
        "نیست",
        "نیستیم",
        "ندارم",
        "نداره",
        "نداریم",
        "نکن",
        "نباش",
        "نمی شم",
        "نمی شه",
        "not ",
        "never ",
        "no longer",
        "isn't",
        "aren't",
        "don't",
        "doesn't",
    ]
    .iter()
    .any(|marker| after.starts_with(marker))
    {
        return true;
    }
    // Persian negation is the "نمی" verb prefix, not any preceding word
    // whose final character happens to be "ن".
    text[..start].trim_end().ends_with("نمی")
}

fn is_ascii_word_char(ch: Option<char>) -> bool {
    ch.is_some_and(|c| c.is_ascii_alphanumeric() || c == '_')
}

fn contains_reply_keyword(text: &str, keyword: &str) -> bool {
    if keyword.is_empty() {
        return false;
    }
    let first_is_ascii_word = keyword
        .chars()
        .next()
        .is_some_and(|ch| ch.is_ascii_alphanumeric() || ch == '_');
    let last_is_ascii_word = keyword
        .chars()
        .next_back()
        .is_some_and(|ch| ch.is_ascii_alphanumeric() || ch == '_');
    let mut offset = 0;
    while offset <= text.len() {
        let Some(relative) = text[offset..].find(keyword) else {
            return false;
        };
        let start = offset + relative;
        let end = start + keyword.len();
        let left_ok =
            !first_is_ascii_word || !is_ascii_word_char(text[..start].chars().next_back());
        let right_ok = !last_is_ascii_word || !is_ascii_word_char(text[end..].chars().next());
        if left_ok && right_ok {
            return true;
        }
        offset = end;
    }
    false
}

fn phrase_has_word_boundaries(text: &str, phrase: &str, start: usize, end: usize) -> bool {
    // "اتوبوس" is a bus, not a kiss.
    if matches!(phrase, "بوس" | "ماچ")
        && text[..start].chars().next_back().is_some_and(char::is_alphabetic)
    {
        return false;
    }
    // Apply word boundaries to ASCII words only; Persian phrase matching keeps
    // its whitespace-based behavior and existing negation handling.
    if phrase
        .chars()
        .any(|c| c.is_ascii_alphanumeric() || c == '_')
    {
        let first = phrase.chars().next();
        let last = phrase.chars().next_back();
        if first.is_some_and(|c| c.is_ascii_alphanumeric() || c == '_')
            && is_ascii_word_char(text[..start].chars().next_back())
        {
            return false;
        }
        if last.is_some_and(|c| c.is_ascii_alphanumeric() || c == '_')
            && is_ascii_word_char(text[end..].chars().next())
        {
            return false;
        }
    }
    true
}

fn contains_phrase(text: &str, phrase: &str) -> bool {
    if phrase.is_empty() {
        return false;
    }
    let mut offset = 0;
    while offset <= text.len() {
        let Some(relative) = text[offset..].find(phrase) else {
            return false;
        };
        let start = offset + relative;
        let end = start + phrase.len();
        if phrase_has_word_boundaries(text, phrase, start, end) && !negated(text, start, end) {
            return true;
        }
        offset = end;
    }
    false
}

fn any_phrase(text: &str, phrases: &[&str]) -> bool {
    phrases.iter().any(|phrase| contains_phrase(text, phrase))
}

fn pair(text: &str, left: &[&str], right: &[&str]) -> bool {
    any_phrase(text, left) && any_phrase(text, right)
}

pub fn classify_user_message(value: &str) -> Vec<UserSignal> {
    let text = normalize(value);
    if text.is_empty() {
        return Vec::new();
    }
    let mut found = Vec::new();
    let mut add = |signal, matched| {
        if matched && !found.contains(&signal) {
            found.push(signal);
        }
    };

    add(
        UserSignal::Down,
        any_phrase(
            &text,
            &[
                "خسته ام",
                "خسته م",
                "خستم",
                "ناراحتم",
                "ناراحت ام",
                "دلم گرفته",
                "حالم بده",
                "حالم خوب نیست",
                "افسرده",
                "تنها ام",
                "تنها م",
                "گریه",
                "دپرس",
                "بی حوصله ام",
                "داغونم",
                "دیگه بریدم",
                "طاقتم تموم شده",
                "هیچ امیدی ندارم",
                "نمی تونم ادامه بدم",
                "از پسش برنمیام",
                "دلم می خواد غیبم بزنه",
                "i'm tired",
                "im tired",
                "i'm sad",
                "im sad",
                "lonely",
                "depressed",
                "feel down",
                "feeling down",
                "exhausted",
            ],
        ),
    );
    add(
        UserSignal::Stressed,
        any_phrase(
            &text,
            &[
                "استرس",
                "نگرانم",
                "نگران ام",
                "اضطراب",
                "می ترسم",
                "میترسم",
                "فردا امتحان",
                "فردا مصاحبه",
                "stressed",
                "anxious",
                "worried",
                "nervous",
                "زیر فشارم",
                "زیر فشار هستم",
                "نگرانی ولم نمی کنه",
                "دارم از نگرانی می میرم",
            ],
        ),
    );
    add(
        UserSignal::Hostile,
        any_phrase(
            &text,
            &[
                "بی شعور",
                "احمق",
                "خنگ",
                "مزخرف",
                "بی مصرف",
                "به درد نخور",
                "ازت متنفرم",
                "خفه شو",
                "گمشو",
                "useless",
                "stupid",
                "dumb",
                "trash",
                "annoying",
                "shut up",
            ],
        ),
    );
    add(
        UserSignal::Frustrated,
        any_phrase(
            &text,
            &[
                "عصبی ام",
                "عصبی م",
                "عصبانی ام",
                "عصبانی م",
                "کلافه",
                "حرصم",
                "angry",
                "mad",
                "pissed",
                "frustrated",
            ],
        ),
    );
    add(
        UserSignal::Praise,
        any_phrase(
            &text,
            &[
                "دمت گرم",
                "آفرین",
                "بی نظیری",
                "باهوشی",
                "خوشگلی",
                "نازی",
                "ناز هستی",
                "حرف نداری",
                "amazing",
                "smart",
                "awesome",
                "beautiful",
                "great",
                "good job",
            ],
        ),
    );
    add(
        UserSignal::Flirt,
        any_phrase(
            &text,
            &[
                "عشقم",
                "جیگر",
                "قربونت",
                "دوستت دارم",
                "بوس",
                "ماچ",
                "دلم برات تنگ",
                "love you",
                "miss you",
                "babe",
            ],
        ),
    );
    add(
        UserSignal::Thanks,
        any_phrase(
            &text,
            &[
                "مرسی",
                "ممنون",
                "تشکر",
                "دستت درد نکنه",
                "thanks",
                "thank you",
            ],
        ),
    );
    add(
        UserSignal::Excited,
        any_phrase(
            &text,
            &[
                "هورا",
                "بالاخره شد",
                "بالاخره تموم",
                "بالاخره رسید",
                "قبول شدم",
                "برنده شدم",
                "یاهو",
                "yay",
                "finally",
            ],
        ),
    );
    add(
        UserSignal::Joke,
        any_phrase(&text, &["😂", "🤣", "هاها", "ههه", "هه هه", "lol", "lmao"]),
    );
    add(
        UserSignal::Apology,
        any_phrase(&text, &["ببخشید", "ببخشین", "معذرت", "شرمنده", "sorry"]),
    );
    add(
        UserSignal::Goodbye,
        any_phrase(
            &text,
            &["شب بخیر", "خداحافظ", "bye", "good night", "برم بخوابم"],
        ),
    );
    add(
        UserSignal::Jealous,
        pair(
            &text,
            &[
                "chatgpt",
                "چت جی پی تی",
                "جمینای",
                "gemini",
                "alexa",
                "siri",
                "الکسا",
                "سیری",
                "دختر دیگه",
                "دوست دختر",
            ],
            &["بهتر", "قشنگ", "خوشگل", "ناز", "دوست دارم", "عاشق"],
        ) || pair(
            &text,
            &["بهتر", "قشنگ", "خوشگل", "ناز"],
            &["chatgpt", "جمینای", "gemini", "alexa", "siri", "دختر دیگه"],
        ),
    );
    add(
        UserSignal::Bored,
        any_phrase(
            &text,
            &[
                "حوصله ام سر",
                "حوصلم سر",
                "کسل ام",
                "کسل م",
                "خسته کننده",
                "i'm bored",
                "im bored",
                "so boring",
            ],
        ),
    );
    add(
        UserSignal::Achievement,
        any_phrase(
            &text,
            &[
                "تمومش کردم",
                "بالاخره تمومش",
                "بالاخره تموم شد",
                "موفق شدم",
                "پیروز شدم",
                "رکورد",
                "باس رو زدم",
                "باس را زدم",
                "i won",
                "finally won",
                "beat the",
                "finished",
                "did it",
                "made it",
                "high score",
                "new record",
            ],
        ),
    );
    add(
        UserSignal::Hurt,
        any_phrase(
            &text,
            &[
                "ازت ناراحتم",
                "ازت دلخورم",
                "ازت دلگیرم",
                "دلخورم",
                "دلگیرم",
                "دلم ازت گرفت",
                "دلم ازت شکست",
                "منو نمی فهمی",
                "منو درک نمی کنی",
                "i'm upset with you",
                "im upset with you",
                "i'm hurt by you",
                "i'm disappointed in you",
                "you hurt me",
            ],
        ),
    );
    add(
        UserSignal::Gaming,
        any_phrase(
            &text,
            &[
                "می خوام بازی",
                "میخوام بازی",
                "بریم بازی",
                "بیا بازی",
                "بیایم بازی",
                "داریم بازی",
                "دارم بازی",
                "بازی رو شروع",
                "بازی را شروع",
                "let's play",
                "lets play",
                "let's game",
                "lets game",
                "going to play",
                "about to play",
            ],
        ),
    );
    found
}

pub fn classify_feedback(value: &str) -> Option<FeedbackCategory> {
    let text = normalize(value);
    if any_phrase(
        &text,
        &[
            "شوخی نکن",
            "این شوخی رو دوست ندارم",
            "این شوخی را دوست ندارم",
            "زیادی شوخی",
            "مسخره نکن",
            "کل کل نکن",
            "stop joking",
            "don't joke",
        ],
    ) {
        return Some(FeedbackCategory::DislikedTeasing);
    }
    if any_phrase(
        &text,
        &[
            "این شوخی خوب",
            "این شوخی باحال",
            "خوب کل کل کردی",
            "همین طوری باش",
            "همینطوری باش",
            "این لحن رو دوست دارم",
            "این لحن را دوست دارم",
            "همین لحن رو دوست دارم",
            "good joke",
            "keep that playful tone",
        ],
    ) {
        return Some(FeedbackCategory::LikedTeasing);
    }
    if any_phrase(
        &text,
        &[
            "خوب درکم کردی",
            "ممنون که گوش دادی",
            "خوب حمایتم کردی",
            "کمکم کردی و درکم",
            "that helped",
            "thanks for understanding",
        ],
    ) {
        return Some(FeedbackCategory::LikedSupport);
    }
    if any_phrase(
        &text,
        &[
            "زیادی رسمی",
            "اینقدر رسمی نباش",
            "خشک جواب نده",
            "مثل ربات جواب نده",
            "too formal",
            "don't sound so formal",
        ],
    ) {
        return Some(FeedbackCategory::DislikedFormality);
    }
    if any_phrase(
        &text,
        &[
            "سوالت خوب",
            "سوالات خوب",
            "سوالت جالب",
            "خوب پرسیدی",
            "خوشم میاد سوال می پرسی",
            "good question",
        ],
    ) {
        return Some(FeedbackCategory::LikedCuriosity);
    }
    if any_phrase(
        &text,
        &[
            "اشتباه گفتی",
            "این جواب غلطه",
            "این اطلاعات غلطه",
            "دوباره اشتباه",
            "اطلاعاتت درست نیست",
            "that's incorrect",
            "you got that wrong",
        ],
    ) {
        return Some(FeedbackCategory::AccuracyCorrection);
    }
    None
}

#[cfg(test)]
mod reply_tests {
    use super::*;

    #[test]
    fn reply_keyword_fallback_uses_hit_count_and_priority() {
        let emotions = serde_json::json!([
            {"id":"happy","priority":10,"keywords":["great","nice"]},
            {"id":"excited","priority":20,"keywords":["great","awesome"]}
        ]);
        let config = serde_json::json!({"min_hits":1,"base":30,"per_hit":8,"max":55});
        assert_eq!(
            classify_reply_emotion("great awesome", &emotions, &config),
            Some(("excited".to_owned(), 38))
        );
    }

    #[test]
    fn reply_keyword_fallback_preserves_first_entry_on_full_tie() {
        let emotions = serde_json::json!([
            {"id":"first","priority":20,"keywords":["hello"]},
            {"id":"second","priority":20,"keywords":["hello"]}
        ]);
        assert_eq!(
            classify_reply_emotion("hello", &emotions, &serde_json::Value::Null),
            Some(("first".to_owned(), 30))
        );
    }

    #[test]
    fn reply_keyword_fallback_matches_integer_coercion_for_numeric_config() {
        let emotions = serde_json::json!([{"id":"happy","priority":1,"keywords":["great","nice"]}]);
        let config = serde_json::json!({"base":31.9,"per_hit":"7","max":54.8});
        assert_eq!(
            classify_reply_emotion("great nice", &emotions, &config),
            Some(("happy".to_owned(), 38))
        );
    }

    #[test]
    fn reply_keyword_fallback_respects_minimum_hits_and_skips_neutral() {
        let emotions = serde_json::json!([
            {"id":"neutral","priority":100,"keywords":["hello"]},
            {"id":"happy","priority":10,"keywords":["hello","great"]}
        ]);
        let config = serde_json::json!({"min_hits":2});
        assert_eq!(classify_reply_emotion("hello", &emotions, &config), None);
        assert_eq!(
            classify_reply_emotion("hello great", &emotions, &config),
            Some(("happy".to_owned(), 38))
        );
    }
    #[test]
    fn english_classifier_phrases_require_ascii_word_boundaries() {
        assert!(classify_user_message("that was trash").contains(&UserSignal::Hostile));
        assert!(!classify_user_message("the trashcan is over there").contains(&UserSignal::Hostile));
        assert!(classify_user_message("this is annoying").contains(&UserSignal::Hostile));
        assert!(!classify_user_message("this is annoyingly slow").contains(&UserSignal::Hostile));
    }

    #[test]
    fn english_classifier_respects_negation_without_substring_false_positives() {
        assert!(!classify_user_message("this is not annoying").contains(&UserSignal::Hostile));
        assert!(classify_user_message("this is annoying").contains(&UserSignal::Hostile));
    }

    #[test]
    fn persian_negation_is_not_inferred_from_an_arbitrary_final_noon() {
        assert!(classify_user_message("من نگرانم").contains(&UserSignal::Stressed));
        assert!(!classify_user_message("من نگران نیستم").contains(&UserSignal::Stressed));
    }

    #[test]
    fn persian_negation_lookahead_never_slices_inside_utf8() {
        assert!(
            classify_user_message("زیر فشارم و نگرانی ولم نمی‌کنه").contains(&UserSignal::Stressed)
        );
    }

    #[test]
    fn reply_english_keywords_require_ascii_word_boundaries() {
        let emotions = serde_json::json!([
            {"id":"happy","priority":10,"keywords":["great","nice"]}
        ]);
        assert_eq!(
            classify_reply_emotion("that was great!", &emotions, &serde_json::Value::Null),
            Some(("happy".to_owned(), 30))
        );
        assert_eq!(
            classify_reply_emotion(
                "the greatness of this result",
                &emotions,
                &serde_json::Value::Null
            ),
            None
        );
        assert_eq!(
            classify_reply_emotion("a nice result", &emotions, &serde_json::Value::Null),
            Some(("happy".to_owned(), 30))
        );
    }
}

#[cfg(test)]
mod boundary_tests {
    use super::*;

    #[test]
    fn words_containing_a_marker_are_not_negations_or_flirting() {
        assert!(classify_user_message("تو خونه گریه کردم").contains(&UserSignal::Down));
        assert!(!classify_user_message("اتوبوس دیر اومد").contains(&UserSignal::Flirt));
        assert!(classify_user_message("بوس").contains(&UserSignal::Flirt));
    }
}
