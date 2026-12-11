//! Outbound privacy: nothing secret or private may leave in a search query or an address (port of
//! `safe_query` / `safe_url` / `contains_secret`).
//!
//! Stricter than the Python original: Tavily keys and `Bearer`/`Basic` credentials are recognized,
//! and an address is also judged after percent-decoding so `%40` or `%5C` cannot hide an email or a
//! Windows path. If the compiled pattern table is ever unavailable every call fails closed.
use crate::error::GuardError;
use crate::url_policy::clean_url;
use regex::Regex;
use std::fmt;
use std::sync::OnceLock;

const MAX_KNOWN_SECRETS: usize = 256;
const MIN_SECRET_CHARS: usize = 12;

const SECRET_SOURCES: [&str; 12] = [
    r"(?s)-----BEGIN [A-Z ]*PRIVATE KEY-----.*?(?:-----END [A-Z ]*PRIVATE KEY-----|$)",
    r"\bsk-[A-Za-z0-9_\-]{20,}",
    r"\bAIza[0-9A-Za-z_\-]{30,}",
    r"\bgsk_[A-Za-z0-9]{20,}",
    r"\b(?:ghp|gho|ghs|github_pat)_[A-Za-z0-9_]{20,}",
    r"\bxox[baprs]-[A-Za-z0-9\-]{10,}",
    r"\bAKIA[0-9A-Z]{16}\b",
    r"\beyJ[A-Za-z0-9_\-]{15,}\.[A-Za-z0-9_\-]{15,}\.[A-Za-z0-9_\-]{10,}",
    r#"(?i)\b(?:api[_\- ]?key|secret|token|password|passwd)\b\s*[:=]\s*["']?[A-Za-z0-9_\-./+=]{12,}"#,
    r"\btvly-[A-Za-z0-9_\-]{16,}",
    r"(?i)\bbearer\s+[A-Za-z0-9._~+/=\-]{16,}",
    r"(?i)\bbasic\s+[A-Za-z0-9+/=]{16,}",
];

const PATH_SOURCE: &str =
    r#"(?:[A-Za-z]:\\[^\s"'<>|]{2,}|\\\\[\w.$-]+\\[^\s"'<>|]+|(?:/Users|/home)/[^\s"'<>|]+)"#;
const EMAIL_SOURCE: &str = r"[\w.+-]+@[\w-]+\.[\w.-]{2,}";
const LOCAL_IP_SOURCE: &str = r"\b(?:10\.\d{1,3}\.\d{1,3}\.\d{1,3}|192\.168\.\d{1,3}\.\d{1,3}|172\.(?:1[6-9]|2\d|3[01])\.\d{1,3}\.\d{1,3}|127\.\d{1,3}\.\d{1,3}\.\d{1,3})\b";
const SECRET_PARAM_SOURCE: &str = r"(?i)(?:^|[?&])(?:api[_-]?key|key|token|access[_-]?token|secret|password|passwd|pwd|auth|authorization|session|sid|signature|sig|credential)=([^&]{6,})";

struct Patterns {
    secrets: Vec<Regex>,
    path: Regex,
    email: Regex,
    local_ip: Regex,
    secret_param: Regex,
}

fn patterns() -> Option<&'static Patterns> {
    static CELL: OnceLock<Option<Patterns>> = OnceLock::new();
    CELL.get_or_init(|| {
        let secrets: Vec<Regex> = SECRET_SOURCES
            .iter()
            .filter_map(|s| Regex::new(s).ok())
            .collect();
        if secrets.len() != SECRET_SOURCES.len() {
            return None;
        }
        Some(Patterns {
            secrets,
            path: Regex::new(PATH_SOURCE).ok()?,
            email: Regex::new(EMAIL_SOURCE).ok()?,
            local_ip: Regex::new(LOCAL_IP_SOURCE).ok()?,
            secret_param: Regex::new(SECRET_PARAM_SOURCE).ok()?,
        })
    })
    .as_ref()
}

/// Every credential Kira itself holds (provider keys, MCP environment secrets), so a model that was
/// tricked cannot smuggle one into a search or a link. Values shorter than 12 characters are not
/// tracked (too short to be a key and too likely to match ordinary words). Never printed.
#[derive(Clone, Default)]
pub struct KnownSecrets(Vec<String>);

