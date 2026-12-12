//! HTML text and metadata extraction (port of `extract_html` in `kira/webintel/extract.py`).
//!
//! Dependency-free tolerant tokenizer (no HTML parser crate, so the shared `Cargo.lock` does not
//! move). The page text is UNTRUSTED DATA: `Extracted::text` is NOT scrubbed here. Callers must pass
//! it through the injection scrubber (`kira_app::research::content::scrub_injection`) before it
//! reaches a model.
//!
//! Not ported (callers' concern): byte decoding (charset sniffing, cp1256), PDF text, plain text.
//! Known differences from Python: text is entity-decoded once (Python decodes twice); the crude
//! fallback strips tag blocks one tag name at a time; JSON-LD objects are walked in key order of
//! `serde_json::Map` rather than insertion order.
use crate::dates::{date_from_url, parse_date, Date};
use regex::Regex;
use std::collections::{HashMap, HashSet};
use std::sync::OnceLock;
use url::Url;

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Link {
    pub url: String,
    pub text: String,
    pub main: bool,
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct Extracted {
    pub title: String,
    pub publisher: String,
    pub date: Option<Date>,
    pub modified: Option<Date>,
    pub author: String,
    pub lang: String,
    pub canonical: String,
    /// Readable text, unscrubbed (see module docs).
    pub text: String,
    pub links: Vec<Link>,
}

const SKIP: &[&str] = &[
    "script", "style", "noscript", "template", "svg", "canvas", "iframe", "form", "nav", "footer",
    "aside", "header", "button", "select", "dialog", "menu", "object", "embed", "head",
];
const BLOCK: &[&str] = &[
    "p",
    "div",
    "section",
    "article",
    "main",
    "li",
    "ul",
    "ol",
    "br",
    "tr",
    "table",
    "h1",
    "h2",
    "h3",
    "h4",
    "h5",
    "h6",
    "blockquote",
    "pre",
    "figcaption",
    "dd",
    "dt",
    "td",
    "th",
];
const VOID: &[&str] = &[
    "br", "img", "hr", "meta", "link", "input", "source", "track", "wbr", "area", "base", "col",
    "embed", "param",
];

fn rx(slot: &'static OnceLock<Option<Regex>>, pattern: &str) -> Option<&'static Regex> {
    slot.get_or_init(|| Regex::new(pattern).ok()).as_ref()
}
fn boiler_rx() -> Option<&'static Regex> {
    static R: OnceLock<Option<Regex>> = OnceLock::new();
    rx(
        &R,
        r"(?i)(?:cookie|consent|banner|popup|modal|newsletter|subscribe|advert|\bads?\b|sidebar|related|comment|share|social|breadcrumb|promo|sponsor|menu|toolbar|paywall|signup|login|widget|recommend)",
    )
}
fn main_rx() -> Option<&'static Regex> {
    static R: OnceLock<Option<Regex>> = OnceLock::new();
    rx(
        &R,
        r"(?i)(?:article|post|entry|content|story|main|body-text|news-body|text)",
    )
}
fn main_strict_rx() -> Option<&'static Regex> {
    static R: OnceLock<Option<Regex>> = OnceLock::new();
    rx(
        &R,
        r"(?i)(?:article[-_]?(?:body|content|text)|entry[-_]?content|post[-_]?(?:content|body)|story[-_]?body|news[-_]?body|main[-_]?content|content[-_]?body|articlebody)",
    )
}

// ------------------------------------------------------------------ tokenizer
enum Tok {
    Start(String, Vec<(String, String)>),
    End(String),
    Text(String),
    /// Content of `<script>` / `<style>`.
    Raw(String, Vec<(String, String)>, String),
}

