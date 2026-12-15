//! Collects a character's curated feeds concurrently; one dead feed never blocks the others.
use crate::feed::{parse_feed_detailed, FeedItem};
use crate::fetch::{fetch_conditional, FetchOutcome, FetchValidators, Guard, MAX_FEED_FETCH_BYTES};
use crate::sources::{for_character, is_health_text, Source};
use crate::store::{NewItem, SourceEvidence, SourceHealth};
use crate::identity::{compatible_categories, publisher_key, same_story};
use crate::store::{canonical_url, published_epoch};
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex, OnceLock};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

const WORKERS: usize = 6;
const PER_FEED: usize = 6;
const MAX_GLOBAL_FETCHES: usize = 6;
const FEED_DEADLINE: Duration = Duration::from_secs(18);
const FETCH_ATTEMPT_TIMEOUT: Duration = Duration::from_secs(8);
static GLOBAL_FETCH_SLOTS: OnceLock<(Mutex<usize>, Condvar)> = OnceLock::new();

const MAX_CACHE_ENTRIES: usize = 32;
const MAX_CACHE_BYTES: usize = 8_000_000;

#[derive(Clone)]
struct CachedFeed {
    body: Vec<u8>,
    validators: FetchValidators,
}

#[derive(Default)]
struct FeedCache {
    entries: HashMap<String, CachedFeed>,
    bytes: usize,
}

static FEED_CACHE: OnceLock<Mutex<FeedCache>> = OnceLock::new();

#[derive(Clone, Default)]
pub struct CancellationToken {
    cancelled: Arc<AtomicBool>,
}

impl CancellationToken {
    pub fn cancel(&self) {
        self.cancelled.store(true, Ordering::Release);
    }

    pub fn is_cancelled(&self) -> bool {
        self.cancelled.load(Ordering::Acquire)
    }

    pub fn as_atomic(&self) -> &AtomicBool {
        &self.cancelled
    }
}

fn cached_feed(key: &str) -> Option<CachedFeed> {
    FEED_CACHE.get_or_init(|| Mutex::new(FeedCache::default()))
        .lock().ok()?.entries.get(key).cloned()
}

fn cache_feed(key: &str, body: Vec<u8>, validators: FetchValidators) {
    let cache = FEED_CACHE.get_or_init(|| Mutex::new(FeedCache::default()));
    let Ok(mut cache) = cache.lock() else { return };
    if let Some(previous) = cache.entries.remove(key) {
        cache.bytes = cache.bytes.saturating_sub(previous.body.len());
    }
    if validators.etag.is_none() && validators.last_modified.is_none()
        || body.len() > MAX_CACHE_BYTES
    {
        return;
    }
    while cache.entries.len() >= MAX_CACHE_ENTRIES
        || cache.bytes.saturating_add(body.len()) > MAX_CACHE_BYTES
    {
        let Some(oldest_key) = cache.entries.keys().next().cloned() else { break };
        if let Some(oldest) = cache.entries.remove(&oldest_key) {
            cache.bytes = cache.bytes.saturating_sub(oldest.body.len());
        }
    }
    cache.bytes = cache.bytes.saturating_add(body.len());
    cache.entries.insert(key.to_owned(), CachedFeed { body, validators });
}

struct FetchPermit;

impl FetchPermit {
    fn acquire(deadline: Instant, cancellation: &CancellationToken) -> Result<Self, String> {
        let (active, wake) = GLOBAL_FETCH_SLOTS.get_or_init(|| (Mutex::new(0), Condvar::new()));
        let mut count = active.lock().map_err(|_| "fetch_limiter_poisoned".to_owned())?;
        loop {
            if cancellation.is_cancelled() {
                return Err("cancelled".to_owned());
            }
            if *count < MAX_GLOBAL_FETCHES {
                *count += 1;
                return Ok(Self);
            }
            let remaining = deadline.saturating_duration_since(Instant::now());
            if remaining.is_zero() {
                return Err("fetch_capacity_timeout".to_owned());
            }
            let (next, wait) = wake
                .wait_timeout(count, remaining.min(Duration::from_millis(100)))
                .map_err(|_| "fetch_limiter_poisoned".to_owned())?;
            count = next;
            if wait.timed_out()
                && Instant::now() >= deadline
                && *count >= MAX_GLOBAL_FETCHES
            {
                return Err("fetch_capacity_timeout".to_owned());
            }
        }
    }
}

impl Drop for FetchPermit {
    fn drop(&mut self) {
        if let Some((active, wake)) = GLOBAL_FETCH_SLOTS.get() {
            if let Ok(mut count) = active.lock() {
                *count = count.saturating_sub(1);
                wake.notify_one();
            }
        }
    }
}

