//! Search backends, pure half (port of the Tavily and DuckDuckGo parts of `kira/websearch.py`).
//!
//! No socket here: `tavily_request` builds the request, `parse_tavily` / `parse_ddg` read the
//! answer. The actual POST must go through the shared safe-network stack. Gemini grounding and the
//! `ddgs` package are not ported. User-facing error text is Persian, as in the Python original.
use regex::Regex;
use serde_json::{json, Value};
use std::fmt;
use std::sync::OnceLock;
use url::Url;

pub const TAVILY_URL: &str = "https://api.tavily.com/search";
pub const DDG_URL: &str = "https://html.duckduckgo.com/html/";
pub const MAX_RESULTS: usize = 6;

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct RawResult {
    pub title: String,
    pub url: String,
    pub snippet: String,
    pub text: String,
    /// Publication date as the engine reported it (unparsed).
    pub date: String,
}

/// A user-readable failure (Persian text).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SearchError(pub String);

impl fmt::Display for SearchError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}
impl std::error::Error for SearchError {}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Mode {
    Fact,
    News,
    /// Asks for page text, needed to see exact words.
    Phrase,
}

/// A ready Tavily request. The bearer header holds the API key, so `Debug` redacts it.
#[derive(Clone)]
pub struct TavilyRequest {
    pub url: &'static str,
    pub body: String,
    pub authorization: String,
}

impl fmt::Debug for TavilyRequest {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("TavilyRequest")
            .field("url", &self.url)
            .field("body", &self.body)
            .field("authorization", &"<redacted>")
            .finish()
    }
}

fn clip(s: &str, n: usize) -> String {
    s.chars().take(n).collect()
}

/// Collapses whitespace, trims and clips to `n` characters.
pub fn tidy(text: &str, n: usize) -> String {
    clip(&text.split_whitespace().collect::<Vec<_>>().join(" "), n)
}

fn unescape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(pos) = rest.find('&') {
        out.push_str(&rest[..pos]);
        let tail = &rest[pos + 1..];
        let decoded = tail.find(';').filter(|e| *e <= 8).and_then(|e| {
            let ch = match &tail[..e] {
                "amp" => Some('&'),
                "lt" => Some('<'),
                "gt" => Some('>'),
                "quot" => Some('"'),
                "apos" => Some('\''),
                "nbsp" => Some('\u{a0}'),
                n => n.strip_prefix('#').and_then(|n| {
                    let code = match n.strip_prefix(['x', 'X']) {
                        Some(h) => u32::from_str_radix(h, 16).ok(),
                        None => n.parse().ok(),
                    };
                    code.and_then(char::from_u32)
                }),
            };
            ch.map(|c| (c, e + 1))
        });
        match decoded {
            Some((c, used)) => {
                out.push(c);
                rest = &tail[used..];
            }
            None => {
                out.push('&');
                rest = tail;
            }
        }
    }
    out.push_str(rest);
    out
}

fn http_hint(status: u16) -> Option<&'static str> {
    Some(match status {
        400 => "درخواست نامعتبر بود.",
        401 => "کلید Tavily نامعتبر است یا وارد نشده.",
        403 => "دسترسی با این کلید ممکن نیست.",
        429 => "تعداد درخواست‌ها زیاد است؛ کمی بعد دوباره امتحان کن.",
        432 => "سهمیه‌ی ماهانه‌ی Tavily تمام شده است.",
        433 => "سقف مصرف حساب Tavily پر شده است.",
        500 | 502 => "خطای سرور Tavily.",
        503 => "Tavily موقتاً در دسترس نیست.",
        _ => return None,
    })
}

/// Builds the Tavily request. `depth` is "basic" or "advanced" (anything else is "basic").
pub fn tavily_request(
    query: &str,
    api_key: &str,
    depth: &str,
    mode: Mode,
) -> Result<TavilyRequest, SearchError> {
    let key = api_key.trim();
    if key.is_empty() {
        return Err(SearchError(
            "کلید Tavily وارد نشده است (تب عمومی ← کلید Tavily).".into(),
        ));
    }
    let mut body = json!({
        "query": clip(query, 400),
        "search_depth": if depth == "advanced" { "advanced" } else { "basic" },
        "max_results": if mode == Mode::Phrase { MAX_RESULTS } else { 5 },
        "include_answer": false,
        "topic": if mode == Mode::News { "news" } else { "general" },
    });
    if let Some(map) = body.as_object_mut() {
        if mode == Mode::Phrase {
            map.insert("include_raw_content".into(), json!("text"));
        }
        if mode == Mode::News {
            map.insert("days".into(), json!(7));
        }
    }
    Ok(TavilyRequest {
        url: TAVILY_URL,
        body: body.to_string(),
        authorization: format!("Bearer {key}"),
    })
}

