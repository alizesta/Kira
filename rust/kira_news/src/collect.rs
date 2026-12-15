//! Collects a character's curated feeds concurrently; one dead feed never blocks the others.
use crate::feed::{parse_feed_detailed, FeedItem};
use crate::fetch::{fetch, Guard, MAX_FEED_FETCH_BYTES};
use crate::sources::{for_character, is_health_text, Source};
use crate::store::{NewItem, SourceEvidence, SourceHealth};
use crate::identity::{compatible_categories, publisher_key, same_story};
use crate::store::{canonical_url, published_epoch};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

const WORKERS: usize = 6;
const PER_FEED: usize = 6;
const GAME_WORDS: &[&str] = &[
    "gaming", "video game", "video games", "game industry", "esport", "esports",
    "steam", "playstation", "xbox", "nintendo", "epic games", "valve", "videogame",
];

#[derive(Clone, Debug, Default)]
pub struct CollectionReport {
    pub items: Vec<NewItem>,
    pub errors: Vec<String>,
    pub sources: Vec<SourceHealth>,
}

pub fn is_gaming_news(title: &str, summary: &str) -> bool {
    let t = format!("{title} {summary}").to_lowercase();
    GAME_WORDS.iter().any(|w| t.match_indices(w).any(|(i, _)| {
        let before = t[..i].chars().next_back().is_none_or(|c| !c.is_alphanumeric());
        let after = t[i + w.len()..].chars().next().is_none_or(|c| !c.is_alphanumeric());
        before && after
    }))
}

fn to_item(s: &Source, f: FeedItem) -> NewItem {
    let source_label = if s.is_google() && !f.publisher.is_empty() {
        format!("{} (Google News)", f.publisher)
    } else { s.display_label() };
    NewItem {
        title: f.title, summary: f.summary, url: f.url, image_url: f.image_url,
        supporting_sources: vec![SourceEvidence {
            url: f.url.clone(),
            source_label: source_label.clone(),
            publisher_key: publisher_key(&source_label, &f.url),
            published_at: f.published_at.clone(),
        }],
        published_at: f.published_at, category: s.category.to_owned(), source_label,
        ..Default::default()
    }
}

fn safe_error_code(error: &str) -> String {
    if matches!(error, "empty_document" | "document_too_large" | "unsafe_xml_declaration" | "malformed_xml" | "unsupported_feed_format") {
        return error.to_owned();
    }
    if matches!(error, "offline" | "unsupported_scheme" | "port_not_allowed" | "address is not allowed"
        | "timeout" | "unreachable" | "bad_redirect" | "too_many_redirects" | "read_failed" | "too_large") {
        return error.replace(' ', "_");
    }
    if let Some(code) = error.strip_prefix("http_") {
        if code.len() <= 3 && code.chars().all(|c| c.is_ascii_digit()) { return format!("http_{code}"); }
    }
    "fetch_failed".into()
}

fn load(s: &Source, guard: Guard, attempted_at: f64) -> (Vec<NewItem>, SourceHealth, Option<String>) {
    let started = Instant::now();
    let result = (|| {
        let body = fetch(&s.feed_url(), guard, MAX_FEED_FETCH_BYTES, Duration::from_secs(7))?;
        let health: &dyn Fn(&str) -> bool = &is_health_text;
        parse_feed_detailed(&body, PER_FEED, s.is_google(), s.health_filter.then_some(health))
            .map_err(str::to_owned)
    })();
    let elapsed = started.elapsed().as_millis().min(u64::MAX as u128) as u64;
    let key = format!("{}::{}", s.category, s.label);
    match result {
        Ok(feed_items) => {
            let count = feed_items.len();
            let status = if count == 0 { "empty" } else { "success" };
            let items = feed_items.into_iter().map(|item| to_item(s, item)).collect();
            (items, SourceHealth {
                source_key: key, source_label: s.display_label(), status: status.into(),
                last_attempt_at: attempted_at, last_success_at: attempted_at,
                item_count: count, duration_ms: elapsed, error_code: String::new(),
            }, None)
        }
        Err(error) => {
            let code = safe_error_code(&error);
            let status = if matches!(code.as_str(), "empty_document" | "document_too_large"
                | "unsafe_xml_declaration" | "malformed_xml" | "unsupported_feed_format") { "parse_error" } else { "fetch_error" };
            let label = s.display_label();
            (Vec::new(), SourceHealth {
                source_key: key, source_label: label.clone(), status: status.into(),
                last_attempt_at: attempted_at, last_success_at: 0.0, item_count: 0,
                duration_ms: elapsed, error_code: code.clone(),
            }, Some(format!("{label}: {code}")))
        }
    }
}