fn retryable_fetch_error(error: &str) -> bool {
    if matches!(error, "timeout" | "unreachable" | "read_failed") {
        return true;
    }
    error
        .strip_prefix("http_")
        .and_then(|code| code.parse::<u16>().ok())
        .is_some_and(|code| matches!(code, 408 | 425 | 429) || (500..=599).contains(&code))
}

fn retry_delay(source_key: &str, attempt: u32) -> Duration {
    // Stable per-source jitter spreads retries without introducing a random dependency.
    let hash = source_key.bytes().fold(0xcbf29ce484222325_u64, |state, byte| {
        (state ^ byte as u64).wrapping_mul(0x100000001b3)
    });
    Duration::from_millis(100 + hash.rotate_left(attempt) % 201 + attempt as u64 * 100)
}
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
        title: f.title, summary: f.summary, url: f.url.clone(), image_url: f.image_url,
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
        | "timeout" | "unreachable" | "bad_redirect" | "too_many_redirects" | "read_failed" | "too_large"
        | "fetch_capacity_timeout" | "fetch_limiter_poisoned" | "cache_miss_304" | "cancelled") {
        return error.replace(' ', "_");
    }
    if let Some(code) = error.strip_prefix("http_") {
        if code.len() <= 3 && code.chars().all(|c| c.is_ascii_digit()) { return format!("http_{code}"); }
    }
    "fetch_failed".into()
}

fn load(s: &Source, guard: Guard, attempted_at: f64, cancellation: &CancellationToken) -> (Vec<NewItem>, SourceHealth, Option<String>) {
    let started = Instant::now();
    let deadline = started + FEED_DEADLINE;
    let source_key = format!("{}::{}", s.category, s.label);
    let mut result = None;
    for attempt in 0..=1 {
        if cancellation.is_cancelled() {
            result = Some(Err("cancelled".to_owned()));
            break;
        }
        let fetched = (|| {
            let feed_url = s.feed_url();
            let cached = cached_feed(&feed_url);
            let validators = cached.as_ref().map(|entry| entry.validators.clone());
            let outcome = {
                let _permit = FetchPermit::acquire(deadline, cancellation)?;
                let remaining = deadline.saturating_duration_since(Instant::now());
                if remaining.is_zero() {
                    return Err("timeout".to_owned());
                }
                fetch_conditional(
                    &feed_url,
                    guard,
                    MAX_FEED_FETCH_BYTES,
                    remaining.min(FETCH_ATTEMPT_TIMEOUT),
                    validators.as_ref(),
                )?
            };
            if cancellation.is_cancelled() {
                return Err("cancelled".to_owned());
            }
            let body = match outcome {
                FetchOutcome::NotModified => cached
                    .map(|entry| entry.body)
                    .ok_or_else(|| "cache_miss_304".to_owned())?,
                FetchOutcome::Modified { body, validators } => {
                    cache_feed(&feed_url, body.clone(), validators);
                    body
                }
            };
            let health: &dyn Fn(&str) -> bool = &is_health_text;
            parse_feed_detailed(&body, PER_FEED, s.is_google(), s.health_filter.then_some(health))
                .map_err(str::to_owned)
        })();
        match fetched {
            Err(error) if attempt == 0 && !cancellation.is_cancelled() && retryable_fetch_error(&error) => {
                let delay = retry_delay(&source_key, attempt);
                if Instant::now() + delay < deadline {
                    std::thread::sleep(delay);
                    continue;
                }
                result = Some(Err(error));
                break;
            }
            other => {
                result = Some(other);
                break;
            }
        }
    }
    let result = result.unwrap_or_else(|| Err("timeout".to_owned()));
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
            let status = if code == "cancelled" {
                "cancelled"
            } else if matches!(code.as_str(), "empty_document" | "document_too_large"
                | "unsafe_xml_declaration" | "malformed_xml" | "unsupported_feed_format") {
                "parse_error"
            } else {
                "fetch_error"
            };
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
    collect_character_detailed_cancellable(character, guard, attempted_at, &CancellationToken::default())
}