fn text_of(v: Option<&Value>) -> String {
    match v {
        Some(Value::String(s)) => s.clone(),
        Some(Value::Null) | None => String::new(),
        Some(other) => other.to_string(),
    }
}

/// Reads a Tavily answer (HTTP status and body text).
pub fn parse_tavily(status: u16, body: &str) -> Result<Vec<RawResult>, SearchError> {
    let parsed: Option<Value> = serde_json::from_str(body).ok();
    if status != 200 {
        let detail = parsed
            .as_ref()
            .and_then(|v| v.get("detail"))
            .map(|d| match d {
                Value::Object(o) => text_of(o.get("error")),
                other => text_of(Some(other)),
            })
            .unwrap_or_default();
        let hint =
            http_hint(status).map_or_else(|| format!("خطای Tavily ({status})."), str::to_owned);
        let detail = tidy(&detail, 120);
        return Err(SearchError(if detail.is_empty() {
            hint
        } else {
            format!("{hint} ({detail})")
        }));
    }
    let items = parsed
        .as_ref()
        .and_then(Value::as_object)
        .ok_or_else(|| SearchError("پاسخ Tavily قابل خواندن نبود.".into()))?
        .get("results")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let mut results = Vec::new();
    for item in &items {
        let url = text_of(item.get("url"));
        if !url.starts_with("http") {
            continue;
        }
        results.push(RawResult {
            title: tidy(&unescape(&text_of(item.get("title"))), 140),
            url,
            snippet: tidy(&unescape(&text_of(item.get("content"))), 500),
            text: tidy(&unescape(&text_of(item.get("raw_content"))), 20000),
            date: tidy(&text_of(item.get("published_date")), 40),
        });
    }
    if results.is_empty() {
        return Err(SearchError("Tavily نتیجه‌ای پیدا نکرد.".into()));
    }
    results.truncate(MAX_RESULTS);
    Ok(results)
}

