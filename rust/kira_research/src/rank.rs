//! Ranking, de-duplication, freshness and credibility of search results (port of
//! `kira/webintel/rank.py`). Pure local code: no model, no network, no clock.
//!
//! Credibility is an honest HEURISTIC of the kind of site (official / academic / news agency /
//! reference / forum), never a verdict on the truth of a claim. Result age is supplied by the
//! caller (`age_days`), so this module never reads the system date.
use regex::Regex;
use std::collections::{BTreeSet, HashMap};
use std::sync::OnceLock;
use url::Url;

const PRIMARY_SUFFIX: &[&str] = &[
    ".gov",
    ".gov.uk",
    ".gov.au",
    ".gov.ir",
    ".mil",
    ".int",
    ".edu",
    ".ac.uk",
    ".ac.ir",
    ".edu.au",
    ".europa.eu",
];
const PRIMARY_HOSTS: &[&str] = &[
    "who.int",
    "un.org",
    "worldbank.org",
    "imf.org",
    "oecd.org",
    "nih.gov",
    "cdc.gov",
    "nasa.gov",
    "arxiv.org",
    "doi.org",
    "pubmed.ncbi.nlm.nih.gov",
    "ncbi.nlm.nih.gov",
    "nature.com",
    "science.org",
    "sciencedirect.com",
    "springer.com",
    "ieee.org",
    "acm.org",
    "w3.org",
    "ietf.org",
    "rfc-editor.org",
    "iso.org",
    "sec.gov",
    "cbi.ir",
    "tse.ir",
    "majlis.ir",
    "president.ir",
    "iana.org",
];
const PRIMARY_HOSTS_EXTRA: &[&str] = &["python.org", "kernel.org"];
const AGENCY_HOSTS: &[&str] = &[
    "reuters.com",
    "apnews.com",
    "afp.com",
    "bbc.com",
    "bbc.co.uk",
    "dw.com",
    "aljazeera.com",
    "theguardian.com",
    "nytimes.com",
    "washingtonpost.com",
    "wsj.com",
    "ft.com",
    "bloomberg.com",
    "economist.com",
    "npr.org",
    "france24.com",
    "cnn.com",
    "irna.ir",
    "isna.ir",
    "ilna.ir",
    "mehrnews.com",
    "tasnimnews.com",
    "farsnews.ir",
    "euronews.com",
    "techcrunch.com",
    "theverge.com",
    "arstechnica.com",
    "wired.com",
    "zoomit.ir",
    "digiato.com",
];
const REFERENCE_HOSTS: &[&str] = &[
    "wikipedia.org",
    "britannica.com",
    "wikidata.org",
    "fa.wikipedia.org",
    "en.wikipedia.org",
    "stackoverflow.com",
    "stackexchange.com",
    "developer.mozilla.org",
    "github.com",
    "docs.python.org",
    "learn.microsoft.com",
];
const WEAK_HOSTS: &[&str] = &[
    "reddit.com",
    "quora.com",
    "twitter.com",
    "x.com",
    "facebook.com",
    "instagram.com",
    "tiktok.com",
    "pinterest.com",
    "telegram.me",
    "t.me",
    "medium.com",
    "blogspot.com",
    "wordpress.com",
    "tumblr.com",
    "blogfa.com",
    "blogsky.com",
    "persianblog.ir",
    "mihanblog.com",
    "rozblog.com",
    "linkedin.com",
    "youtube.com",
    "youtu.be",
    "aparat.com",
    "answers.com",
    "ask.com",
    "yahoo.com",
    "scribd.com",
    "slideshare.net",
    "pastebin.com",
    "yandex.com",
];
const OFFICIAL_PREFIXES: &[&str] = &[
    "docs",
    "developer",
    "developers",
    "support",
    "help",
    "press",
    "newsroom",
    "investor",
    "ir",
    "status",
];

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Kind {
    Primary,
    Agency,
    Reference,
    Weak,
    Other,
}

fn opinion_rx() -> Option<&'static Regex> {
    static RX: OnceLock<Option<Regex>> = OnceLock::new();
    RX.get_or_init(|| {
        Regex::new(r"(?i)/(?:opinion|opinions|analysis|editorial|blog|blogs|column|columns|comment|views?|یادداشت|تحلیل|نظر|سرمقاله)(?:/|-|$)").ok()
    })
    .as_ref()
}