fn unescape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(pos) = rest.find('&') {
        out.push_str(&rest[..pos]);
        let tail = &rest[pos + 1..];
        let decoded = tail.find(';').filter(|e| *e <= 10).and_then(|e| {
            let name = &tail[..e];
            let ch = match name {
                "amp" => Some('&'),
                "lt" => Some('<'),
                "gt" => Some('>'),
                "quot" => Some('"'),
                "apos" => Some('\''),
                "nbsp" => Some('\u{a0}'),
                "zwnj" => Some('\u{200c}'),
                "zwj" => Some('\u{200d}'),
                "ndash" => Some('–'),
                "mdash" => Some('—'),
                "hellip" => Some('…'),
                "laquo" => Some('«'),
                "raquo" => Some('»'),
                _ => name.strip_prefix('#').and_then(|n| {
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

fn is_ws(b: u8) -> bool {
    matches!(b, b' ' | b'\t' | b'\n' | b'\r' | 0x0c)
}

/// Parses attributes starting at `p` (just after the tag name). Returns the position after `>`.
fn parse_attrs(html: &str, mut p: usize) -> (Vec<(String, String)>, usize) {
    let b = html.as_bytes();
    let mut attrs = Vec::new();
    loop {
        while p < b.len() && (is_ws(b[p]) || b[p] == b'/') {
            p += 1;
        }
        if p >= b.len() {
            return (attrs, p);
        }
        if b[p] == b'>' {
            return (attrs, p + 1);
        }
        let s = p;
        while p < b.len() && !is_ws(b[p]) && !matches!(b[p], b'=' | b'>' | b'/') {
            p += 1;
        }
        let name = html[s..p].to_ascii_lowercase();
        while p < b.len() && is_ws(b[p]) {
            p += 1;
        }
        let mut value = String::new();
        if p < b.len() && b[p] == b'=' {
            p += 1;
            while p < b.len() && is_ws(b[p]) {
                p += 1;
            }
            if p < b.len() && (b[p] == b'"' || b[p] == b'\'') {
                let q = b[p];
                p += 1;
                let vs = p;
                while p < b.len() && b[p] != q {
                    p += 1;
                }
                value = unescape(&html[vs..p]);
                p = (p + 1).min(b.len());
            } else {
                let vs = p;
                while p < b.len() && !is_ws(b[p]) && b[p] != b'>' {
                    p += 1;
                }
                value = unescape(&html[vs..p]);
            }
        }
        if !name.is_empty() {
            attrs.push((name, value));
        }
    }
}

fn tokenize(html: &str) -> Vec<Tok> {
    let lower = html.to_ascii_lowercase();
    let b = html.as_bytes();
    let mut out = Vec::new();
    let (mut i, mut text_start) = (0usize, 0usize);
    while let Some(rel) = html[i..].find('<') {
        let lt = i + rel;
        let next = b.get(lt + 1).copied();
        let flush = |out: &mut Vec<Tok>, to: usize, from: usize| {
            if from < to {
                out.push(Tok::Text(unescape(&html[from..to])));
            }
        };
        match next {
            Some(b'!') if html[lt..].starts_with("<!--") => {
                flush(&mut out, lt, text_start);
                i = html[lt + 4..]
                    .find("-->")
                    .map_or(html.len(), |e| lt + 4 + e + 3);
                text_start = i;
            }
            Some(b'!') | Some(b'?') => {
                flush(&mut out, lt, text_start);
                i = html[lt..].find('>').map_or(html.len(), |e| lt + e + 1);
                text_start = i;
            }
            Some(b'/') if b.get(lt + 2).is_some_and(u8::is_ascii_alphabetic) => {
                flush(&mut out, lt, text_start);
                let s = lt + 2;
                let mut p = s;
                while p < b.len() && !is_ws(b[p]) && !matches!(b[p], b'>' | b'/') {
                    p += 1;
                }
                out.push(Tok::End(lower[s..p].to_owned()));
                i = html[p..].find('>').map_or(html.len(), |e| p + e + 1);
                text_start = i;
            }
            Some(c) if c.is_ascii_alphabetic() => {
                flush(&mut out, lt, text_start);
                let s = lt + 1;
                let mut p = s;
                while p < b.len() && !is_ws(b[p]) && !matches!(b[p], b'>' | b'/') {
                    p += 1;
                }
                let name = lower[s..p].to_owned();
                let (attrs, after) = parse_attrs(html, p);
                i = after;
                if name == "script" || name == "style" {
                    let close = format!("</{name}");
                    let end = lower[after..]
                        .find(&close)
                        .map_or(html.len(), |e| after + e);
                    out.push(Tok::Raw(name, attrs, html[after..end].to_owned()));
                    i = html[end..].find('>').map_or(html.len(), |e| end + e + 1);
                } else {
                    out.push(Tok::Start(name, attrs));
                }
                text_start = i;
            }
            _ => i = lt + 1,
        }
    }
    if text_start < html.len() {
        out.push(Tok::Text(unescape(&html[text_start..])));
    }
    out
}

// ------------------------------------------------------------------ page builder
#[derive(Default)]
struct Page {
    meta: HashMap<String, String>,
    title: String,
    h1: String,
    lang: String,
    canonical: String,
    jsonld: Vec<String>,
    time_attrs: Vec<String>,
    links: Vec<(String, String, bool)>,
    stack: Vec<(String, bool, bool)>,
    skip: usize,
    main_depth: usize,
    in_title: bool,
    in_h1: bool,
    a_href: Option<String>,
    a_text: String,
    a_main: bool,
    main_parts: String,
    all_parts: String,
}

fn attr<'a>(attrs: &'a [(String, String)], key: &str) -> Option<&'a str> {
    attrs
        .iter()
        .rev()
        .find(|(k, _)| k == key)
        .map(|(_, v)| v.as_str())
}
fn first_nonempty<'a>(items: &[Option<&'a str>]) -> &'a str {
    items
        .iter()
        .flatten()
        .copied()
        .find(|s| !s.is_empty())
        .unwrap_or("")
}
fn clip(s: &str, n: usize) -> String {
    s.chars().take(n).collect()
}

impl Page {
    fn add(&mut self, text: &str) {
        self.all_parts.push_str(text);
        if self.main_depth > 0 {
            self.main_parts.push_str(text);
        }
    }

    fn start(&mut self, tag: &str, attrs: &[(String, String)]) {
        let get = |k: &str| attr(attrs, k).unwrap_or("");
        if tag == "html" {
            self.lang = clip(get("lang"), 12);
        }
        if tag == "meta" {
            let key = first_nonempty(&[
                attr(attrs, "property"),
                attr(attrs, "name"),
                attr(attrs, "itemprop"),
            ])
            .to_lowercase();
            let content = get("content");
            if !key.is_empty() && !content.is_empty() {
                self.meta
                    .entry(key)
                    .or_insert_with(|| content.trim().to_owned());
            }
            return;
        }
        if tag == "link" && get("rel").to_lowercase().contains("canonical") {
            self.canonical = get("href").to_owned();
            return;
        }
        if tag == "title" {
            self.in_title = true;
        }
        if tag == "time" && !get("datetime").is_empty() {
            self.time_attrs.push(get("datetime").to_owned());
        }
        if VOID.contains(&tag) {
            if tag == "br" {
                self.add("\n");
            }
            return;
        }
        let ident = format!(
            "{} {} {} {}",
            get("class"),
            get("id"),
            get("role"),
            get("itemprop")
        );
        let hidden = attr(attrs, "hidden").is_some()
            || get("aria-hidden") == "true"
            || get("style")
                .replace(' ', "")
                .to_lowercase()
                .contains("display:none");
        let is_boiler = boiler_rx().is_some_and(|r| r.is_match(&ident))
            && !matches!(tag, "article" | "main" | "body" | "html")
            && !main_rx().is_some_and(|r| r.is_match(get("itemprop")))
            && !main_strict_rx().is_some_and(|r| r.is_match(&ident));
        let skipped = SKIP.contains(&tag) || hidden || is_boiler;
        let is_main = matches!(tag, "article" | "main")
            || get("itemprop").to_lowercase().contains("articlebody")
            || get("role") == "main";
        self.stack.push((tag.to_owned(), skipped, is_main));
        if skipped {
            self.skip += 1;
        }
        if is_main && self.skip == 0 {
            self.main_depth += 1;
        }
        if tag == "h1" && self.skip == 0 {
            self.in_h1 = true;
        }
        if tag == "a" && !get("href").is_empty() && self.skip == 0 {
            self.a_href = Some(get("href").to_owned());
            self.a_text.clear();
            self.a_main = self.main_depth > 0;
        }
        if BLOCK.contains(&tag) {
            self.add("\n");
        }
    }

    fn end(&mut self, tag: &str) {
        if tag == "title" {
            self.in_title = false;
        }
        if tag == "a" {
            if let Some(href) = self.a_href.take() {
                let label = clip(
                    &self.a_text.split_whitespace().collect::<Vec<_>>().join(" "),
                    140,
                );
                self.links.push((href, label, self.a_main));
            }
        }
        if tag == "h1" {
            self.in_h1 = false;
        }
        if VOID.contains(&tag) {
            return;
        }
        if let Some(i) = self.stack.iter().rposition(|(t, _, _)| t == tag) {
            for (_, skipped, is_main) in self.stack[i..].iter().rev() {
                if *skipped {
                    self.skip = self.skip.saturating_sub(1);
                }
                if *is_main && !*skipped {
                    self.main_depth = self.main_depth.saturating_sub(1);
                }
            }
            self.stack.truncate(i);
        }
        if BLOCK.contains(&tag) {
            self.add("\n");
        }
    }

    fn data(&mut self, data: &str) {
        if self.in_title {
            self.title.push_str(data);
            return;
        }
        if self.skip > 0 {
            return;
        }
        if self.in_h1 {
            self.h1.push_str(data);
        }
        if self.a_href.is_some() {
            self.a_text.push_str(data);
        }
        self.add(data);
    }
}

fn lines(text: &str) -> Vec<String> {
    text.split('\n')
        .map(|l| l.split_whitespace().collect::<Vec<_>>().join(" "))
        .filter(|l| !l.is_empty())
        .collect()
}

/// Drops menu / label lines: a content line is long enough or ends like a sentence. Exact
/// (case-insensitive) duplicates are removed.
fn keep_lines(lines: &[String], min_len: usize) -> String {
    let mut seen = HashSet::new();
    let mut out: Vec<&str> = Vec::new();
    for ln in lines {
        let key = ln.to_lowercase();
        if seen.contains(&key) {
            continue;
        }
        let n = ln.chars().count();
        let sentence_end = ln
            .chars()
            .last()
            .is_some_and(|c| matches!(c, '.' | '!' | '?' | '؟' | ':' | '۔'));
        if n >= min_len || (n >= 20 && sentence_end) {
            seen.insert(key);
            out.push(ln);
        }
    }
    out.join("\n")
}

fn crude_text(html: &str) -> String {
    let mut s = html.to_owned();
    for tag in [
        "script", "style", "noscript", "svg", "head", "nav", "footer",
    ] {
        if let Ok(r) = Regex::new(&format!(r"(?is)<{tag}\b.*?</{tag}>")) {
            s = r.replace_all(&s, " ").into_owned();
        }
    }
    if let Some(r) = {
        static R: OnceLock<Option<Regex>> = OnceLock::new();
        rx(&R, r"(?s)<[^>]+>")
    } {
        s = r.replace_all(&s, "\n").into_owned();
    }
    keep_lines(&lines(&unescape(&s)), 40)
}

fn truthy(v: &serde_json::Value) -> bool {
    use serde_json::Value as V;
    match v {
        V::Null => false,
        V::Bool(b) => *b,
        V::Number(n) => n.as_f64().is_some_and(|f| f != 0.0),
        V::String(s) => !s.is_empty(),
        V::Array(a) => !a.is_empty(),
        V::Object(o) => !o.is_empty(),
    }
}
fn as_text(v: &serde_json::Value) -> String {
    v.as_str().map_or_else(|| v.to_string(), str::to_owned)
}
fn name_of(v: &serde_json::Value) -> String {
    match v {
        serde_json::Value::Object(o) => o.get("name").map(as_text).unwrap_or_default(),
        other => as_text(other),
    }
}

#[derive(Default)]
struct LdMeta {
    date: Option<String>,
    modified: Option<String>,
    title: Option<String>,
    author: Option<String>,
    publisher: Option<String>,
}

fn jsonld_meta(blobs: &[String]) -> LdMeta {
    use serde_json::Value as V;
    let mut found = LdMeta::default();
    for raw in blobs {
        let Ok(data) = serde_json::from_str::<V>(raw) else {
            continue;
        };
        let mut stack = match data {
            V::Array(a) => a,
            other => vec![other],
        };
        while let Some(obj) = stack.pop() {
            match obj {
                V::Array(a) => stack.extend(a),
                V::Object(o) => {
                    stack.extend(
                        o.values()
                            .filter(|v| v.is_object() || v.is_array())
                            .cloned(),
                    );
                    let field = |k: &str| o.get(k).filter(|v| truthy(v));
                    if found.date.is_none() {
                        found.date = field("datePublished").map(as_text);
                    }
                    if found.modified.is_none() {
                        found.modified = field("dateModified").map(as_text);
                    }
                    if found.title.is_none() {
                        found.title = field("headline").map(as_text);
                    }
                    if found.author.is_none() {
                        found.author = field("author").map(|a| {
                            let first = match a {
                                V::Array(items) => items.first().unwrap_or(a),
                                other => other,
                            };
                            clip(&name_of(first), 80)
                        });
                    }
                    if found.publisher.is_none() {
                        found.publisher = field("publisher").map(|p| clip(&name_of(p), 80));
                    }
                }
                _ => {}
            }
        }
    }
    found
}

/// Extracts readable text, metadata and links from `html` fetched from `url`.
pub fn extract_html(html: &str, url: &str, today: Date) -> Extracted {
    let mut page = Page::default();
    for tok in tokenize(html) {
        match tok {
            Tok::Start(tag, attrs) => page.start(&tag, &attrs),
            Tok::End(tag) => page.end(&tag),
            Tok::Text(t) => page.data(&t),
            Tok::Raw(tag, attrs, content) => {
                if tag == "script"
                    && attr(&attrs, "type").is_some_and(|t| t.to_lowercase().contains("ld+json"))
                {
                    page.jsonld.push(content);
                }
            }
        }
    }
    let ld = jsonld_meta(&page.jsonld);
    let meta = |k: &str| page.meta.get(k).map(String::as_str);
    let main_text = keep_lines(&lines(&page.main_parts), 40);
    let mut text = if main_text.chars().count() >= 400 {
        main_text
    } else {
        keep_lines(&lines(&page.all_parts), 40)
    };
    if text.chars().count() < 200 {
        let crude = crude_text(html);
        if crude.chars().count() > text.chars().count() {
            text = crude;
        }
    }
    let title_raw = first_nonempty(&[
        meta("og:title"),
        meta("twitter:title"),
        ld.title.as_deref(),
        Some(page.h1.as_str()),
        Some(page.title.as_str()),
    ]);
    let title = clip(
        &title_raw.split_whitespace().collect::<Vec<_>>().join(" "),
        200,
    );
    let raw_date = first_nonempty(&[
        meta("article:published_time"),
        meta("og:article:published_time"),
        meta("datepublished"),
        meta("date"),
        meta("pubdate"),
        meta("publishdate"),
        meta("dc.date"),
        meta("dc.date.issued"),
        ld.date.as_deref(),
        page.time_attrs.first().map(String::as_str),
    ]);
    let date = parse_date(raw_date, today).or_else(|| date_from_url(url, today));
    let modified = parse_date(
        first_nonempty(&[
            meta("article:modified_time"),
            meta("og:updated_time"),
            ld.modified.as_deref(),
        ]),
        today,
    );
    let base = Url::parse(url).ok();
    let mut links: Vec<Link> = Vec::new();
    let mut seen = HashSet::new();
    for (href, label, in_main) in &page.links {
        let href = href.trim();
        let lower = href.to_lowercase();
        if href.is_empty()
            || ["#", "javascript:", "mailto:", "tel:", "data:"]
                .iter()
                .any(|p| lower.starts_with(p))
        {
            continue;
        }
        let Some(joined) = base.as_ref().and_then(|b| b.join(href).ok()) else {
            continue;
        };
        let mut absolute = joined.to_string();
        if let Some(pos) = absolute.find('#') {
            absolute.truncate(pos);
        }
        if !(absolute.starts_with("http://") || absolute.starts_with("https://"))
            || label.chars().count() < 3
            || !seen.insert(absolute.clone())
        {
            continue;
        }
        links.push(Link {
            url: absolute,
            text: label.clone(),
            main: *in_main,
        });
        if links.len() >= 80 {
            break;
        }
    }
    Extracted {
        title,
        publisher: clip(
            first_nonempty(&[
                meta("og:site_name"),
                meta("application-name"),
                ld.publisher.as_deref(),
            ])
            .trim(),
            80,
        ),
        date,
        modified,
        author: clip(
            first_nonempty(&[meta("author"), meta("article:author"), ld.author.as_deref()]).trim(),
            80,
        ),
        lang: if page.lang.is_empty() {
            clip(meta("og:locale").unwrap_or(""), 5)
        } else {
            page.lang.clone()
        },
        canonical: page.canonical.clone(),
        text,
        links,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn today() -> Date {
        Date::new(2026, 12, 12).unwrap()
    }
    const LONG: &str =
        "The council approved the new transport plan after a long debate about funding and routes.";

    fn page(body: &str) -> String {
        format!(
            r#"<html lang="fa-IR"><head><title> Site | Page </title>
<meta property="og:title" content="Transport plan approved">
<meta property="og:site_name" content="City News">
<meta name="author" content="Sara K">
<meta property="article:published_time" content="2026-03-14T10:00:00Z">
<link rel="canonical" href="https://news.example/a">
<script type="application/ld+json">{{"@type":"NewsArticle","dateModified":"2026-03-20","publisher":{{"name":"LD Pub"}}}}</script>
<style>p {{ color: red }}</style></head><body>{body}</body></html>"#
        )
    }

    #[test]
    fn extracts_metadata_and_main_text() {
        let html = page(&format!(
            r#"<nav><a href="/home">Home page link</a></nav><article><h1>Heading here</h1><p>{LONG}</p><p>{LONG} Again, with more words to pass.</p></article><footer>Copyright 2026 footer text that is long enough to be kept.</footer>"#
        ));
        let out = extract_html(&html, "https://news.example/a", today());
        assert_eq!(out.title, "Transport plan approved");
        assert_eq!(out.publisher, "City News");
        assert_eq!(out.author, "Sara K");
        assert_eq!(out.lang, "fa-IR");
        assert_eq!(out.canonical, "https://news.example/a");
        assert_eq!(out.date, Date::new(2026, 3, 14));
        assert_eq!(out.modified, Date::new(2026, 3, 20));
        assert!(out.text.contains("council approved"));
        assert!(!out.text.contains("Copyright"));
        assert!(!out.text.contains("color: red"));
        // nav links are skipped entirely
        assert!(out.links.is_empty());
    }

    #[test]
    fn boilerplate_hidden_and_scripts_are_dropped() {
        let html = format!(
            r#"<body><div class="cookie-banner">{LONG} cookie</div><div hidden>{LONG} hidden</div><div style="display: none">{LONG} styled</div><script>var x = "{LONG} script";</script><div id="story-body"><p>{LONG} visible</p><p>{LONG} more</p><p>{LONG} extra</p></div></body>"#
        );
        let out = extract_html(&html, "https://x.example/", today());
        assert!(out.text.contains("visible"));
        for bad in ["cookie", "hidden", "styled", "script"] {
            assert!(!out.text.contains(bad), "{bad} leaked: {}", out.text);
        }
    }

    #[test]
    fn short_menu_lines_and_duplicates_are_removed() {
        let html = format!(
            "<body><p>Home</p><p>{LONG}</p><p>{LONG}</p><p>Short sentence here.</p></body>"
        );
        let out = extract_html(&html, "https://x.example/", today());
        assert_eq!(out.text.matches("council approved").count(), 1);
        assert!(!out.text.contains("Home"));
        assert!(out.text.contains("Short sentence here."));
    }

    #[test]
    fn persian_text_entities_and_zwnj() {
        let html = "<body><p>گزارش تازه درباره قیمت طلا&zwnj;ها &amp; سکه در بازار امروز منتشر شد &#1604;</p></body>";
        let out = extract_html(html, "https://x.example/", today());
        assert!(out.text.contains("طلا\u{200c}ها & سکه"));
        assert!(out.text.contains('ل'));
    }

    #[test]
    fn links_are_resolved_deduped_and_filtered() {
        let html = format!(
            r##"<body><article><p>{LONG}</p><a href="/b#top">Next story</a><a href="/b">Next story again</a><a href="mailto:a@b.c">Mail us</a><a href="#x">Anchor</a><a href="javascript:void(0)">Script link</a><a href="https://o.example/p">ab</a><a href="https://o.example/q">Other site</a></article><a href="/c">Outside main</a></body>"##
        );
        let out = extract_html(&html, "https://x.example/dir/a", today());
        let urls: Vec<_> = out.links.iter().map(|l| (l.url.as_str(), l.main)).collect();
        assert_eq!(
            urls,
            vec![
                ("https://x.example/b", true),
                ("https://o.example/q", true),
                ("https://x.example/c", false)
            ]
        );
    }

    #[test]
    fn jsonld_supplies_missing_fields() {
        let html = r#"<head><script type="application/ld+json">[{"headline":"LD head","datePublished":"2026-01-02","author":[{"name":"Ali"}]}]</script></head><body></body>"#;
        let out = extract_html(html, "https://x.example/", today());
        assert_eq!(out.title, "LD head");
        assert_eq!(out.date, Date::new(2026, 1, 2));
        assert_eq!(out.author, "Ali");
    }

    #[test]
    fn date_falls_back_to_url_and_future_is_ignored() {
        let out = extract_html("<body></body>", "https://x.example/2025/07/04/a", today());
        assert_eq!(out.date, Date::new(2025, 7, 4));
        let html = r#"<meta property="article:published_time" content="2030-01-01">"#;
        assert_eq!(
            extract_html(html, "https://x.example/a", today()).date,
            None
        );
    }

    #[test]
    fn unclosed_head_uses_crude_fallback() {
        let html = format!(
            "<html><head><title>T</title><body><p>{LONG} one</p><p>{LONG} two</p></body></html>"
        );
        let out = extract_html(&html, "https://x.example/", today());
        assert!(out.text.contains("one"), "{}", out.text);
    }

    #[test]
    fn broken_and_hostile_input_never_panics() {
        for html in [
            "",
            "<",
            "<<<>>>",
            "<a href",
            "<a href=\"x",
            "<!--",
            "<script>",
            "</p></p>",
            "&",
            "&#xFFFFFFFF;",
            "<meta content=x><title>",
            "é<é",
            "<p é=é>é</p é>",
        ] {
            let _ = extract_html(html, "https://x.example/", today());
            let _ = extract_html(html, "not a url", today());
        }
    }

    #[test]
    fn title_falls_back_and_is_clipped() {
        let long = "w ".repeat(300);
        let out = extract_html(
            &format!("<title>{long}</title>"),
            "https://x.example/",
            today(),
        );
        assert_eq!(out.title.chars().count(), 200);
        let out = extract_html(
            "<h1>  Only   h1 </h1><title>Doc</title>",
            "https://x.example/",
            today(),
        );
        assert_eq!(out.title, "Only h1");
    }

    #[test]
    fn nested_main_depth_is_balanced() {
        let html = format!("<body><article><div><p>{LONG} inside</p></div></article><p>{LONG} outside tail text</p><article><p>{LONG} second</p></article></body>");
        let out = extract_html(&html, "https://x.example/", today());
        assert!(out.text.contains("inside") && out.text.contains("second"));
    }
}
