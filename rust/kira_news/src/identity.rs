//! Conservative story identity and publisher-independence rules.
use crate::store::{canonical_url, published_epoch};
use std::collections::BTreeSet;

const STOP: &[&str] = &["از","با","به","در","را","و","یا","برای","که","این","آن","یک","شد","شده","می","کند","کرد","کرده","است","هست","های","خبر","اخبار","فوری","امروز","جدید","گزارش","آخرین","breaking","news","today","latest","update","updates","report","reports","the","a","an","and","or","of","to","in","on","for","with","is","are","was","were","by","as","at","from"];

fn normalized_char(c: char) -> Option<char> {
    match c {
        'ك' => Some('ک'), 'ي'|'ى' => Some('ی'),
        '۰'..='۹' => char::from_u32('0' as u32 + c as u32 - '۰' as u32),
        '٠'..='٩' => char::from_u32('0' as u32 + c as u32 - '٠' as u32),
        '\u{064B}'..='\u{065F}'|'\u{0670}'|'\u{0640}' => None,
        _ if c.is_alphanumeric() => Some(c.to_lowercase().next().unwrap_or(c)),
        _ => Some(' '),
    }
}

pub fn normalize_story_title(value: &str) -> String {
    value.chars().filter_map(normalized_char).collect::<String>().split_whitespace()
        .filter(|word| !STOP.contains(word)).collect::<Vec<_>>().join(" ")
}

fn tokens(value: &str) -> BTreeSet<String> {
    normalize_story_title(value).split_whitespace()
        .filter(|word| word.chars().count() >= 2).map(str::to_owned).collect()
}

/// Categories may share a story identity only when equal or within the same gaming editorial family.
pub fn compatible_categories(left: &str, right: &str) -> bool {
    left == right || (left.starts_with("gaming_") && right.starts_with("gaming_"))
}

/// Exact canonical URL always matches. Fuzzy title matching requires strong token overlap,
/// an identifying token and publication times within 36 hours.
pub fn same_story(lt: &str, lu: &str, lp: &str, rt: &str, ru: &str, rp: &str) -> bool {
    let (lu, _) = canonical_url(lu);
    let (ru, _) = canonical_url(ru);
    if !lu.is_empty() && lu == ru { return true; }
    let left = tokens(lt);
    let right = tokens(rt);
    if left.is_empty() || right.is_empty() { return false; }
    let common = left.intersection(&right).count();
    let union = left.union(&right).count();
    let anchors = left.intersection(&right).filter(|token| token.chars().count() >= 4).count();
    let left_numbers: BTreeSet<String> = left.iter().filter(|token| token.chars().all(|c| c.is_ascii_digit())).cloned().collect();
    let right_numbers: BTreeSet<String> = right.iter().filter(|token| token.chars().all(|c| c.is_ascii_digit())).cloned().collect();
    if !left_numbers.is_empty() && !right_numbers.is_empty() && left_numbers != right_numbers {
        return false;
    }
    if common < 3 || anchors < 2 || (common as f64 / union as f64) < 0.85 { return false; }
    match (published_epoch(lp), published_epoch(rp)) {
        (Some(a), Some(b)) => (a-b).abs() <= 36.0*3600.0,
        _ => normalize_story_title(lt) == normalize_story_title(rt),
    }
}

/// Resolve Google News wrappers to their publisher label, not news.google.com.
pub fn publisher_key(label: &str, url: &str) -> String {
    let label = label.trim();
    let label = if label.to_ascii_lowercase().ends_with(" (google news)") {
        &label[..label.len() - " (Google News)".len()]
    } else {
        label
    };
    let normalized_label = normalize_story_title(label);
    // Multiple accounts/subreddits on one platform are not independent publishers.
    if normalized_label.starts_with("reddit ") { return "platform:reddit".into(); }
    if normalized_label.starts_with("x ") { return "platform:x".into(); }
    if !normalized_label.is_empty() {
        return format!("publisher:{normalized_label}");
    }
    let (_, host) = canonical_url(url);
    // Without a publisher label, use the complete host conservatively. Guessing an
    // eTLD+1 without a public-suffix database merges unrelated multi-tenant hosts
    // (for example, publisher.co.in and another.co.in) into one false publisher.
    let host = host.trim_start_matches("www.");
    if host.is_empty() { String::new() } else { format!("host:{host}") }
}

