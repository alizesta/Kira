//! Deterministic user-state and explicit-feedback classification.
//!
//! This module accepts raw text but owns no character state. Its typed output is
//! consumed by the Rust emotional engine; Python never classifies emotional input.
use crate::events::{FeedbackCategory, UserSignal};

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
    if ["بدون", "نه", "بی", "not", "never", "no", "don't", "dont", "doesn't", "isn't", "aren't"]
        .iter()
        .any(|marker| before.ends_with(marker))
    {
        return true;
    }
    let after_end = text.len().min(end.saturating_add(32));
    let after = text[end..after_end].trim_start();
    if [
        "نیستم", "نیستی", "نیست", "نیستیم", "ندارم", "نداره", "نداریم",
        "نکن", "نباش", "نمی شم", "نمی شه", "not ", "never ", "no longer",
        "isn't", "aren't", "don't", "doesn't",
    ]
    .iter()
    .any(|marker| after.starts_with(marker))
    {
        return true;
    }
    // Persian negation prefix is the "نمی" verb construction; do not
    // interpret every word preceded by the letter "ن" as negated.
    text[..start].ends_with("نمی")
}

fn is_ascii_word_char(ch: Option<char>) -> bool {
    ch.is_some_and(|c| c.is_ascii_alphanumeric() || c == '_')
}