impl KnownSecrets {
    pub fn new<I, S>(values: I) -> Self
    where
        I: IntoIterator<Item = S>,
        S: AsRef<str>,
    {
        let mut out: Vec<String> = Vec::new();
        for v in values {
            let v = v.as_ref().trim();
            if v.chars().count() >= MIN_SECRET_CHARS
                && !out.iter().any(|e| e == v)
                && out.len() < MAX_KNOWN_SECRETS
            {
                out.push(v.to_owned());
            }
        }
        Self(out)
    }

    pub fn len(&self) -> usize {
        self.0.len()
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    fn found_in(&self, text: &str) -> bool {
        self.0.iter().any(|s| text.contains(s.as_str()))
    }
}

impl fmt::Debug for KnownSecrets {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "KnownSecrets({} redacted)", self.0.len())
    }
}

/// True when the text looks like it holds a key / token / password / private key, or contains one
/// of the credentials Kira holds. Fails closed (`true`) if the pattern table is unavailable.
pub fn contains_secret(text: &str, known: &KnownSecrets) -> bool {
    let Some(p) = patterns() else {
        return true;
    };
    p.secrets.iter().any(|rx| rx.is_match(text)) || known.found_in(text)
}

fn collapse_whitespace(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// The text that may be sent to a search engine: refused when it holds a key or password, with
/// private details (file paths, emails, local IP addresses) masked, bounded to `limit` characters.
pub fn safe_query(query: &str, known: &KnownSecrets, limit: usize) -> Result<String, GuardError> {
    let q = collapse_whitespace(query);
    if q.is_empty() {
        return Err(GuardError::EmptyQuery);
    }
    if contains_secret(&q, known) {
        return Err(GuardError::SecretInQuery);
    }
    let p = patterns().ok_or(GuardError::PolicyUnavailable)?;
    let q = p.path.replace_all(&q, " ");
    let q = p.email.replace_all(&q, " ");
    let q = p.local_ip.replace_all(&q, " ");
    let q = collapse_whitespace(&q);
    if q.chars().count() < 2 {
        return Err(GuardError::QueryEmptyAfterMasking);
    }
    Ok(q.chars().take(limit).collect())
}

/// `clean_url` plus a refusal of any address that carries a key / token / password / private path /
/// email, judged on the raw text, the normalized address and its percent-decoded form.
pub fn safe_url(raw: &str, known: &KnownSecrets) -> Result<url::Url, GuardError> {
    let cleaned = clean_url(raw)?;
    let p = patterns().ok_or(GuardError::PolicyUnavailable)?;
    let decoded = percent_decode(cleaned.as_str());
    let views = [raw.trim(), cleaned.as_str(), decoded.as_str()];
    for v in views {
        if contains_secret(v, known) || p.secret_param.is_match(v) {
            return Err(GuardError::SecretInUrl);
        }
    }
    for v in views {
        if p.path.is_match(v) || p.email.is_match(v) {
            return Err(GuardError::PrivateDataInUrl);
        }
    }
    Ok(cleaned)
}

fn percent_decode(s: &str) -> String {
    url::form_urlencoded::parse(s.as_bytes())
        .map(|(k, v)| {
            if v.is_empty() {
                k.into_owned()
            } else {
                format!("{k}={v}")
            }
        })
        .collect::<Vec<_>>()
        .join("&")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn none() -> KnownSecrets {
        KnownSecrets::default()
    }

    #[test]
    fn every_policy_pattern_compiles() {
        let p = patterns().expect("pattern table must compile");
        assert_eq!(p.secrets.len(), SECRET_SOURCES.len());
    }

    #[test]
    fn provider_keys_and_tokens_are_secrets() {
        for s in [
            "sk-abcdefghijklmnopqrstuvwxyz123456",
            "AIzaSyA1234567890abcdefghijklmnopqrstuv",
            "gsk_abcdefghijklmnopqrstuvwxyz",
            "ghp_abcdefghijklmnopqrstuvwxyz1234",
            "xoxb-1234567890-abcdef",
            "AKIAABCDEFGHIJKLMNOP",
            "eyJhbGciOiJIUzI1NiIsInR5cCI6.eyJzdWIiOiIxMjM0NTY3ODkwIiwibmFtZSI6.SflKxwRJSMeKKF2QT4fw",
            "my password: hunter2hunter2hunter2",
            "api_key=abcdefghijkl1234",
            "tvly-abcdefghijklmnopqrstuvwx",
            "Authorization: Bearer abcdefghijklmnopqrstuvwxyz",
            "-----BEGIN RSA PRIVATE KEY-----\nMIIEow\n-----END RSA PRIVATE KEY-----",
            "-----BEGIN PRIVATE KEY-----\nMIIEow-no-end-marker",
        ] {
            assert!(contains_secret(s, &none()), "{s}");
        }
        for s in [
            "how do I rotate an api key",
            "password managers compared",
            "weather in Tehran",
            "سلام دنیا",
        ] {
            assert!(!contains_secret(s, &none()), "{s}");
        }
    }

    #[test]
    fn known_secrets_are_matched_verbatim_and_never_printed() {
        let known = KnownSecrets::new([
            "short",
            "  my-very-private-token-value  ",
            "my-very-private-token-value",
        ]);
        assert_eq!(known.len(), 1);
        assert!(contains_secret(
            "look up my-very-private-token-value please",
            &known
        ));
        assert!(!contains_secret("look up something else", &known));
        assert!(!format!("{known:?}").contains("private"));
        assert!(KnownSecrets::new(["tiny"]).is_empty());
    }

    #[test]
    fn query_is_cleaned_masked_and_bounded() {
        assert_eq!(
            safe_query("  best   laptops \n 2026 ", &none(), 300).expect("ok"),
            "best laptops 2026"
        );
        assert_eq!(
            safe_query(
                r"fix error in C:\Users\bob\secret.txt on 192.168.1.20 for bob@example.com",
                &none(),
                300
            )
            .expect("ok"),
            "fix error in on for"
        );
        assert_eq!(
            safe_query("see /home/alice/notes.md today", &none(), 300).expect("ok"),
            "see today"
        );
        assert_eq!(
            safe_query(r"\\server\share\file.docx report", &none(), 300).expect("ok"),
            "report"
        );
        assert_eq!(
            safe_query(&"x".repeat(500), &none(), 300)
                .expect("ok")
                .chars()
                .count(),
            300
        );
        let fa = "ج".repeat(400);
        assert_eq!(
            safe_query(&fa, &none(), 300).expect("ok").chars().count(),
            300
        );
    }

    #[test]
    fn query_refusals() {
        assert_eq!(
            safe_query("   ", &none(), 300).unwrap_err(),
            GuardError::EmptyQuery
        );
        assert_eq!(
            safe_query("my key sk-abcdefghijklmnopqrstuvwxyz123456", &none(), 300).unwrap_err(),
            GuardError::SecretInQuery
        );
        assert_eq!(
            safe_query(r"C:\Users\bob\x.txt", &none(), 300).unwrap_err(),
            GuardError::QueryEmptyAfterMasking
        );
        assert_eq!(
            safe_query("a", &none(), 300).unwrap_err(),
            GuardError::QueryEmptyAfterMasking
        );
    }

    #[test]
    fn url_refuses_secrets_in_path_and_query() {
        for u in [
            "https://example.com/?api_key=abcdef123456",
            "https://example.com/?token=abcdef",
            "https://example.com/a?x=1&password=hunter22",
            "https://example.com/sk-abcdefghijklmnopqrstuvwxyz123456",
            "https://example.com/?q=AKIAABCDEFGHIJKLMNOP",
            "https://example.com/?api%5Fkey=abcdef123456",
        ] {
            assert_eq!(
                safe_url(u, &none()).unwrap_err(),
                GuardError::SecretInUrl,
                "{u}"
            );
        }
        let known = KnownSecrets::new(["super-secret-credential-123"]);
        assert_eq!(
            safe_url("https://example.com/?q=super-secret-credential-123", &known).unwrap_err(),
            GuardError::SecretInUrl
        );
    }

    #[test]
    fn url_refuses_private_paths_and_emails_even_when_percent_encoded() {
        for u in [
            "https://example.com/?q=bob@example.com",
            "https://example.com/?q=bob%40example.com",
            "https://example.com/?f=C:\\Users\\bob\\x.txt",
            "https://example.com/?f=C%3A%5CUsers%5Cbob%5Cx.txt",
            "https://example.com/?p=/home/alice/notes.md",
        ] {
            assert_eq!(
                safe_url(u, &none()).unwrap_err(),
                GuardError::PrivateDataInUrl,
                "{u}"
            );
        }
    }

    #[test]
    fn ordinary_urls_pass_and_are_normalized() {
        let u = safe_url("Example.com/a?b=1#x", &none()).expect("ok");
        assert_eq!(u.as_str(), "https://example.com/a?b=1");
        assert!(safe_url("https://news.example.org/2026/12/story-title", &none()).is_ok());
        assert_eq!(
            safe_url("https://user:p@example.com/", &none()).unwrap_err(),
            GuardError::UserInfoInUrl
        );
    }
}