pub fn collect_character_detailed_cancellable(
    character: &str,
    guard: Guard,
    attempted_at: f64,
    cancellation: &CancellationToken,
) -> CollectionReport {
    let queue = Arc::new(Mutex::new(for_character(character)));
    let out: Arc<Mutex<CollectionReport>> = Arc::default();
    let handles: Vec<_> = (0..WORKERS).map(|_| {
        let (queue, out, cancellation) = (queue.clone(), out.clone(), cancellation.clone());
        std::thread::spawn(move || loop {
            if cancellation.is_cancelled() {
                break;
            }
            let next = queue.lock().ok().and_then(|mut q| q.pop());
            let Some(source) = next else { break };
            let (items, health, error) = load(source, guard, attempted_at, &cancellation);
            if let Ok(mut report) = out.lock() {
                report.items.extend(items);
                report.sources.push(health);
                if let Some(error) = error { report.errors.push(error); }
            }
        })
    }).collect();
    for worker in handles { let _ = worker.join(); }
    let mut report = out.lock().map(|value| value.clone()).unwrap_or_default();
    if cancellation.is_cancelled() {
        // Cancellation is not a source outage; do not persist it as a failed feed.
        report.sources.retain(|source| source.status != "cancelled");
        report.errors.retain(|error| error != "cancelled" && !error.ends_with(": cancelled"));
        report.errors.push("cancelled".to_owned());
    }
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
        let (mut loaded, _, error) = load(source, guard, now, &CancellationToken::default());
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


#[cfg(test)]
mod bounded_fetch_tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};

    #[test]
    fn pre_cancelled_collection_does_not_start_source_workers() {
        let cancellation = CancellationToken::default();
        cancellation.cancel();
        let report = collect_character_detailed_cancellable(
            "kira",
            Guard::offline(),
            1_800_000_000.0,
            &cancellation,
        );
        assert!(report.items.is_empty());
        assert!(report.sources.is_empty());
        assert!(report.errors.iter().any(|error| error == "cancelled"));
    }

    #[test]
    fn retries_only_transient_transport_and_server_failures() {
        for error in ["timeout", "unreachable", "read_failed", "http_408", "http_425", "http_429", "http_500", "http_599"] {
            assert!(retryable_fetch_error(error), "{error} should be retried");
        }
        for error in ["offline", "unsupported_scheme", "port_not_allowed", "http_400", "http_401", "http_404", "http_501x", "malformed_xml"] {
            assert!(!retryable_fetch_error(error), "{error} must not be retried");
        }
    }

    #[test]
    fn global_fetch_permits_bound_concurrent_network_work() {
        let active = Arc::new(AtomicUsize::new(0));
        let maximum = Arc::new(AtomicUsize::new(0));
        let workers: Vec<_> = (0..18).map(|_| {
            let (active, maximum) = (active.clone(), maximum.clone());
            std::thread::spawn(move || {
                let _permit = FetchPermit::acquire(Instant::now() + Duration::from_secs(2), &CancellationToken::default())
                    .expect("global fetch permit");
                let current = active.fetch_add(1, Ordering::SeqCst) + 1;
                maximum.fetch_max(current, Ordering::SeqCst);
                std::thread::sleep(Duration::from_millis(10));
                active.fetch_sub(1, Ordering::SeqCst);
            })
        }).collect();
        for worker in workers {
            worker.join().expect("fetch worker");
        }
        assert!(maximum.load(Ordering::SeqCst) <= MAX_GLOBAL_FETCHES);
        assert_eq!(active.load(Ordering::SeqCst), 0);
    }


    fn delayed_fixture_source(index: usize) -> (Source, std::thread::JoinHandle<()>) {
        use std::io::{Read, Write};
        use std::net::TcpListener;

        let listener = TcpListener::bind("127.0.0.1:0").expect("bind benchmark feed");
        let address = listener.local_addr().expect("benchmark feed address");
        listener.set_nonblocking(true).expect("nonblocking benchmark listener");
        let server = std::thread::spawn(move || {
            let deadline = Instant::now() + Duration::from_secs(8);
            let (mut stream, _) = loop {
                match listener.accept() {
                    Ok(connection) => break connection,
                    Err(error) if error.kind() == std::io::ErrorKind::WouldBlock
                        && Instant::now() < deadline =>
                    {
                        std::thread::sleep(Duration::from_millis(5));
                    }
                    Err(error) => panic!("benchmark fetch did not connect: {error}"),
                }
            };
            let mut request = [0u8; 2048];
            let _ = stream.read(&mut request);
            std::thread::sleep(Duration::from_millis(100));
            let body = format!(
                "<rss><channel><item><title>Benchmark game update {index}</title><link>https://benchmark-{index}.example/story</link><description>Representative delayed fixture for bounded news collection throughput.</description><pubDate>Tue, 15 Dec 2026 10:00:00 GMT</pubDate></item></channel></rss>"
            );
            let response = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: application/rss+xml\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            );
            stream.write_all(response.as_bytes()).expect("write benchmark feed");
        });
        let url = Box::leak(format!("http://{address}/feed").into_boxed_str());
        let label = Box::leak(format!("Benchmark Publisher {index}").into_boxed_str());
        (Source {
            character: "kira",
            category: "gaming_news",
            label,
            url,
            health_filter: false,
            google: None,
        }, server)
    }

    fn measure_fixture_batch(parallel: bool) -> (Duration, usize) {
        let mut sources = Vec::new();
        let mut servers = Vec::new();
        for index in 0..6 {
            let (source, server) = delayed_fixture_source(index);
            sources.push(source);
            servers.push(server);
        }
        let started = Instant::now();
        let results: Vec<_> = if parallel {
            {
                let workers: Vec<_> = sources.into_iter().map(|source| {
                    std::thread::spawn(move || {
                        let cancellation = CancellationToken::default();
                        load(&source, Guard::permissive_for_tests(), 1_800_000_000.0, &cancellation)
                    })
                }).collect();
                workers.into_iter().map(|worker| {
                    worker.join().expect("parallel benchmark fetch")
                }).collect()
            }
        } else {
            sources.iter().map(|source| {
                let cancellation = CancellationToken::default();
                load(source, Guard::permissive_for_tests(), 1_800_000_000.0, &cancellation)
            }).collect()
        };
        let elapsed = started.elapsed();
        for server in servers {
            server.join().expect("benchmark feed server");
        }
        let items = results.iter().map(|(items, _, error)| {
            assert!(error.is_none(), "benchmark fixture fetch failed: {error:?}");
            items.len()
        }).sum::<usize>();
        (elapsed, items)
    }

    #[test]
    fn bounded_parallel_collection_measures_against_sequential_fixture_baseline() {
        let (sequential, sequential_items) = measure_fixture_batch(false);
        let (parallel, parallel_items) = measure_fixture_batch(true);
        assert_eq!(sequential_items, 6, "sequential baseline must collect all fixture feeds");
        assert_eq!(parallel_items, sequential_items, "parallel path must not lose source items");
        eprintln!(
            "NEWS_THROUGHPUT_BENCHMARK sequential_ms={} parallel_ms={} speedup={:.2}x feeds=6",
            sequential.as_millis(),
            parallel.as_millis(),
            sequential.as_secs_f64() / parallel.as_secs_f64().max(0.001)
        );
        assert!(
            parallel < sequential / 2,
            "bounded parallel fixture collection should exceed 2x sequential throughput: sequential={sequential:?}, parallel={parallel:?}"
        );
    }

    #[test]
    fn cancellation_interrupts_waiting_for_a_global_fetch_permit() {
        let held: Vec<_> = (0..MAX_GLOBAL_FETCHES)
            .map(|_| FetchPermit::acquire(
                Instant::now() + Duration::from_secs(2),
                &CancellationToken::default(),
            ).expect("reserve global fetch slot"))
            .collect();
        let cancellation = CancellationToken::default();
        let worker_token = cancellation.clone();
        let worker = std::thread::spawn(move || {
            FetchPermit::acquire(
                Instant::now() + Duration::from_secs(2),
                &worker_token,
            ).map(|_| ())
        });
        std::thread::sleep(Duration::from_millis(30));
        cancellation.cancel();
        assert_eq!(worker.join().expect("cancelled waiter"), Err("cancelled".to_owned()));
        drop(held);
    }

    #[test]
    fn conditional_cache_is_bounded_to_responses_with_validators() {
        let key = "test://conditional-cache/with-validator";
        cache_feed(
            key,
            b"cached feed".to_vec(),
            FetchValidators { etag: Some("\"v1\"".to_owned()), last_modified: None },
        );
        let cached = cached_feed(key).expect("validator-backed cache entry");
        assert_eq!(cached.body, b"cached feed");
        assert_eq!(cached.validators.etag.as_deref(), Some("\"v1\""));

        let no_validator_key = "test://conditional-cache/no-validator";
        cache_feed(no_validator_key, b"uncacheable".to_vec(), FetchValidators::default());
        assert!(cached_feed(no_validator_key).is_none());
    }

    #[test]
    fn conditional_cache_respects_entry_and_byte_limits() {
        for index in 0..10 {
            cache_feed(
                &format!("test://bounded-cache/{index}"),
                vec![index as u8; 1_000_000],
                FetchValidators { etag: Some(format!("\"{index}\"")), last_modified: None },
            );
        }
        let cache = FEED_CACHE.get().expect("cache initialized").lock().expect("cache lock");
        assert!(cache.entries.len() <= MAX_CACHE_ENTRIES);
        assert!(cache.bytes <= MAX_CACHE_BYTES);
    }

    #[test]
    fn retry_backoff_is_bounded_and_varies_by_source() {
        let first = retry_delay("kira::source-a", 0);
        let second = retry_delay("ren::source-b", 0);
        assert!((Duration::from_millis(100)..=Duration::from_millis(300)).contains(&first));
        assert!((Duration::from_millis(100)..=Duration::from_millis(300)).contains(&second));
        assert_ne!(first, second);
    }
}
