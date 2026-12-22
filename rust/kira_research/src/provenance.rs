//! URL provenance (port of `engine.allowed_url`, `rank.canonical_url`): an address may be opened
//! only when it was written by the user in the current message or came from a search result / page
//! of the SAME research session. A fetched page can never make Kira visit an address of its own
//! choosing, and no address may carry a secret.
use crate::error::GuardError;
use crate::privacy::{safe_url, KnownSecrets};
use crate::url_policy::clean_url;
use regex::Regex;
use std::collections::HashSet;
use std::sync::OnceLock;
use url::{form_urlencoded, Url};

const MAX_USER_TEXT_SCAN: usize = 65_536;
const MAX_USER_URLS: usize = 64;
const MAX_KNOWN_URLS: usize = 4096;
const URL_TRAILING: &[char] = &[
    '.', ',', ';', ':', '!', '?', '،', '؛', '؟', ')', '»', '”', '\'', '"',
];
const URL_SOURCE: &str = r#"(?i)https?://[^\s<>"'«»)\]]+|\b(?:www\.)[^\s<>"'«»)\]]+"#;

fn url_regex() -> Option<&'static Regex> {
    static CELL: OnceLock<Option<Regex>> = OnceLock::new();
    CELL.get_or_init(|| Regex::new(URL_SOURCE).ok()).as_ref()
}

fn is_tracking_param(name: &str) -> bool {
    let n = name.to_lowercase();
    if let Some(rest) = n.strip_prefix("utm_") {
        return !rest.is_empty() && rest.chars().all(|c| c.is_alphanumeric() || c == '_');
    }
    matches!(
        n.as_str(),
        "fbclid"
            | "gclid"
            | "yclid"
            | "mc_cid"
            | "mc_eid"
            | "ref"
            | "ref_src"
            | "source"
            | "spm"
            | "igshid"
            | "_ga"
            | "cmpid"
            | "ocid"
            | "amp"
            | "output"
    )
}

/// Same page, different spelling → same key: no tracking parameters, no fragment, no `www.` / `m.`
/// / `amp.` host prefix, no trailing slash, no `/amp`, no `/index.html`, scheme folded to https.
pub fn canonical_url(raw: &str) -> String {
    let parsed: Url = match clean_url(raw) {
        Ok(u) => u,
        Err(_) => return raw.trim().to_owned(),
    };
    let host_lower = parsed.host_str().unwrap_or("").to_ascii_lowercase();
    let mut host = host_lower.as_str();
    for prefix in ["www.", "m.", "amp."] {
        host = host.strip_prefix(prefix).unwrap_or(host);
    }
    let port = parsed
        .port()
        .filter(|p| !matches!(p, 80 | 443))
        .map(|p| format!(":{p}"))
        .unwrap_or_default();

    let path = parsed.path();
    let path = path
        .strip_suffix("/amp/")
        .or_else(|| path.strip_suffix("/amp"))
        .unwrap_or(path);
    let mut path = path.trim_end_matches('/').to_owned();
    if path.is_empty() {
        path = "/".into();
    }
    for ext in [".html", ".htm", ".php", ".asp", ".aspx"] {
        if let Some(stripped) = path.strip_suffix(&format!("/index{ext}")) {
            path = if stripped.is_empty() {
                "/".into()
            } else {
                stripped.to_owned()
            };
            break;
        }
    }

    let mut pairs: Vec<(String, String)> = parsed
        .query_pairs()
        .filter(|(k, v)| !v.is_empty() && !is_tracking_param(k))
        .map(|(k, v)| (k.into_owned(), v.into_owned()))
        .collect();
    pairs.sort();
    let query = form_urlencoded::Serializer::new(String::new())
        .extend_pairs(&pairs)
        .finish();
    let query = if query.is_empty() {
        String::new()
    } else {
        format!("?{query}")
    };
    format!("https://{host}{port}{path}{query}")
}

/// Addresses written in a user message (valid ones only), as canonical keys. Bounded in scan
/// length and in count so a pasted wall of text cannot grow the allowlist.
pub fn extract_user_urls(text: &str) -> HashSet<String> {
    let mut out = HashSet::new();
    let Some(rx) = url_regex() else {
        return out;
    };
    let mut end = text.len().min(MAX_USER_TEXT_SCAN);
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    for m in rx.find_iter(&text[..end]) {
        if out.len() >= MAX_USER_URLS {
            break;
        }
        let raw = m.as_str().trim_end_matches(URL_TRAILING);
        if let Ok(u) = clean_url(raw) {
            out.insert(canonical_url(u.as_str()));
        }
    }
    out
}

/// The allowlist of one research turn: the user's own addresses plus the addresses of this
/// research session's search results and fetched pages.
#[derive(Clone, Debug, Default)]
pub struct UrlProvenance {
    user: HashSet<String>,
    known: HashSet<String>,
}

impl UrlProvenance {
    pub fn from_user_text(text: &str) -> Self {
        Self {
            user: extract_user_urls(text),
            known: HashSet::new(),
        }
    }