fn time_rx() -> Option<&'static Regex> {
    static RX: OnceLock<Option<Regex>> = OnceLock::new();
    RX.get_or_init(|| {
        Regex::new(concat!(
            r"(?i)(?:اخبار|خبر|امروز|الان|اکنون|اخیراً?|آخرین|جدیدترین|لحظه|فوری|دیشب|",
            r"هفته\s+(?:گذشته|جاری)|ماه\s+(?:گذشته|جاری)|قیمت|نرخ|دلار|یورو|سکه|طلا|",
            r"بیت\s?کوین|هوا|وضعیت\s+فعلی|نتیجه|رتبه|فعلی|امسال|",
            r"\b(?:news|latest|today|now|current(?:ly)?|recent(?:ly)?|breaking|price|prices|rate|",
            r"weather|score|results?|update[sd]?|this\s+(?:week|month|year)|20(?:2[5-9]|3\d))\b)"
        ))
        .ok()
    })
    .as_ref()
}

pub fn is_time_sensitive(text: &str) -> bool {
    time_rx().is_some_and(|r| r.is_match(text))
}

/// `host_name`: lower-case host without `www.`; empty when the address has none.
pub fn host_name(url: &str) -> String {
    Url::parse(url.trim())
        .ok()
        .and_then(|u| u.host_str().map(str::to_ascii_lowercase))
        .map(|h| h.strip_prefix("www.").unwrap_or(&h).to_owned())
        .unwrap_or_default()
}

/// example.co.uk / news.example.com → a stable key for "same publisher" (not a full public-suffix list).
pub fn registrable(host: &str) -> String {
    let lower = host.to_ascii_lowercase();
    let host = lower.strip_prefix("www.").unwrap_or(&lower);
    let parts: Vec<&str> = host.split('.').collect();
    if parts.len() <= 2 {
        return host.to_owned();
    }
    let n = parts.len();
    if matches!(
        parts[n - 2],
        "co" | "com" | "org" | "net" | "gov" | "edu" | "ac"
    ) && parts[n - 1].len() == 2
    {
        return parts[n - 3..].join(".");
    }
    parts[n - 2..].join(".")
}

fn in_set(set: &[&str], extra: &[&str], host: &str, reg: &str) -> bool {
    set.iter().chain(extra).any(|s| *s == host || *s == reg)
}

/// → (kind, credibility 0..1). `Primary` also covers the official site of the thing asked about.
pub fn source_kind(url: &str, query_tokens: &BTreeSet<String>) -> (Kind, f64) {
    let host = host_name(url);
    let reg = registrable(&host);
    let path = Url::parse(url.trim())
        .map(|u| u.path().to_owned())
        .unwrap_or_default();
    if PRIMARY_SUFFIX.iter().any(|s| host.ends_with(s))
        || in_set(PRIMARY_HOSTS, PRIMARY_HOSTS_EXTRA, &host, &reg)
    {
        return (Kind::Primary, 1.0);
    }
    if in_set(WEAK_HOSTS, &[], &host, &reg)
        || WEAK_HOSTS.iter().any(|w| host.ends_with(&format!(".{w}")))
    {
        return (Kind::Weak, 0.3);
    }
    if in_set(AGENCY_HOSTS, &[], &host, &reg) {
        return if opinion_rx().is_some_and(|r| r.is_match(&path)) {
            (Kind::Agency, 0.55)
        } else {
            (Kind::Agency, 0.85)
        };
    }
    if in_set(REFERENCE_HOSTS, &[], &host, &reg) {
        return (Kind::Reference, 0.65);
    }
    let name = reg.split('.').next().unwrap_or("");
    let nl = name.chars().count();
    let named_after_query = nl >= 4
        && query_tokens.iter().any(|t| {
            let tl = t.chars().count();
            name == t
                || (tl >= 5 && name.starts_with(t.as_str()))
                || (nl >= 6 && t.starts_with(name))
        });
    if named_after_query {
        return (Kind::Primary, 0.9);
    }
    if OFFICIAL_PREFIXES.contains(&host.split('.').next().unwrap_or("")) {
        return (Kind::Primary, 0.85);
    }
    (Kind::Other, 0.5)
}

