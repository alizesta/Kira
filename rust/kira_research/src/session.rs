//! Temporary research memory and cancellation (port of the pure core of `kira/webintel/session.py`).
//!
//! No clock and no disk: callers pass `now` (seconds, any monotonic-enough epoch) and persist the
//! session themselves. Not ported: the JSON file store (`ResearchStore`, `from_dict`/`to_dict`).
use crate::rank::Ranked;
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

pub const SESSION_TTL: f64 = 24.0 * 3600.0;
pub const TTL_SEARCH_FRESH: f64 = 10.0 * 60.0;
pub const TTL_SEARCH_STABLE: f64 = 6.0 * 3600.0;
pub const TTL_PAGE_FRESH: f64 = 30.0 * 60.0;
pub const TTL_PAGE_STABLE: f64 = 12.0 * 3600.0;
const MAX_CACHED_RESULTS: usize = 12;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Budget {
    pub max_searches: u32,
    pub max_pages: u32,
    pub max_seconds: u32,
    pub max_chars: u32,
}

impl Default for Budget {
    fn default() -> Self {
        Budget {
            max_searches: 8,
            max_pages: 10,
            max_seconds: 90,
            max_chars: 9000,
        }
    }
}

/// Raw (possibly missing or invalid) budget numbers, from settings or from one call.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct BudgetInput {
    pub max_searches: Option<f64>,
    pub max_pages: Option<f64>,
    pub max_seconds: Option<f64>,
    pub max_chars: Option<f64>,
}

fn clamp(value: Option<f64>, lo: u32, hi: u32, default: u32) -> u32 {
    match value {
        Some(v) if v.is_finite() => (v.trunc().clamp(f64::from(lo), f64::from(hi))) as u32,
        _ => default,
    }
}

/// Defaults < settings < the call's own arguments, always inside the hard limits. A call may only
/// go lower than the user's own setting.
pub fn budget_from(settings: BudgetInput, overrides: BudgetInput) -> Budget {
    let d = Budget::default();
    let one = |setting: Option<f64>, over: Option<f64>, lo, hi, default| {
        let cap = clamp(setting, lo, hi, default);
        match over {
            None => cap,
            Some(_) => clamp(over, lo, hi, default).min(cap),
        }
    };
    Budget {
        max_searches: one(
            settings.max_searches,
            overrides.max_searches,
            1,
            20,
            d.max_searches,
        ),
        max_pages: one(settings.max_pages, overrides.max_pages, 1, 25, d.max_pages),
        max_seconds: one(
            settings.max_seconds,
            overrides.max_seconds,
            15,
            300,
            d.max_seconds,
        ),
        max_chars: one(
            settings.max_chars,
            overrides.max_chars,
            2500,
            14000,
            d.max_chars,
        ),
    }
}