pub fn independent_publisher_count<'a>(sources: impl IntoIterator<Item=(&'a str,&'a str)>) -> usize {
    sources.into_iter().map(|(label,url)| publisher_key(label,url))
        .filter(|key| !key.is_empty()).collect::<BTreeSet<_>>().len()
}

#[cfg(test)]
mod tests {
    use super::{compatible_categories, independent_publisher_count, normalize_story_title, same_story};

    #[test]
    fn folds_persian_arabic_variants() {
        assert_eq!(normalize_story_title("يک خبر، دربارهٔ كیرا!"), normalize_story_title("یک خبر دربارهٔ کیرا"));
    }

    #[test]
    fn canonical_url_variants_match_even_when_titles_differ() {
        assert!(same_story("One title","https://Example.com/story/?utm_source=x#top","",
            "Other title","https://example.com/story",""));
    }

    #[test]
    fn title_variants_match_only_with_close_dates() {
        assert!(same_story("OpenAI launches a major new model today","https://a.example/1","2026-12-15T10:00:00Z",
            "OpenAI launches major new model today!","https://b.example/2","2026-12-15T11:00:00Z"));
        assert!(!same_story("OpenAI launches a major new model today","https://a.example/1","2026-12-15T10:00:00Z",
            "OpenAI launches a major new model today","https://b.example/2","2026-12-18T10:00:00Z"));
    }

    #[test]
    fn unrelated_generic_or_weakly_overlapping_headlines_do_not_match() {
        assert!(!same_story("Government announces new policy for energy market","https://a.example/1","2026-12-15T10:00:00Z",
            "Government announces new policy for education system","https://b.example/2","2026-12-15T10:30:00Z"));
        assert!(!same_story("Breaking news today","https://a.example/1","2026-12-15T10:00:00Z",
            "Breaking news today","https://b.example/2","2026-12-15T10:10:00Z"));
    }

    #[test]
    fn categories_only_share_identity_inside_the_same_editorial_family() {
        assert!(compatible_categories("gaming_news", "gaming_report"));
        assert!(compatible_categories("economy", "economy"));
        assert!(!compatible_categories("economy", "health"));
        assert!(!compatible_categories("gaming_news", "economy"));
    }

    #[test]
    fn google_news_suffix_matching_is_case_insensitive() {
        assert_eq!(
            independent_publisher_count([
                ("Reuters (Google News)", "https://news.google.com/rss/1"),
                ("reuters (google news)", "https://news.google.com/rss/2"),
                ("Reuters", "https://www.reuters.com/story"),
            ]),
            1
        );
    }

    #[test]
    fn unknown_publishers_use_full_host_without_false_suffix_collisions() {
        assert_eq!(independent_publisher_count([
            ("", "https://publisher.co.in/story"),
            ("", "https://another.co.in/story"),
            ("", "https://www.publisher.co.in/other"),
        ]), 2);
    }

    #[test]
    fn google_news_mirrors_do_not_inflate_publishers() {
        assert_eq!(independent_publisher_count([
            ("Reuters (Google News)","https://news.google.com/rss/1"),
            ("Reuters (Google News)","https://news.google.com/rss/2"),
            ("Reuters","https://www.reuters.com/story")
        ]), 1);
        assert_eq!(independent_publisher_count([
            ("Reuters","https://reuters.com/a"),("AP","https://apnews.com/b"),("Mirror","https://mirror.co.uk/c")
        ]), 3);
        assert_eq!(independent_publisher_count([
            ("Reddit Games","https://reddit.com/r/games/a"),
            ("Reddit PCGaming","https://reddit.com/r/pcgaming/b"),
            ("X @Wario64","https://x.com/Wario64/status/1"),
            ("X @tomwarren","https://x.com/tomwarren/status/2")
        ]), 2);
    }
}