const STOP: &[&str] = &[
    "و",
    "در",
    "به",
    "از",
    "که",
    "این",
    "آن",
    "با",
    "برای",
    "را",
    "است",
    "هست",
    "بود",
    "شد",
    "می",
    "یک",
    "تا",
    "هم",
    "یا",
    "اما",
    "اگر",
    "هر",
    "چه",
    "چی",
    "کی",
    "کجا",
    "چرا",
    "چطور",
    "چگونه",
    "درباره",
    "بارها",
    "the",
    "a",
    "an",
    "of",
    "to",
    "in",
    "on",
    "for",
    "and",
    "or",
    "is",
    "are",
    "was",
    "were",
    "be",
    "by",
    "with",
    "at",
    "as",
    "from",
    "that",
    "this",
    "it",
    "its",
    "about",
    "what",
    "who",
];
const STOP_MORE: &[&str] = &["how", "why", "when", "where"];

fn fold_char(c: char) -> char {
    match c {
        '۰' | '٠' => '0',
        '۱' | '١' => '1',
        '۲' | '٢' => '2',
        '۳' | '٣' => '3',
        '۴' | '٤' => '4',
        '۵' | '٥' => '5',
        '۶' | '٦' => '6',
        '۷' | '٧' => '7',
        '۸' | '٨' => '8',
        '۹' | '٩' => '9',
        'ي' => 'ی',
        'ك' => 'ک',
        '\u{200c}' => ' ',
        c => c,
    }
}

pub fn tokens(text: &str) -> Vec<String> {
    let folded: String = text
        .chars()
        .map(fold_char)
        .collect::<String>()
        .to_lowercase();
    folded
        .split(|c: char| !(c.is_alphanumeric() || c == '_'))
        .filter(|w| !w.is_empty())
        .filter(|w| !STOP.contains(w) && !STOP_MORE.contains(w))
        .filter(|w| w.chars().count() > 1 || w.chars().all(|c| c.is_ascii_digit()))
        .map(str::to_owned)
        .collect()
}

pub fn token_set(text: &str) -> BTreeSet<String> {
    tokens(text).into_iter().collect()
}

pub fn jaccard(a: &BTreeSet<String>, b: &BTreeSet<String>) -> f64 {
    if a.is_empty() || b.is_empty() {
        return 0.0;
    }
    a.intersection(b).count() as f64 / a.union(b).count() as f64
}

pub fn freshness_label(days: Option<i64>) -> &'static str {
    match days {
        None => "تاریخ نامشخص",
        Some(d) if d <= 2 => "بسیار تازه",
        Some(d) if d <= 30 => "تازه",
        Some(d) if d <= 180 => "چند ماه پیش",
        Some(d) if d <= 730 => "قدیمی (بیش از ۶ ماه)",
        Some(_) => "خیلی قدیمی (بیش از ۲ سال)",
    }
}

pub fn is_stale(days: Option<i64>, time_sensitive: bool) -> bool {
    days.is_some_and(|d| d > if time_sensitive { 60 } else { 1100 })
}

#[derive(Clone, Debug, PartialEq)]
pub struct SearchResult {
    pub url: String,
    pub title: String,
    pub snippet: String,
    pub text: String,
    /// Age in days when the caller could determine a date; `None` = unknown.
    pub age_days: Option<i64>,
    /// Syndicated copies folded into this one (NOT independent confirmations).
    pub also: u32,
}

impl SearchResult {
    pub fn new(url: &str, title: &str, snippet: &str) -> Self {
        Self {
            url: url.into(),
            title: title.into(),
            snippet: snippet.into(),
            text: String::new(),
            age_days: None,
            also: 0,
        }
    }
}

/// Removes repeated addresses and syndicated copies (same headline on several sites). The copy
/// from the more credible site wins; `also` counts how many copies were folded in.
pub fn dedupe(results: &[SearchResult]) -> Vec<SearchResult> {
    let mut by_key: Vec<(String, SearchResult)> = Vec::new();
    for r in results {
        let key = crate::provenance::canonical_url(&r.url);
        if key.is_empty() {
            continue;
        }
        if let Some((_, old)) = by_key.iter_mut().find(|(k, _)| *k == key) {
            if r.snippet.chars().count() > old.snippet.chars().count() {
                old.snippet = r.snippet.clone();
            }
            if r.text.chars().count() > old.text.chars().count() {
                old.text = r.text.clone();
            }
            continue;
        }
        by_key.push((key, r.clone()));
    }
    let none = BTreeSet::new();
    let mut kept: Vec<SearchResult> = Vec::new();
    for (_, r) in by_key {
        let tset = token_set(&r.title);
        let twin = kept.iter().position(|k| {
            tset.len() >= 4
                && jaccard(&tset, &token_set(&k.title)) >= 0.85
                && registrable(&host_name(&k.url)) != registrable(&host_name(&r.url))
        });
        match twin {
            Some(i) => {
                let also = kept[i].also + 1;
                if source_kind(&r.url, &none).1 > source_kind(&kept[i].url, &none).1 {
                    kept[i] = r;
                }
                kept[i].also = also;
            }
            None => kept.push(r),
        }
    }
    kept
}

