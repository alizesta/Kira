//! Collects a character's curated feeds concurrently; one dead feed never blocks the others.
use crate::feed::{parse_feed, FeedItem};
use crate::fetch::{fetch, Guard, MAX_FEED_FETCH_BYTES};
use crate::sources::{for_character, is_health_text, Source};
use crate::store::NewItem;
use std::sync::{Arc, Mutex};
use std::time::Duration;

const WORKERS: usize = 6;
const PER_FEED: usize = 6;
const GAME_WORDS: &[&str] = &[
    "gaming",
    "video game",
    "video games",
    "game industry",
    "esport",
    "esports",
    "steam",
    "playstation",
    "xbox",
    "nintendo",
    "epic games",
    "valve",
    "videogame",
];

/// Prevents game-industry stories from entering Ren's economy/technology feed.
pub fn is_gaming_news(title: &str, summary: &str) -> bool {
    let t = format!("{title} {summary}").to_lowercase();
    GAME_WORDS.iter().any(|w| {
        t.match_indices(w).any(|(i, _)| {
            let before = t[..i]
                .chars()
                .next_back()
                .is_none_or(|c| !c.is_alphanumeric());
            let after = t[i + w.len()..]
                .chars()
                .next()
                .is_none_or(|c| !c.is_alphanumeric());
            before && after
        })
    })
}

fn to_item(s: &Source, f: FeedItem) -> NewItem {
    let source_label = if s.is_google() && !f.publisher.is_empty() {
        format!("{} (Google News)", f.publisher)
    } else {
        s.display_label()
    };
    NewItem {
        title: f.title,
        summary: f.summary,
        url: f.url,
        image_url: f.image_url,
        published_at: f.published_at,
        category: s.category.to_owned(),
        source_label,
        ..Default::default()
    }
}

fn load(s: &Source, guard: Guard) -> Result<Vec<NewItem>, String> {
    let body = fetch(
        &s.feed_url(),
        guard,
        MAX_FEED_FETCH_BYTES,
        Duration::from_secs(7),
    )?;
    let health: &dyn Fn(&str) -> bool = &is_health_text;
    let items = parse_feed(
        &body,
        PER_FEED,
        s.is_google(),
        s.health_filter.then_some(health),
    );
    Ok(items.into_iter().map(|f| to_item(s, f)).collect())
}

/// (items, per-feed error codes such as "IGN: http_503").
pub fn collect_character(character: &str, guard: Guard) -> (Vec<NewItem>, Vec<String>) {
    let queue = Arc::new(Mutex::new(for_character(character)));
    let out: Arc<Mutex<(Vec<NewItem>, Vec<String>)>> = Arc::default();
    let handles: Vec<_> = (0..WORKERS)
        .map(|_| {
            let (queue, out) = (queue.clone(), out.clone());
            std::thread::spawn(move || loop {
                let next = queue.lock().ok().and_then(|mut q| q.pop());
                let Some(s) = next else { break };
                let r = load(s, guard);
                if let Ok(mut o) = out.lock() {
                    match r {
                        Ok(v) => o.0.extend(v),
                        Err(e) => o.1.push(format!("{}: {e}", s.label)),
                    }
                }
            })
        })
        .collect();
    for h in handles {
        let _ = h.join();
    }
    let (mut items, errors) = out.lock().map(|o| o.clone()).unwrap_or_default();
    if character == "ren" {
        items.retain(|i| !is_gaming_news(&i.title, &i.summary));
    }
    (items, errors)
}

/// Same collection over explicit sources (tests and callers with their own list).
pub fn collect_sources(sources: &[Source], guard: Guard) -> (Vec<NewItem>, Vec<String>) {
    let (mut items, mut errors) = (Vec::new(), Vec::new());
    for s in sources {
        match load(s, guard) {
            Ok(v) => items.extend(v),
            Err(e) => errors.push(format!("{}: {e}", s.label)),
        }
    }
    (items, errors)
}