fn rx(slot: &'static OnceLock<Option<Regex>>, pattern: &str) -> Option<&'static Regex> {
    slot.get_or_init(|| Regex::new(pattern).ok()).as_ref()
}

fn ddg_url(href: &str) -> String {
    let mut href = unescape(href);
    if href.starts_with("//") {
        href = format!("https:{href}");
    }
    Url::parse(&href)
        .ok()
        .and_then(|u| {
            u.query_pairs()
                .find(|(k, _)| k == "uddg")
                .map(|(_, v)| v.into_owned())
        })
        .unwrap_or(href)
}

/// Reads the DuckDuckGo HTML result page. Ads (`y.js`) and non-http links are dropped.
pub fn parse_ddg(page: &str) -> Vec<RawResult> {
    static LINK: OnceLock<Option<Regex>> = OnceLock::new();
    static SNIP: OnceLock<Option<Regex>> = OnceLock::new();
    static TAGS: OnceLock<Option<Regex>> = OnceLock::new();
    let (Some(link), Some(snip), Some(tags)) = (
        rx(
            &LINK,
            r#"(?s)<a[^>]+class="result__a"[^>]+href="([^"]+)"[^>]*>(.*?)</a>"#,
        ),
        rx(&SNIP, r#"(?s)class="result__snippet"[^>]*>(.*?)</a>"#),
        rx(&TAGS, r"<[^>]+>"),
    ) else {
        return Vec::new();
    };
    let snippets: Vec<&str> = snip
        .captures_iter(page)
        .filter_map(|c| c.get(1).map(|m| m.as_str()))
        .collect();
    let mut out = Vec::new();
    for (i, c) in link.captures_iter(page).enumerate() {
        let url = ddg_url(&c[1]);
        if !url.starts_with("http") || url.contains("duckduckgo.com/y.js") {
            continue;
        }
        let strip = |s: &str| unescape(&tags.replace_all(s, ""));
        out.push(RawResult {
            title: tidy(&strip(&c[2]), 140),
            url,
            snippet: snippets
                .get(i)
                .map_or_else(String::new, |s| tidy(&strip(s), 400)),
            text: String::new(),
            date: String::new(),
        });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn request_shapes_per_mode_and_redacts_key() {
        let r = tavily_request("q", " sk-secret ", "advanced", Mode::Phrase).unwrap();
        let v: Value = serde_json::from_str(&r.body).unwrap();
        assert_eq!(v["search_depth"], "advanced");
        assert_eq!(v["max_results"], 6);
        assert_eq!(v["include_raw_content"], "text");
        assert_eq!(v["topic"], "general");
        assert!(v.get("days").is_none());
        assert_eq!(r.authorization, "Bearer sk-secret");
        assert!(!format!("{r:?}").contains("sk-secret"));
        assert!(!r.body.contains("sk-secret"));

        let n: Value =
            serde_json::from_str(&tavily_request("q", "k", "weird", Mode::News).unwrap().body)
                .unwrap();
        assert_eq!(
            (
                n["topic"].clone(),
                n["days"].clone(),
                n["max_results"].clone()
            ),
            (json!("news"), json!(7), json!(5))
        );
        assert_eq!(n["search_depth"], "basic");
        assert!(n.get("include_raw_content").is_none());

        let long = "x".repeat(900);
        let v: Value = serde_json::from_str(
            &tavily_request(&long, "k", "basic", Mode::Fact)
                .unwrap()
                .body,
        )
        .unwrap();
        assert_eq!(v["query"].as_str().map(|s| s.chars().count()), Some(400));
        assert!(tavily_request("q", "  ", "basic", Mode::Fact)
            .unwrap_err()
            .0
            .contains("کلید Tavily"));
    }

    #[test]
    fn tavily_results_are_cleaned_and_filtered() {
        let body = json!({"results": [
            {"url": "https://a.example/x", "title": "A &amp;  B", "content": "snip\n\n text", "raw_content": "full  text", "published_date": "2026-03-01"},
            {"url": "ftp://bad", "title": "skip"},
            {"url": "http://b.example/", "title": null, "content": null},
        ]})
        .to_string();
        let r = parse_tavily(200, &body).unwrap();
        assert_eq!(r.len(), 2);
        assert_eq!(r[0].title, "A & B");
        assert_eq!(r[0].snippet, "snip text");
        assert_eq!(r[0].text, "full text");
        assert_eq!(r[0].date, "2026-03-01");
        assert_eq!(r[1].title, "");
    }

    #[test]
    fn tavily_caps_results_and_reports_failures() {
        let many: Vec<Value> = (0..9)
            .map(|i| json!({"url": format!("https://s{i}.example/")}))
            .collect();
        assert_eq!(
            parse_tavily(200, &json!({"results": many}).to_string())
                .unwrap()
                .len(),
            6
        );
        assert!(parse_tavily(200, "{\"results\": []}")
            .unwrap_err()
            .0
            .contains("نتیجه‌ای"));
        assert!(parse_tavily(200, "not json")
            .unwrap_err()
            .0
            .contains("قابل خواندن"));
        assert!(parse_tavily(200, "[1]")
            .unwrap_err()
            .0
            .contains("قابل خواندن"));
        let e = parse_tavily(
            432,
            &json!({"detail": {"error": "plan  limit"}}).to_string(),
        )
        .unwrap_err();
        assert!(e.0.contains("سهمیه") && e.0.ends_with("(plan limit)"));
        assert_eq!(parse_tavily(418, "").unwrap_err().0, "خطای Tavily (418).");
        assert!(parse_tavily(500, "{\"detail\": \"boom\"}")
            .unwrap_err()
            .0
            .ends_with("(boom)"));
    }

    #[test]
    fn ddg_unwraps_redirects_and_drops_ads() {
        let page = r#"
<a rel="nofollow" class="result__a" href="//duckduckgo.com/l/?uddg=https%3A%2F%2Fa.example%2Fp%3Fx%3D1&amp;rut=abc">First <b>hit</b></a>
<a class="result__snippet" href="x">Snippet <b>one</b> &amp; more</a>
<a rel="nofollow" class="result__a" href="https://duckduckgo.com/y.js?ad=1">Ad</a>
<a class="result__snippet" href="x">ad text</a>
<a class="result__a" href="https://b.example/">Second</a>
<a class="result__a" href="javascript:void(0)">Bad</a>"#;
        let r = parse_ddg(page);
        assert_eq!(r.len(), 2);
        assert_eq!(r[0].url, "https://a.example/p?x=1");
        assert_eq!(r[0].title, "First hit");
        assert_eq!(r[0].snippet, "Snippet one & more");
        assert_eq!(r[1].url, "https://b.example/");
        // Python pairs snippets by index of the link list, including skipped links
        assert_eq!(r[1].snippet, "");
        assert!(parse_ddg("").is_empty());
    }
}
