//! RSS 2.0 / Atom parsing. Input is untrusted: bounded size, no DTD or entity declarations,
//! malformed XML yields no items, and nothing here performs network access.
use quick_xml::events::Event;
use quick_xml::Reader;

pub const MAX_FEED_BYTES: usize = 1_000_000;
const MAX_ENTRIES: usize = 30;

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct FeedItem {
    pub title: String,
    pub summary: String,
    pub image_url: String,
    pub url: String,
    pub published_at: String,
    /// Publisher named by the feed entry itself (Google News), else empty.
    pub publisher: String,
}

#[derive(Default)]
struct Entry {
    title: String,
    link_text: String,
    atom_alternate: String,
    atom_any: String,
    id: String,
    encoded: String,
    description: String,
    summary: String,
    content: String,
    subtitle: String,
    published: String,
    publisher: String,
    image: String,
}

fn local(name: &[u8]) -> String {
    let s = String::from_utf8_lossy(name).to_lowercase();
    s.rsplit(':').next().unwrap_or("").to_owned()
}

/// Tags removed, common entities decoded, whitespace collapsed, length capped.
pub fn plain_text(html: &str, limit: usize) -> String {
    let mut out = String::with_capacity(html.len().min(limit * 2));
    let mut in_tag = false;
    for c in html.chars() {
        match c {
            '<' => {
                in_tag = true;
                out.push(' ');
            }
            '>' if in_tag => in_tag = false,
            _ if !in_tag => out.push(c),
            _ => {}
        }
    }
    let decoded = out
        .replace("&nbsp;", " ")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&#x27;", "'")
        .replace("&amp;", "&");
    decoded
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .chars()
        .take(limit)
        .collect::<String>()
        .trim()
        .to_owned()
}

fn first_img_src(html: &str) -> String {
    let lower = html.to_lowercase();
    let Some(i) = lower.find("<img") else {
        return String::new();
    };
    let rest = &html[i..];
    let rest_lower = &lower[i..];
    for attr in ["src=", "data-src="] {
        if let Some(p) = rest_lower.find(attr) {
            let after = &rest[p + attr.len()..];
            if let Some(q) = after.chars().next().filter(|c| *c == '"' || *c == '\'') {
                if let Some(end) = after[1..].find(q) {
                    return after[1..1 + end].trim().to_owned();
                }
            }
        }
    }
    String::new()
}

fn http_url(v: &str) -> bool {
    (v.starts_with("https://") || v.starts_with("http://")) && v.len() <= 1500
}

fn attr(e: &quick_xml::events::BytesStart<'_>, name: &str) -> String {
    e.attributes()
        .flatten()
        .find(|a| local(a.key.as_ref()) == name)
        .map(|a| String::from_utf8_lossy(&a.value).trim().to_owned())
        .unwrap_or_default()
}

fn note_image(entry: &mut Entry, tag: &str, e: &quick_xml::events::BytesStart<'_>) {
    if !entry.image.is_empty() {
        return;
    }
    let ty = attr(e, "type").to_lowercase();
    let url = match tag {
        "thumbnail" => {
            let u = attr(e, "url");
            if u.is_empty() {
                attr(e, "href")
            } else {
                u
            }
        }
        "content"
            if attr(e, "medium").eq_ignore_ascii_case("image") || ty.starts_with("image/") =>
        {
            attr(e, "url")
        }
        "enclosure" if ty.starts_with("image/") => attr(e, "url"),
        _ => String::new(),
    };
    if http_url(&url) {
        entry.image = url;
    }
}