fn phrase_has_word_boundaries(text: &str, phrase: &str, start: usize, end: usize) -> bool {
    // Apply word-boundary checks to English/ASCII word tokens only. Persian
    // phrases rely on whitespace matching and their existing negation logic.
    if phrase.chars().any(|c| c.is_ascii_alphanumeric() || c == '_') {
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

    add(UserSignal::Down, any_phrase(&text, &[
        "خسته ام", "خسته م", "ناراحتم", "ناراحت ام", "دلم گرفته", "حالم بده",
        "حالم خوب نیست", "افسرده", "تنها ام", "تنها م", "گریه", "دپرس",
        "بی حوصله ام", "داغونم", "دیگه بریدم", "طاقتم تموم شده",
        "هیچ امیدی ندارم", "نمی تونم ادامه بدم", "از پسش برنمیام",
        "دلم می خواد غیبم بزنه", "i'm tired", "im tired", "i'm sad", "im sad",
        "lonely", "depressed", "feel down", "feeling down", "exhausted",
    ]));
    add(UserSignal::Stressed, any_phrase(&text, &[
        "استرس", "نگرانم", "نگران ام", "اضطراب", "می ترسم", "میترسم",
        "فردا امتحان", "فردا مصاحبه", "stressed", "anxious", "worried",
        "nervous", "زیر فشارم", "زیر فشار هستم", "نگرانی ولم نمی کنه",
        "دارم از نگرانی می میرم",
    ]));
    add(UserSignal::Hostile, any_phrase(&text, &[
        "بی شعور", "احمق", "خنگ", "مزخرف", "بی مصرف", "به درد نخور",
        "ازت متنفرم", "خفه شو", "گمشو", "useless", "stupid", "dumb",
        "trash", "annoying", "shut up",
    ]));
    add(UserSignal::Frustrated, any_phrase(&text, &[
        "عصبی ام", "عصبی م", "عصبانی ام", "عصبانی م", "کلافه", "حرصم",
        "angry", "mad", "pissed", "frustrated",
    ]));
    add(UserSignal::Praise, any_phrase(&text, &[
        "دمت گرم", "آفرین", "بی نظیری", "باهوشی", "خوشگلی", "نازی",
        "ناز هستی", "حرف نداری", "amazing", "smart", "awesome", "beautiful",
        "great", "good job",
    ]));
    add(UserSignal::Flirt, any_phrase(&text, &[
        "عشقم", "جیگر", "قربونت", "دوستت دارم", "بوس", "ماچ",
        "دلم برات تنگ", "love you", "miss you", "babe",
    ]));
    add(UserSignal::Thanks, any_phrase(&text, &[
        "مرسی", "ممنون", "تشکر", "دستت درد نکنه", "thanks", "thank you",
    ]));
    add(UserSignal::Excited, any_phrase(&text, &[
        "هورا", "بالاخره شد", "بالاخره تموم", "بالاخره رسید", "قبول شدم",
        "برنده شدم", "یاهو", "yay", "finally",
    ]));
    add(UserSignal::Joke, any_phrase(&text, &[
        "😂", "🤣", "هاها", "ههه", "هه هه", "lol", "lmao",
    ]));
    add(UserSignal::Apology, any_phrase(&text, &[
        "ببخشید", "ببخشین", "معذرت", "شرمنده", "sorry",
    ]));
    add(UserSignal::Goodbye, any_phrase(&text, &[
        "شب بخیر", "خداحافظ", "bye", "good night", "برم بخوابم",
    ]));
    add(UserSignal::Jealous, pair(
        &text,
        &["chatgpt", "چت جی پی تی", "جمینای", "gemini", "alexa", "siri", "الکسا", "سیری", "دختر دیگه", "دوست دختر"],
        &["بهتر", "قشنگ", "خوشگل", "ناز", "دوست دارم", "عاشق"],
    ) || pair(
        &text,
        &["بهتر", "قشنگ", "خوشگل", "ناز"],
        &["chatgpt", "جمینای", "gemini", "alexa", "siri", "دختر دیگه"],
    ));
    add(UserSignal::Bored, any_phrase(&text, &[
        "حوصله ام سر", "حوصلم سر", "کسل ام", "کسل م", "خسته کننده",
        "i'm bored", "im bored", "so boring",
    ]));
    add(UserSignal::Achievement, any_phrase(&text, &[
        "تمومش کردم", "بالاخره تمومش", "بالاخره تموم شد", "موفق شدم",
        "پیروز شدم", "رکورد", "باس رو زدم", "باس را زدم", "i won",
        "finally won", "beat the", "finished", "did it", "made it",
        "high score", "new record",
    ]));
    add(UserSignal::Hurt, any_phrase(&text, &[
        "ازت ناراحتم", "ازت دلخورم", "ازت دلگیرم", "دلخورم", "دلگیرم",
        "دلم ازت گرفت", "دلم ازت شکست", "منو نمی فهمی", "منو درک نمی کنی",
        "i'm upset with you", "im upset with you", "i'm hurt by you",
        "i'm disappointed in you", "you hurt me",
    ]));
    add(UserSignal::Gaming, any_phrase(&text, &[
        "می خوام بازی", "میخوام بازی", "بریم بازی", "بیا بازی", "بیایم بازی",
        "داریم بازی", "دارم بازی", "بازی رو شروع", "بازی را شروع",
        "let's play", "lets play", "let's game", "lets game",
        "going to play", "about to play",
    ]));
    found
}

pub fn classify_feedback(value: &str) -> Option<FeedbackCategory> {
    let text = normalize(value);
    if any_phrase(&text, &[
        "شوخی نکن", "این شوخی رو دوست ندارم", "این شوخی را دوست ندارم",
        "زیادی شوخی", "مسخره نکن", "کل کل نکن", "stop joking", "don't joke",
    ]) {
        return Some(FeedbackCategory::DislikedTeasing);
    }
    if any_phrase(&text, &[
        "این شوخی خوب", "این شوخی باحال", "خوب کل کل کردی", "همین طوری باش",
        "همینطوری باش", "این لحن رو دوست دارم", "این لحن را دوست دارم",
        "همین لحن رو دوست دارم", "good joke", "keep that playful tone",
    ]) {
        return Some(FeedbackCategory::LikedTeasing);
    }
    if any_phrase(&text, &[
        "خوب درکم کردی", "ممنون که گوش دادی", "خوب حمایتم کردی",
        "کمکم کردی و درکم", "that helped", "thanks for understanding",
    ]) {
        return Some(FeedbackCategory::LikedSupport);
    }
    if any_phrase(&text, &[
        "زیادی رسمی", "اینقدر رسمی نباش", "خشک جواب نده",
        "مثل ربات جواب نده", "too formal", "don't sound so formal",
    ]) {
        return Some(FeedbackCategory::DislikedFormality);
    }
    if any_phrase(&text, &[
        "سوالت خوب", "سوالات خوب", "سوالت جالب", "خوب پرسیدی",
        "خوشم میاد سوال می پرسی", "good question",
    ]) {
        return Some(FeedbackCategory::LikedCuriosity);
    }
    if any_phrase(&text, &[
        "اشتباه گفتی", "این جواب غلطه", "این اطلاعات غلطه", "دوباره اشتباه",
        "اطلاعاتت درست نیست", "that's incorrect", "you got that wrong",
    ]) {
        return Some(FeedbackCategory::AccuracyCorrection);
    }
    None
}