/// Collapse repeated observations into one candidate while retaining every source record.
pub fn deduplicate_story_items(mut items: Vec<NewItem>) -> Vec<NewItem> {
    // Worker completion order is nondeterministic; normalize the candidate order before grouping.
    items.sort_by(|a, b| {
        a.category.cmp(&b.category)
            .then_with(|| published_epoch(&a.published_at).unwrap_or(0.0)
                .total_cmp(&published_epoch(&b.published_at).unwrap_or(0.0)))
            .then_with(|| canonical_url(&a.url).0.cmp(&canonical_url(&b.url).0))
            .then_with(|| a.title.cmp(&b.title))
    });
    let mut grouped: Vec<NewItem> = Vec::new();
    for mut item in items {
        if item.supporting_sources.is_empty() {
            item.supporting_sources.push(SourceEvidence {
                url: item.url.clone(),
                source_label: item.source_label.clone(),
                publisher_key: publisher_key(&item.source_label, &item.url),
                published_at: item.published_at.clone(),
            });
        }
        if let Some(existing) = grouped.iter_mut().find(|candidate| compatible_categories(
            &candidate.category, &item.category
        ) && same_story(
            &candidate.title, &candidate.url, &candidate.published_at,
            &item.title, &item.url, &item.published_at,
        )) {
            for evidence in item.supporting_sources.drain(..) {
                if !existing.supporting_sources.iter().any(|known| known.url == evidence.url) {
                    existing.supporting_sources.push(evidence);
                }
            }
            let old_time = published_epoch(&existing.published_at).unwrap_or(0.0);
            let new_time = published_epoch(&item.published_at).unwrap_or(0.0);
            if new_time > old_time {
                existing.title = item.title;
                existing.summary = item.summary;
                existing.url = item.url;
                existing.published_at = item.published_at;
                existing.source_label = item.source_label;
                if !item.image_url.is_empty() { existing.image_url = item.image_url; }
            }
        } else {
            grouped.push(item);
        }
    }
    grouped
}

pub fn collect_character_detailed(character: &str, guard: Guard, attempted_at: f64) -> CollectionReport {
    let queue = Arc::new(Mutex::new(for_character(character)));
    let out: Arc<Mutex<CollectionReport>> = Arc::default();
    let handles: Vec<_> = (0..WORKERS).map(|_| {
        let (queue, out) = (queue.clone(), out.clone());
        std::thread::spawn(move || loop {
            let next = queue.lock().ok().and_then(|mut q| q.pop());
            let Some(source) = next else { break };
            let (items, health, error) = load(source, guard, attempted_at);
            if let Ok(mut report) = out.lock() {
                report.items.extend(items);
                report.sources.push(health);
                if let Some(error) = error { report.errors.push(error); }
            }
        })
    }).collect();
    for worker in handles { let _ = worker.join(); }
    let mut report = out.lock().map(|value| value.clone()).unwrap_or_default();
    if character == "ren" { report.items.retain(|item| !is_gaming_news(&item.title, &item.summary)); }
    report.items = deduplicate_story_items(report.items);
    report
}