/// `google_news`: titles end with " - Publisher" and the description only repeats the headline.
/// `health_filter`: keep only entries whose text matches `health_terms`.
pub fn parse_feed_detailed(
    xml: &[u8],
    limit: usize,
    google_news: bool,
    health_filter: Option<&dyn Fn(&str) -> bool>,
) -> Result<Vec<FeedItem>, &'static str> {
    if xml.is_empty() { return Err("empty_document"); }
    if xml.len() > MAX_FEED_BYTES { return Err("document_too_large"); }
    let upper: Vec<u8> = xml
        .iter()
        .filter(|b| **b != 0)
        .map(u8::to_ascii_uppercase)
        .collect();
    let has = |needle: &[u8]| upper.windows(needle.len()).any(|w| w == needle);
    if has(b"<!DOCTYPE") || has(b"<!ENTITY") {
        return Err("unsafe_xml_declaration");
    }
    let mut reader = Reader::from_reader(xml);
    let mut stack: Vec<String> = Vec::new();
    let mut current: Option<Entry> = None;
    let mut entries: Vec<Entry> = Vec::new();
    let mut root: Option<String> = None;
    let mut buf = Vec::new();
    loop {
        let event = match reader.read_event_into(&mut buf) {
            Ok(e) => e,
            Err(_) => return Err("malformed_xml"),
        };
        match event {
            Event::Eof => {
                if !stack.is_empty() || current.is_some() {
                    return Err("malformed_xml");
                }
                break;
            },
            Event::Start(e) => {
                let tag = local(e.name().as_ref());
                if stack.is_empty() && root.is_none() { root = Some(tag.clone()); }
                if tag == "item" || tag == "entry" {
                    current = Some(Entry::default());
                } else if let Some(c) = current.as_mut() {
                    note_image(c, &tag, &e);
                    if tag == "link" {
                        let (href, rel) = (attr(&e, "href"), attr(&e, "rel"));
                        if !href.is_empty() {
                            if rel.is_empty() || rel == "alternate" {
                                c.atom_alternate = href;
                            } else if c.atom_any.is_empty() && rel != "enclosure" {
                                c.atom_any = href;
                            }
                        }
                    }
                }
                stack.push(tag);
            }
            Event::Empty(e) => {
                let tag = local(e.name().as_ref());
                if stack.is_empty() && root.is_none() { root = Some(tag.clone()); }
                if let Some(c) = current.as_mut() {
                    note_image(c, &tag, &e);
                    if tag == "link" {
                        let (href, rel) = (attr(&e, "href"), attr(&e, "rel"));
                        if !href.is_empty() {
                            if rel.is_empty() || rel == "alternate" {
                                c.atom_alternate = href;
                            } else if c.atom_any.is_empty() && rel != "enclosure" {
                                c.atom_any = href;
                            }
                        }
                    }
                }
            }
            Event::End(e) => {
                let tag = local(e.name().as_ref());
                stack.pop();
                if tag == "item" || tag == "entry" {
                    if let Some(c) = current.take() {
                        entries.push(c);
                        if entries.len() >= MAX_ENTRIES {
                            break;
                        }
                    }
                }
            }
            Event::Text(t) => {
                if let (Some(c), Some(tag)) = (current.as_mut(), stack.last()) {
                    let text = t.unescape().map(|v| v.into_owned()).unwrap_or_default();
                    push_text(c, tag, &text);
                }
            }
            Event::CData(t) => {
                if let (Some(c), Some(tag)) = (current.as_mut(), stack.last()) {
                    push_text(c, tag, &String::from_utf8_lossy(&t.into_inner()));
                }
            }
            _ => {}
        }
        buf.clear();
    }
    if !matches!(root.as_deref(), Some("rss" | "feed")) {
        return Err("unsupported_feed_format");
    }
    Ok(entries
        .into_iter()
        .take(limit.clamp(1, MAX_ENTRIES))
        .filter_map(|c| finish(c, google_news, health_filter))
        .collect())
}

/// Compatibility parser for callers that intentionally treat malformed feeds as empty.
pub fn parse_feed(xml: &[u8], limit: usize, google_news: bool, health_filter: Option<&dyn Fn(&str) -> bool>) -> Vec<FeedItem> {
    parse_feed_detailed(xml, limit, google_news, health_filter).unwrap_or_default()
}

fn push_text(c: &mut Entry, tag: &str, text: &str) {
    let slot = match tag {
        "title" => &mut c.title,
        "link" => &mut c.link_text,
        "guid" | "id" => &mut c.id,
        "encoded" => &mut c.encoded,
        "description" => &mut c.description,
        "summary" => &mut c.summary,
        "content" => &mut c.content,
        "subtitle" => &mut c.subtitle,
        "pubdate" | "published" | "updated" | "date" | "created" => &mut c.published,
        "source" => &mut c.publisher,
        _ => return,
    };
    if tag == "pubdate" || tag == "published" {
        slot.clear();
    }
    if slot.len() < 200_000 {
        slot.push_str(text);
    }
}

fn finish(
    c: Entry,
    google_news: bool,
    health_filter: Option<&dyn Fn(&str) -> bool>,
) -> Option<FeedItem> {
    let mut title = plain_text(&c.title, 240);
    let link = [&c.atom_alternate, &c.link_text, &c.atom_any, &c.id]
        .into_iter()
        .map(|s| s.trim())
        .find(|s| http_url(s))?
        .to_owned();
    let raw = [
        &c.encoded,
        &c.description,
        &c.summary,
        &c.content,
        &c.subtitle,
    ]
    .into_iter()
    .find(|s| !s.trim().is_empty())
    .cloned()
    .unwrap_or_default();
    let mut summary = plain_text(&raw, 900);
    let mut image = if http_url(&c.image) {
        c.image.clone()
    } else {
        let img = first_img_src(&raw);
        if http_url(&img) {
            img
        } else {
            String::new()
        }
    };
    let mut publisher = String::new();
    if google_news {
        publisher = plain_text(&c.publisher, 80);
        if !publisher.is_empty() {
            let suffix = format!(" - {publisher}");
            if let Some(t) = title.strip_suffix(&suffix) {
                title = t.trim_end().to_owned();
            }
        }
        summary.clear();
        image.clear();
    }
    if title.is_empty() {
        return None;
    }
    if let Some(keep) = health_filter {
        if !keep(&format!("{title} {summary}")) {
            return None;
        }
    }
    Some(FeedItem {
        title,
        summary,
        image_url: image,
        url: link,
        published_at: c.published.trim().to_owned(),
        publisher,
    })
}


#[cfg(test)]
mod detailed_parse_tests {
    use super::parse_feed_detailed;

    #[test]
    fn distinguishes_valid_empty_feed_from_malformed_and_unsafe_xml() {
        let empty = br#"<rss><channel></channel></rss>"#;
        assert!(parse_feed_detailed(empty, 6, false, None).unwrap().is_empty());
        assert_eq!(parse_feed_detailed(b"<rss><channel>", 6, false, None), Err("malformed_xml"));
        assert_eq!(parse_feed_detailed(b"<!DOCTYPE rss><rss/>", 6, false, None), Err("unsafe_xml_declaration"));
        assert_eq!(parse_feed_detailed(b"", 6, false, None), Err("empty_document"));
        assert_eq!(parse_feed_detailed(b"<html/>", 6, false, None), Err("unsupported_feed_format"));
    }
}