#[derive(Clone, Debug, PartialEq)]
pub struct Ranked {
    pub result: SearchResult,
    pub kind: Kind,
    pub credibility: f64,
    pub freshness: &'static str,
    pub stale: bool,
    pub relevance: f64,
    pub score: f64,
    pub domain: String,
}

fn round(x: f64, places: i32) -> f64 {
    let m = 10f64.powi(places);
    (x * m).round() / m
}

/// Scores every result and returns them best first, at most `per_domain` per site on top (the
/// overflow follows). Freshness only matters strongly for time-sensitive queries.
pub fn score_results(
    results: &[SearchResult],
    query: &str,
    time_sensitive: Option<bool>,
    per_domain: usize,
) -> Vec<Ranked> {
    let qtokens = token_set(query);
    let ts = time_sensitive.unwrap_or_else(|| is_time_sensitive(query));
    let mut scored: Vec<Ranked> = results
        .iter()
        .enumerate()
        .map(|(pos, r)| {
            let (kind, cred) = source_kind(&r.url, &qtokens);
            let head: String = r.text.chars().take(600).collect();
            let blob = token_set(&format!("{} {} {head}", r.title, r.snippet));
            let relevance = if qtokens.is_empty() {
                0.5
            } else {
                qtokens.intersection(&blob).count() as f64 / qtokens.len() as f64
            };
            let fresh = match r.age_days {
                None => 0.5,
                Some(d) => (1.0 - d as f64 / if ts { 90.0 } else { 1500.0 }).max(0.0),
            };
            let prior = 1.0 / (1.0 + pos as f64 * 0.15);
            let mut score = 0.45 * relevance
                + 0.25 * cred
                + 0.1 * prior
                + if ts { 0.2 * fresh } else { 0.05 * fresh };
            let stale = is_stale(r.age_days, ts);
            if stale {
                score -= 0.15;
            }
            if relevance < 0.2 && qtokens.len() >= 3 {
                score -= 0.25;
            }
            Ranked {
                result: r.clone(),
                kind,
                credibility: round(cred, 2),
                freshness: freshness_label(r.age_days),
                stale,
                relevance: round(relevance, 2),
                score: round(score, 3),
                domain: registrable(&host_name(&r.url)),
            }
        })
        .collect();
    scored.sort_by(|a, b| b.score.total_cmp(&a.score));
    let mut counts: HashMap<String, usize> = HashMap::new();
    let (mut top, mut overflow) = (Vec::new(), Vec::new());
    for r in scored {
        let n = counts.entry(r.domain.clone()).or_insert(0);
        if *n >= per_domain {
            overflow.push(r);
        } else {
            *n += 1;
            top.push(r);
        }
    }
    top.extend(overflow);
    top
}

#[cfg(test)]
mod tests {
    use super::*;

    fn q(words: &[&str]) -> BTreeSet<String> {
        words.iter().map(|w| (*w).to_owned()).collect()
    }

    #[test]
    fn registrable_keeps_country_suffixes() {
        assert_eq!(registrable("news.example.com"), "example.com");
        assert_eq!(registrable("www.bbc.co.uk"), "bbc.co.uk");
        assert_eq!(registrable("a.b.bbc.co.uk"), "bbc.co.uk");
        assert_eq!(registrable("example.com"), "example.com");
    }

    #[test]
    fn site_kinds_follow_the_python_rules() {
        let none = q(&[]);
        assert_eq!(
            source_kind("https://www.who.int/x", &none),
            (Kind::Primary, 1.0)
        );
        assert_eq!(
            source_kind("https://data.cdc.gov/x", &none).0,
            Kind::Primary
        );
        assert_eq!(
            source_kind("https://old.reddit.com/r/x", &none),
            (Kind::Weak, 0.3)
        );
        assert_eq!(
            source_kind("https://www.reuters.com/world/a", &none),
            (Kind::Agency, 0.85)
        );
        assert_eq!(
            source_kind("https://www.reuters.com/opinion/a", &none),
            (Kind::Agency, 0.55)
        );
        assert_eq!(
            source_kind("https://en.wikipedia.org/wiki/X", &none),
            (Kind::Reference, 0.65)
        );
        assert_eq!(
            source_kind("https://docs.acme-tools.dev/x", &none),
            (Kind::Primary, 0.85)
        );
        assert_eq!(
            source_kind("https://random-blog.example/x", &none),
            (Kind::Other, 0.5)
        );
        assert_eq!(
            source_kind("https://www.rustlang.example/x", &q(&["rustlang"])),
            (Kind::Primary, 0.9)
        );
    }