pub fn collect_character(character: &str, guard: Guard) -> (Vec<NewItem>, Vec<String>) {
    let now = SystemTime::now().duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_secs_f64()).unwrap_or(0.0);
    let report = collect_character_detailed(character, guard, now);
    (report.items, report.errors)
}

pub fn collect_sources(sources: &[Source], guard: Guard) -> (Vec<NewItem>, Vec<String>) {
    let mut items = Vec::new();
    let mut errors = Vec::new();
    for source in sources {
        let now = SystemTime::now().duration_since(UNIX_EPOCH)
            .map(|duration| duration.as_secs_f64()).unwrap_or(0.0);
        let (mut loaded, _, error) = load(source, guard, now);
        items.append(&mut loaded);
        if let Some(error) = error { errors.push(error); }
    }
    (items, errors)
}


#[cfg(test)]
mod source_outcome_tests {
    use super::collect_character_detailed;
    use crate::fetch::Guard;
    use crate::sources::for_character;

    #[test]
    fn offline_refresh_records_a_sanitized_failure_for_every_configured_source() {
        let expected = for_character("kira").len();
        let report = collect_character_detailed("kira", Guard::offline(), 1_800_000_000.0);
        assert_eq!(report.sources.len(), expected);
        assert_eq!(report.errors.len(), expected);
        assert!(report.items.is_empty());
        assert!(report.sources.iter().all(|source| {
            source.status == "fetch_error"
                && source.error_code == "offline"
                && source.last_attempt_at == 1_800_000_000.0
                && source.item_count == 0
        }));
        assert!(report.errors.iter().all(|error| !error.contains("https://")));
    }
}


#[cfg(test)]
mod story_dedup_tests {
    use super::deduplicate_story_items;
    use crate::store::{NewItem, SourceEvidence};

    fn item(title: &str, url: &str, publisher: &str, published: &str) -> NewItem {
        NewItem {
            title: title.into(), summary: format!("Summary: {title}"), url: url.into(),
            source_label: publisher.into(), published_at: published.into(),
            supporting_sources: vec![SourceEvidence {
                url: url.into(), source_label: publisher.into(),
                publisher_key: publisher.to_lowercase(), published_at: published.into(),
            }],
            ..Default::default()
        }
    }

    #[test]
    fn groups_syndicated_title_variants_but_preserves_each_source_record() {
        let grouped = deduplicate_story_items(vec![
            item("OpenAI launches a major new model today", "https://a.example/one", "Publisher A", "2026-12-15T10:00:00Z"),
            item("OpenAI launches major new model today!", "https://b.example/two", "Publisher B", "2026-12-15T11:00:00Z"),
        ]);
        assert_eq!(grouped.len(), 1);
        assert_eq!(grouped[0].supporting_sources.len(), 2);
        assert_eq!(grouped[0].url, "https://b.example/two");
    }

    #[test]
    fn does_not_merge_identical_titles_across_unrelated_categories() {
        let mut economy = item("Government announces new policy for energy market",
            "https://a.example/one", "A", "2026-12-15T10:00:00Z");
        economy.category = "economy".into();
        let mut health = item("Government announces new policy for energy market",
            "https://b.example/two", "B", "2026-12-15T10:00:00Z");
        health.category = "health".into();
        assert_eq!(deduplicate_story_items(vec![economy, health]).len(), 2);
    }

    #[test]
    fn keeps_unrelated_similar_stories_separate_and_is_idempotent() {
        let items = vec![
            item("Government announces new policy for energy market", "https://a.example/one", "A", "2026-12-15T10:00:00Z"),
            item("Government announces new policy for education system", "https://b.example/two", "B", "2026-12-15T10:00:00Z"),
        ];
        let grouped = deduplicate_story_items(items);
        assert_eq!(grouped.len(), 2);
        assert_eq!(deduplicate_story_items(grouped.clone()).len(), 2);
    }
}
