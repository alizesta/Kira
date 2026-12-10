use kira_news::feed::{parse_feed, plain_text};

const RSS: &str = r#"<?xml version="1.0"?><rss xmlns:media="http://search.yahoo.com/mrss/"><channel><title>x</title>
<item><title>Hello &amp; world</title><link>https://a.example/1</link>
<description><![CDATA[<p>Body <b>text</b> &amp; more <img src="https://a.example/i.png"></p>]]></description>
<pubDate>Wed, 09 Dec 2026 10:00:00 GMT</pubDate><media:thumbnail url="https://a.example/t.jpg"/></item>
<item><title>No link</title></item>
<item><title>Bad scheme</title><link>javascript:alert(1)</link></item>
</channel></rss>"#;

#[test]
fn rss_items_are_parsed_and_unsafe_ones_dropped() {
    let items = parse_feed(RSS.as_bytes(), 10, false, None);
    assert_eq!(items.len(), 1);
    assert_eq!(items[0].title, "Hello & world");
    assert_eq!(items[0].url, "https://a.example/1");
    assert_eq!(items[0].summary, "Body text & more");
    assert_eq!(items[0].image_url, "https://a.example/t.jpg");
    assert!(items[0].published_at.contains("2026"));
}

#[test]
fn atom_uses_the_alternate_link() {
    let atom = r#"<feed xmlns="http://www.w3.org/2005/Atom"><entry><title>T</title>
<link rel="self" href="https://a.example/self"/><link rel="alternate" href="https://a.example/page"/>
<summary>S</summary><updated>2026-12-09T10:00:00Z</updated></entry></feed>"#;
    let items = parse_feed(atom.as_bytes(), 10, false, None);
    assert_eq!(items[0].url, "https://a.example/page");
    assert_eq!(items[0].summary, "S");
}

#[test]
fn dtd_entities_oversize_and_garbage_yield_nothing() {
    let evil = r#"<?xml version="1.0"?><!DOCTYPE x [<!ENTITY a "b">]><rss><channel><item><title>t</title><link>https://a.example</link></item></channel></rss>"#;
    assert!(parse_feed(evil.as_bytes(), 10, false, None).is_empty());
    assert!(parse_feed(&vec![b'a'; 1_000_001], 10, false, None).is_empty());
    assert!(parse_feed(b"<rss><item><title>x", 10, false, None).is_empty());
}

#[test]
fn google_news_strips_the_publisher_suffix_and_the_repeated_description() {
    let g = r#"<rss><channel><item><title>Big news - Reuters</title><link>https://n.example/a</link>
<description>&lt;a&gt;Big news&lt;/a&gt;</description><source url="https://reuters.com">Reuters</source></item></channel></rss>"#;
    let i = parse_feed(g.as_bytes(), 10, true, None);
    assert_eq!(i[0].title, "Big news");
    assert_eq!(i[0].publisher, "Reuters");
    assert!(i[0].summary.is_empty());
}

#[test]
fn health_filter_keeps_only_matching_entries() {
    let x = r#"<rss><channel>
<item><title>Vaccine study</title><link>https://a.example/1</link></item>
<item><title>Football</title><link>https://a.example/2</link></item></channel></rss>"#;
    let keep = |t: &str| t.to_lowercase().contains("vaccine");
    let i = parse_feed(x.as_bytes(), 10, false, Some(&keep));
    assert_eq!(i.len(), 1);
    assert_eq!(plain_text("a <b>b</b>  c", 3), "a b");
}