    /// Registers addresses that came from this research session (search results, page links).
    /// Returns how many were accepted; the set is bounded.
    pub fn add_known<I, S>(&mut self, urls: I) -> usize
    where
        I: IntoIterator<Item = S>,
        S: AsRef<str>,
    {
        let mut added = 0;
        for u in urls {
            if self.known.len() >= MAX_KNOWN_URLS {
                break;
            }
            if clean_url(u.as_ref()).is_ok() && self.known.insert(canonical_url(u.as_ref())) {
                added += 1;
            }
        }
        added
    }

    /// Returns the cleaned address when it is safe (no secret, no private data) AND of known origin.
    pub fn authorize(&self, raw: &str, secrets: &KnownSecrets) -> Result<Url, GuardError> {
        let cleaned = safe_url(raw, secrets)?;
        let key = canonical_url(cleaned.as_str());
        if self.user.contains(&key) || self.known.contains(&key) {
            Ok(cleaned)
        } else {
            Err(GuardError::ProvenanceDenied)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn url_pattern_compiles() {
        assert!(url_regex().is_some());
    }

    #[test]
    fn canonical_url_folds_spellings_of_the_same_page() {
        let base = canonical_url("https://example.com/news/story");
        for same in [
            "http://www.example.com/news/story/",
            "https://m.example.com/news/story?utm_source=x&fbclid=abc#top",
            "https://example.com/news/story/amp",
            "https://amp.example.com/news/story/amp/",
            "https://EXAMPLE.com/news/story?ref=twitter",
        ] {
            assert_eq!(canonical_url(same), base, "{same}");
        }
        assert_eq!(
            canonical_url("https://example.com/index.html"),
            "https://example.com/"
        );
        assert_eq!(
            canonical_url("https://example.com/a/index.php"),
            "https://example.com/a"
        );
        assert_eq!(
            canonical_url("https://example.com:8443/a"),
            "https://example.com:8443/a"
        );
        assert_ne!(
            canonical_url("https://example.com/a?id=1"),
            canonical_url("https://example.com/a?id=2")
        );
        assert_eq!(
            canonical_url("https://example.com/a?b=2&a=1&c="),
            canonical_url("https://example.com/a?a=1&b=2")
        );
    }

    #[test]
    fn user_urls_are_extracted_with_trailing_punctuation_removed() {
        let found = extract_user_urls(
            "look at https://example.com/page, and (www.example.org/x). Also http://localhost:99999 « https://news.example.net/a؟ »",
        );
        let expected: HashSet<String> = [
            "https://example.com/page",
            "https://example.org/x",
            "https://news.example.net/a",
        ]
        .iter()
        .map(|u| canonical_url(u))
        .collect();
        assert_eq!(found, expected);
    }

    #[test]
    fn extraction_is_bounded() {
        let text: String = (0..500)
            .map(|i| format!("https://example.com/{i} "))
            .collect();
        assert_eq!(extract_user_urls(&text).len(), MAX_USER_URLS);
        let mut huge = "é".repeat(MAX_USER_TEXT_SCAN);
        huge.push_str(" https://example.com/late");
        assert!(extract_user_urls(&huge).is_empty());
    }

    #[test]
    fn only_user_or_session_addresses_may_be_opened() {
        let secrets = KnownSecrets::default();
        let mut prov = UrlProvenance::from_user_text("please read https://example.com/article");
        assert!(prov
            .authorize("https://example.com/article", &secrets)
            .is_ok());
        assert!(prov
            .authorize("http://www.example.com/article/?utm_source=a", &secrets)
            .is_ok());
        assert_eq!(
            prov.authorize("https://evil.example/exfil", &secrets)
                .unwrap_err(),
            GuardError::ProvenanceDenied
        );
        assert_eq!(
            prov.add_known([
                "https://docs.example.org/guide",
                "not a url",
                "ftp://x.example/y"
            ]),
            1
        );
        assert!(prov
            .authorize("https://docs.example.org/guide", &secrets)
            .is_ok());
        assert_eq!(
            prov.authorize("https://docs.example.org/other", &secrets)
                .unwrap_err(),
            GuardError::ProvenanceDenied
        );
    }

    #[test]
    fn an_allowed_origin_still_cannot_carry_a_secret() {
        let secrets = KnownSecrets::default();
        let url = "https://example.com/article?token=abcdef123456";
        let prov = UrlProvenance::from_user_text(url);
        assert_eq!(
            prov.authorize(url, &secrets).unwrap_err(),
            GuardError::SecretInUrl
        );
    }

    #[test]
    fn known_set_is_bounded() {
        let mut prov = UrlProvenance::default();
        let urls: Vec<String> = (0..(MAX_KNOWN_URLS + 50))
            .map(|i| format!("https://example.com/{i}"))
            .collect();
        assert_eq!(prov.add_known(&urls), MAX_KNOWN_URLS);
    }
}