    #[test]
    fn time_sensitivity_detects_persian_and_english() {
        assert!(is_time_sensitive("قیمت دلار امروز"));
        assert!(is_time_sensitive("latest news about rust"));
        assert!(is_time_sensitive("best phones 2026"));
        assert!(!is_time_sensitive("تاریخچه امپراطوری ساسانی"));
        assert!(!is_time_sensitive("how does a hash map work"));
    }

    #[test]
    fn tokens_fold_digits_letters_and_stop_words() {
        assert_eq!(tokens("قیمت ۱۲۳ ي ك the of"), ["قیمت", "123"]);
        assert_eq!(
            tokens("What is the Rust borrow checker?"),
            ["rust", "borrow", "checker"]
        );
    }

    #[test]
    fn freshness_and_staleness_thresholds() {
        assert_eq!(freshness_label(None), "تاریخ نامشخص");
        assert_eq!(freshness_label(Some(2)), "بسیار تازه");
        assert_eq!(freshness_label(Some(31)), "چند ماه پیش");
        assert!(is_stale(Some(61), true));
        assert!(!is_stale(Some(61), false));
        assert!(!is_stale(None, true));
    }

    #[test]
    fn dedupe_folds_same_address_and_syndicated_headlines() {
        let a = SearchResult::new(
            "https://www.example.com/a?utm_source=x",
            "Big rust compiler release announced today",
            "short",
        );
        let b = SearchResult::new(
            "https://example.com/a/",
            "Big rust compiler release announced today",
            "a much longer snippet",
        );
        let c = SearchResult::new(
            "https://blog.other-site.example/p",
            "Big rust compiler release announced today",
            "copy",
        );
        let d = SearchResult::new(
            "https://www.reuters.com/x",
            "Big rust compiler release announced today",
            "wire",
        );
        let out = dedupe(&[a, b, c, d]);
        assert_eq!(out.len(), 1);
        assert_eq!(out[0].also, 2);
        assert!(
            out[0].url.contains("reuters.com"),
            "the more credible copy wins"
        );
    }

    #[test]
    fn scoring_prefers_relevant_credible_sources_and_caps_one_domain() {
        let rs = vec![
            SearchResult::new(
                "https://spam.example/a",
                "unrelated cooking tips",
                "recipes",
            ),
            SearchResult::new(
                "https://www.who.int/a",
                "measles vaccine schedule",
                "official vaccine schedule for measles",
            ),
            SearchResult::new(
                "https://www.who.int/b",
                "measles vaccine facts",
                "measles vaccine facts",
            ),
            SearchResult::new(
                "https://www.who.int/c",
                "measles vaccine data",
                "measles vaccine data",
            ),
        ];
        let out = score_results(&rs, "measles vaccine schedule", Some(false), 2);
        assert_eq!(out[0].result.url, "https://www.who.int/a");
        // Parity with kira/webintel/rank.py (same inputs, `time_sensitive=False`, `per_domain=2`).
        let got: Vec<(f64, f64)> = out.iter().map(|r| (r.score, r.relevance)).collect();
        assert_eq!(
            got,
            [(0.812, 1.0), (0.652, 0.67), (0.0, 0.0), (0.644, 0.67)]
        );
        // the third who.int result is pushed behind the cap (overflow), after the spam page
        let urls: Vec<_> = out.iter().map(|r| r.result.url.as_str()).collect();
        assert_eq!(urls[3], "https://www.who.int/c");
    }

    #[test]
    fn stale_time_sensitive_results_lose_to_fresh_ones() {
        let mut old = SearchResult::new(
            "https://www.reuters.com/old",
            "dollar price today",
            "dollar price",
        );
        old.age_days = Some(400);
        let mut new = SearchResult::new(
            "https://www.reuters.com/new",
            "dollar price today",
            "dollar price",
        );
        new.age_days = Some(1);
        let out = score_results(&[old, new], "dollar price today", None, 5);
        assert_eq!(out[0].result.url, "https://www.reuters.com/new");
        assert!(out[1].stale);
    }
}