/// Lower-cases, folds Arabic yeh/kaf to Persian, turns ZWNJ into a space and squeezes whitespace.
pub fn norm_key(text: &str) -> String {
    let folded: String = text
        .chars()
        .flat_map(char::to_lowercase)
        .map(|c| match c {
            'ي' => 'ی',
            'ك' => 'ک',
            '\u{200c}' => ' ',
            other => other,
        })
        .collect();
    folded.split_whitespace().collect::<Vec<_>>().join(" ")
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Used {
    pub searches: u32,
    pub pages: u32,
    pub chars: u32,
    pub seconds: f64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct CachedSearch {
    pub query: String,
    pub kind: String,
    pub engine: String,
    pub ts: f64,
    pub urls: Vec<String>,
    pub results: Vec<Ranked>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct PageRecord {
    pub ok: bool,
    pub fetched: f64,
    pub links: Vec<String>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Left {
    pub searches: i64,
    pub pages: i64,
    pub seconds: f64,
    pub chars: u32,
}

#[derive(Clone, Debug)]
pub struct Session {
    pub topic: String,
    pub budget: Budget,
    pub used: Used,
    pub queries: HashMap<String, CachedSearch>,
    pub pages: HashMap<String, PageRecord>,
    /// Canonical URLs in citation order: `[1]` is `order[0]`.
    pub order: Vec<String>,
}

impl Session {
    pub fn new(topic: &str, budget: Budget) -> Session {
        Session {
            topic: topic.to_owned(),
            budget,
            used: Used::default(),
            queries: HashMap::new(),
            pages: HashMap::new(),
            order: Vec::new(),
        }
    }

    /// Citation number of `key` (1-based), stable for the whole session.
    pub fn sid(&mut self, key: &str) -> usize {
        if let Some(i) = self.order.iter().position(|k| k == key) {
            return i + 1;
        }
        self.order.push(key.to_owned());
        self.order.len()
    }

    /// Every URL this research has seen (pages, search results, links found on pages).
    pub fn known_urls(&self) -> std::collections::HashSet<String> {
        let mut urls: std::collections::HashSet<String> = self.pages.keys().cloned().collect();
        urls.extend(self.queries.values().flat_map(|q| q.urls.iter().cloned()));
        urls.extend(self.pages.values().flat_map(|p| p.links.iter().cloned()));
        urls
    }

    fn search_key(query: &str, kind: &str) -> String {
        format!("{}|{}", norm_key(query), kind)
    }

    pub fn cached_search(
        &self,
        query: &str,
        kind: &str,
        time_sensitive: bool,
        now: f64,
    ) -> Option<&CachedSearch> {
        let rec = self.queries.get(&Self::search_key(query, kind))?;
        let ttl = if time_sensitive {
            TTL_SEARCH_FRESH
        } else {
            TTL_SEARCH_STABLE
        };
        (now - rec.ts <= ttl && !rec.results.is_empty()).then_some(rec)
    }

    pub fn remember_search(
        &mut self,
        query: &str,
        kind: &str,
        engine: &str,
        results: &[Ranked],
        now: f64,
    ) {
        let slim: Vec<Ranked> = results.iter().take(MAX_CACHED_RESULTS).cloned().collect();
        let urls = slim.iter().map(|r| r.result.url.clone()).collect();
        self.queries.insert(
            Self::search_key(query, kind),
            CachedSearch {
                query: query.to_owned(),
                kind: kind.to_owned(),
                engine: engine.to_owned(),
                ts: now,
                urls,
                results: slim,
            },
        );
    }

    pub fn cached_page(&self, key: &str, time_sensitive: bool, now: f64) -> Option<&PageRecord> {
        let rec = self.pages.get(key).filter(|p| p.ok)?;
        let ttl = if time_sensitive {
            TTL_PAGE_FRESH
        } else {
            TTL_PAGE_STABLE
        };
        (now - rec.fetched <= ttl).then_some(rec)
    }

    pub fn left(&self) -> Left {
        Left {
            searches: i64::from(self.budget.max_searches) - i64::from(self.used.searches),
            pages: i64::from(self.budget.max_pages) - i64::from(self.used.pages),
            seconds: f64::from(self.budget.max_seconds) - self.used.seconds,
            chars: self.budget.max_chars,
        }
    }

    /// A stored session older than [`SESSION_TTL`] must be dropped by the caller.
    pub fn expired(updated: f64, now: f64) -> bool {
        now - updated > SESSION_TTL
    }
}

// ------------------------------------------------------------------ cancellation
/// Another owner's research is already active.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct OwnerConflict;

#[derive(Default)]
struct CancelState {
    fallback: Arc<AtomicBool>,
    events: HashMap<String, Arc<AtomicBool>>,
    active: Option<String>,
}

/// Per-owner cancellation flags with one active owner, so Stop targets one character's research
/// without cancelling another's. Cloning the returned `Arc<AtomicBool>` lets worker threads poll it.
#[derive(Default)]
pub struct CancelScope {
    state: Mutex<CancelState>,
}

impl CancelScope {
    pub fn new() -> CancelScope {
        CancelScope::default()
    }

    fn lock(&self) -> MutexGuard<'_, CancelState> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn event(state: &mut CancelState, owner: &str) -> Arc<AtomicBool> {
        if owner.is_empty() {
            return Arc::clone(&state.fallback);
        }
        Arc::clone(state.events.entry(owner.to_owned()).or_default())
    }

    fn active_event(state: &CancelState) -> Arc<AtomicBool> {
        match state.active.as_deref().filter(|o| !o.is_empty()) {
            Some(owner) => state
                .events
                .get(owner)
                .map_or_else(|| Arc::clone(&state.fallback), Arc::clone),
            None => Arc::clone(&state.fallback),
        }
    }

    pub fn activate(&self, owner: &str) -> Result<(), OwnerConflict> {
        let mut st = self.lock();
        if st.active.as_deref().is_some_and(|a| a != owner) {
            return Err(OwnerConflict);
        }
        if !owner.is_empty() {
            Self::event(&mut st, owner);
        }
        st.active = Some(owner.to_owned());
        Ok(())
    }

    pub fn deactivate(&self, owner: &str) {
        let mut st = self.lock();
        if st.active.as_deref() == Some(owner) {
            st.active = None;
        }
    }

    /// The flag of the active owner (or the fallback), for worker threads to poll.
    pub fn flag(&self) -> Arc<AtomicBool> {
        Self::active_event(&self.lock())
    }

    pub fn set(&self) {
        self.flag().store(true, Ordering::SeqCst);
    }
    pub fn clear(&self) {
        self.flag().store(false, Ordering::SeqCst);
    }
    pub fn is_set(&self) -> bool {
        self.flag().load(Ordering::SeqCst)
    }

    pub fn cancel_session(&self, owner: &str) {
        let mut st = self.lock();
        Self::event(&mut st, owner).store(true, Ordering::SeqCst);
    }
    pub fn clear_session(&self, owner: &str) {
        let mut st = self.lock();
        Self::event(&mut st, owner).store(false, Ordering::SeqCst);
    }
    pub fn cancel_all(&self) {
        let st = self.lock();
        st.fallback.store(true, Ordering::SeqCst);
        for e in st.events.values() {
            e.store(true, Ordering::SeqCst);
        }
    }
    pub fn clear_all(&self) {
        let st = self.lock();
        st.fallback.store(false, Ordering::SeqCst);
        for e in st.events.values() {
            e.store(false, Ordering::SeqCst);
        }
    }

    /// Forgets one owner's flag after its work has drained. Refused (false) while that owner is
    /// still the active one; the dropped flag is set so any straggler stops.
    pub fn release_session(&self, owner: &str) -> bool {
        if owner.is_empty() {
            return false;
        }
        let mut st = self.lock();
        if st.active.as_deref() == Some(owner) {
            return false;
        }
        match st.events.remove(owner) {
            Some(e) => {
                e.store(true, Ordering::SeqCst);
                true
            }
            None => false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rank::{score_results, SearchResult};

    fn ranked(url: &str) -> Vec<Ranked> {
        score_results(
            &[SearchResult::new(url, "Title words here", "snippet words")],
            "title words",
            Some(false),
            3,
        )
    }

    #[test]
    fn norm_key_folds_persian_and_whitespace() {
        assert_eq!(norm_key("  قيمت\u{200c}كالا   AB  "), "قیمت کالا ab");
        assert_eq!(norm_key(""), "");
    }

    #[test]
    fn budget_defaults_clamps_and_caps() {
        let none = BudgetInput::default();
        assert_eq!(budget_from(none, none), Budget::default());
        let s = BudgetInput {
            max_searches: Some(500.0),
            max_pages: Some(0.0),
            max_seconds: Some(f64::NAN),
            max_chars: Some(3000.9),
        };
        let b = budget_from(s, none);
        assert_eq!(
            (b.max_searches, b.max_pages, b.max_seconds, b.max_chars),
            (20, 1, 90, 3000)
        );
        // a call can lower but never raise the user's own cap
        let o = BudgetInput {
            max_searches: Some(3.0),
            max_pages: Some(9.0),
            max_seconds: None,
            max_chars: Some(99999.0),
        };
        let b = budget_from(s, o);
        assert_eq!((b.max_searches, b.max_pages, b.max_chars), (3, 1, 3000));
        // an invalid override falls back to the default, still capped by the setting
        let o = BudgetInput {
            max_searches: Some(f64::INFINITY),
            ..none
        };
        assert_eq!(
            budget_from(
                BudgetInput {
                    max_searches: Some(5.0),
                    ..none
                },
                o
            )
            .max_searches,
            5
        );
    }

    #[test]
    fn citation_numbers_are_stable() {
        let mut s = Session::new("t", Budget::default());
        assert_eq!(s.sid("a"), 1);
        assert_eq!(s.sid("b"), 2);
        assert_eq!(s.sid("a"), 1);
    }

    #[test]
    fn search_cache_respects_ttl_kind_and_normalisation() {
        let mut s = Session::new("t", Budget::default());
        s.remember_search(
            "قيمت طلا",
            "web",
            "Tavily",
            &ranked("https://a.example/x"),
            1000.0,
        );
        assert!(s
            .cached_search("قیمت  طلا", "web", true, 1000.0 + TTL_SEARCH_FRESH)
            .is_some());
        assert!(s
            .cached_search("قیمت طلا", "web", true, 1000.0 + TTL_SEARCH_FRESH + 1.0)
            .is_none());
        assert!(s
            .cached_search("قیمت طلا", "web", false, 1000.0 + TTL_SEARCH_FRESH + 1.0)
            .is_some());
        assert!(s
            .cached_search("قیمت طلا", "web", false, 1000.0 + TTL_SEARCH_STABLE + 1.0)
            .is_none());
        assert!(s.cached_search("قیمت طلا", "news", false, 1000.0).is_none());
        s.remember_search("empty", "web", "x", &[], 1000.0);
        assert!(s.cached_search("empty", "web", false, 1000.0).is_none());
    }

    #[test]
    fn cache_keeps_at_most_twelve_results() {
        let many: Vec<SearchResult> = (0..20)
            .map(|i| SearchResult::new(&format!("https://s{i}.example/p"), "Title words", "words"))
            .collect();
        let r = score_results(&many, "title", Some(false), 30);
        let mut s = Session::new("t", Budget::default());
        s.remember_search("q", "web", "e", &r, 0.0);
        assert_eq!(s.queries["q|web"].results.len(), 12);
        assert_eq!(s.queries["q|web"].urls.len(), 12);
    }

    #[test]
    fn page_cache_and_known_urls() {
        let mut s = Session::new("t", Budget::default());
        s.pages.insert(
            "https://p.example/1".into(),
            PageRecord {
                ok: true,
                fetched: 0.0,
                links: vec!["https://l.example/".into()],
            },
        );
        s.pages.insert(
            "https://p.example/bad".into(),
            PageRecord {
                ok: false,
                fetched: 0.0,
                links: vec![],
            },
        );
        assert!(s
            .cached_page("https://p.example/1", true, TTL_PAGE_FRESH)
            .is_some());
        assert!(s
            .cached_page("https://p.example/1", true, TTL_PAGE_FRESH + 1.0)
            .is_none());
        assert!(s
            .cached_page("https://p.example/1", false, TTL_PAGE_FRESH + 1.0)
            .is_some());
        assert!(s.cached_page("https://p.example/bad", false, 0.0).is_none());
        s.remember_search("q", "web", "e", &ranked("https://r.example/a"), 0.0);
        let known = s.known_urls();
        for u in [
            "https://p.example/1",
            "https://p.example/bad",
            "https://l.example/",
            "https://r.example/a",
        ] {
            assert!(known.contains(u), "{u}");
        }
    }

    #[test]
    fn budget_left_goes_negative_when_overspent() {
        let mut s = Session::new("t", Budget::default());
        s.used.searches = 9;
        s.used.seconds = 30.5;
        let l = s.left();
        assert_eq!((l.searches, l.pages, l.chars), (-1, 10, 9000));
        assert!((l.seconds - 59.5).abs() < 1e-9);
        assert!(Session::expired(0.0, SESSION_TTL + 1.0));
        assert!(!Session::expired(0.0, SESSION_TTL));
    }

    #[test]
    fn cancel_targets_only_the_active_owner() {
        let c = CancelScope::new();
        c.activate("a").unwrap();
        assert_eq!(c.activate("b"), Err(OwnerConflict));
        assert!(c.activate("a").is_ok());
        c.cancel_session("b");
        assert!(!c.is_set());
        c.set();
        assert!(c.is_set());
        c.clear();
        assert!(!c.is_set());
        c.cancel_session("a");
        assert!(c.is_set());
        // release is refused while active, allowed afterwards, and trips the dropped flag
        assert!(!c.release_session("a"));
        let flag = c.flag();
        c.deactivate("a");
        assert!(c.release_session("a"));
        assert!(flag.load(Ordering::SeqCst));
        assert!(!c.release_session("a"));
        assert!(!c.release_session(""));
    }

    #[test]
    fn cancel_all_and_clear_all_cover_fallback_and_owners() {
        let c = CancelScope::new();
        c.cancel_session("x");
        c.cancel_all();
        assert!(c.is_set()); // fallback (no active owner)
        c.activate("x").unwrap();
        assert!(c.is_set());
        c.clear_all();
        assert!(!c.is_set());
        c.deactivate("x");
        assert!(!c.is_set());
    }
}
