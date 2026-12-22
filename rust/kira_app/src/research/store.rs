//! `ResearchStore`: scoped session lifecycle over the repository with freshness-aware caching.

#[allow(unused_imports)]
use super::*;

impl ResearchStore {
    pub fn new(
        repository: Arc<dyn ResearchRepository>,
        wall_clock: Arc<dyn Clock>,
        monotonic_clock: Arc<dyn MonotonicClock>,
    ) -> Self {
        Self {
            repository,
            wall_clock,
            monotonic_clock,
        }
    }

    pub fn start(
        &self,
        scope: &ResearchScope,
        topic: &str,
        settings: Option<ResearchLimits>,
        requested: Option<ResearchLimits>,
    ) -> Result<ResearchSession, ResearchError> {
        let topic = bounded_text(topic.trim(), 500);
        if topic.is_empty() || topic.chars().any(char::is_control) {
            return Err(ResearchError::InvalidInput("topic"));
        }
        let now = self.wall_clock.unix_seconds();
        self.repository.prune_expired(now.saturating_sub(SESSION_TTL_SECONDS))?;
        let mono = self.monotonic_clock.now();
        let limits = ResearchLimits::bounded(settings, requested);
        let replacement = ResearchSession::new(topic, limits, now, mono);
        let mut result = None;
        self.repository.transact(scope, &mut |slot| {
            if let Some(existing) = slot.as_ref() {
                if !existing.is_expired(now) && !existing.status.is_terminal() {
                    return Err(ResearchError::AlreadyRunning);
                }
            }
            *slot = Some(replacement.clone());
            result = Some(replacement.clone());
            Ok(())
        })?;
        result.ok_or(ResearchError::Repository("session creation returned no value"))
    }

    pub fn snapshot(
        &self,
        scope: &ResearchScope,
    ) -> Result<Option<ResearchSession>, ResearchError> {
        let now = self.wall_clock.unix_seconds();
        let mono = self.monotonic_clock.now();
        let mut result = None;
        self.repository.transact(scope, &mut |slot| {
            if slot.as_ref().is_some_and(|s| s.is_expired(now)) {
                *slot = None;
            } else if let Some(session) = slot.as_mut() {
                if session.status == ResearchStatus::Running && session.run_started_at.is_none() {
                    session.pause_at(mono, now, "recovered_after_restart");
                } else if session.status == ResearchStatus::Running {
                    session.checkpoint_elapsed(mono);
                    session.updated_at = now;
                }
                result = Some(session.clone());
            }
            Ok(())
        })?;
        Ok(result)
    }

    pub fn resume(&self, scope: &ResearchScope) -> Result<ResearchSession, ResearchError> {
        self.mutate(scope, |session, wall, mono| {
            if session.is_expired(wall) {
                return Err(ResearchError::Expired);
            }
            if session.status.is_terminal() {
                return Err(ResearchError::Finished);
            }
            // A persisted Running state has no monotonic start in this process; treat it as paused.
            if session.status == ResearchStatus::Running && session.run_started_at.is_none() {
                session.status = ResearchStatus::Paused;
            }
            if session.status != ResearchStatus::Paused {
                return Err(ResearchError::NotPaused);
            }
            if session.elapsed_seconds(mono) >= u64::from(session.limits.max_seconds) {
                return Err(ResearchError::BudgetExceeded("time"));
            }
            session.status = ResearchStatus::Running;
            session.run_started_at = Some(mono);
            session.stop_reason.clear();
            session.updated_at = wall;
            Ok(session.clone())
        })
    }

    pub fn pause(&self, scope: &ResearchScope, reason: &str) -> Result<ResearchSession, ResearchError> {
        self.mutate(scope, |session, wall, mono| {
            if session.status.is_terminal() {
                return Err(ResearchError::Finished);
            }
            if session.status == ResearchStatus::Running {
                session.pause_at(mono, wall, reason);
            } else {
                session.updated_at = wall;
            }
            Ok(session.clone())
        })
    }

    pub fn cancel(&self, scope: &ResearchScope) -> Result<ResearchSession, ResearchError> {
        self.mutate(scope, |session, wall, mono| {
            if session.status.is_terminal() {
                return Err(ResearchError::Finished);
            }
            if let Some(started) = session.run_started_at.take() {
                session.usage.elapsed_seconds = session
                    .usage
                    .elapsed_seconds
                    .saturating_add(mono.saturating_sub(started).as_secs());
            }
            session.status = ResearchStatus::Cancelled;
            session.stop_reason = "cancelled".to_owned();
            session.updated_at = wall;
            Ok(session.clone())
        })
    }

    pub fn complete(&self, scope: &ResearchScope) -> Result<ResearchSession, ResearchError> {
        self.mutate(scope, |session, wall, mono| {
            if session.status.is_terminal() {
                return Err(ResearchError::Finished);
            }
            if let Some(started) = session.run_started_at.take() {
                session.usage.elapsed_seconds = session
                    .usage
                    .elapsed_seconds
                    .saturating_add(mono.saturating_sub(started).as_secs());
            }
            session.status = ResearchStatus::Done;
            session.updated_at = wall;
            Ok(session.clone())
        })
    }

    pub fn clear(&self, scope: &ResearchScope) -> Result<(), ResearchError> {
        self.repository.clear(scope)
    }

    pub fn begin_search(
        &self,
        scope: &ResearchScope,
        cancellation: Option<&CancelToken>,
    ) -> Result<BudgetRemaining, ResearchError> {
        self.mutate(scope, |session, wall, mono| {
            ensure_running(session, wall, mono, cancellation)?;
            if session.usage.searches >= session.limits.max_searches {
                session.pause_at(mono, wall, "search_budget");
                return Err(ResearchError::BudgetExceeded("search"));
            }
            session.usage.searches += 1;
            session.updated_at = wall;
            Ok(remaining(session, mono))
        })
    }

    pub fn begin_page(
        &self,
        scope: &ResearchScope,
        cancellation: Option<&CancelToken>,
    ) -> Result<BudgetRemaining, ResearchError> {
        self.mutate(scope, |session, wall, mono| {
            ensure_running(session, wall, mono, cancellation)?;
            if session.usage.pages >= session.limits.max_pages {
                session.pause_at(mono, wall, "page_budget");
                return Err(ResearchError::BudgetExceeded("page"));
            }
            session.usage.pages += 1;
            session.updated_at = wall;
            Ok(remaining(session, mono))
        })
    }

    pub fn remaining(&self, scope: &ResearchScope) -> Result<BudgetRemaining, ResearchError> {
        self.mutate(scope, |session, _wall, mono| Ok(remaining(session, mono)))
    }

    pub fn register_user_url(&self, scope: &ResearchScope, url: &str) -> Result<(), ResearchError> {
        if !valid_http_url(url) {
            return Err(ResearchError::InvalidInput("user URL"));
        }
        self.mutate(scope, |session, wall, _mono| {
            if session.status != ResearchStatus::Running {
                return Err(ResearchError::NotRunning);
            }
            if !session.citation_order.iter().any(|known| known == url)
                && session.citation_order.len() >= MAX_CITATIONS
            {
                return Err(ResearchError::LimitExceeded("citations"));
            }
            if session.user_urls.len() >= 24 && !session.user_urls.contains(url) {
                return Err(ResearchError::LimitExceeded("user URLs"));
            }
            session.user_urls.insert(url.to_owned());
            session.add_citation(url)?;
            session.updated_at = wall;
            Ok(())
        })
    }

    pub fn can_open_url(&self, scope: &ResearchScope, url: &str) -> Result<bool, ResearchError> {
        if !valid_http_url(url) {
            return Ok(false);
        }
        let Some(session) = self.snapshot(scope)? else {
            return Err(ResearchError::NoSession);
        };
        Ok(session.known_urls().contains(url))
    }

    pub fn citation_number(&self, scope: &ResearchScope, url: &str) -> Result<u32, ResearchError> {
        self.mutate(scope, |session, wall, _mono| {
            if !session.known_urls().contains(url) {
                return Err(ResearchError::UnknownSource);
            }
            let number = session.add_citation(url)?;
            session.updated_at = wall;
            Ok(number)
        })
    }

    pub fn record_search(
        &self,
        scope: &ResearchScope,
        query: &str,
        kind: SearchKind,
        provider: &str,
        time_sensitive: bool,
        results: &[SearchHit],
    ) -> Result<(), ResearchError> {
        let query = normalize_query(query);
        if query.is_empty() || query.chars().count() > MAX_QUERY_CHARS || query.chars().any(char::is_control) {
            return Err(ResearchError::InvalidInput("search query"));
        }
        let provider = bounded_text(provider.trim(), 80);
        if provider.is_empty() || provider.chars().any(char::is_control) {
            return Err(ResearchError::InvalidInput("search provider"));
        }
        if results.len() > MAX_SEARCH_RESULTS {
            return Err(ResearchError::LimitExceeded("search results"));
        }
        let mut safe_results = Vec::with_capacity(results.len());
        for result in results {
            if !valid_http_url(&result.url) {
                return Err(ResearchError::InvalidInput("search result URL"));
            }
            safe_results.push(SearchHit {
                title: bounded_text(&result.title, 300),
                url: result.url.clone(),
                snippet: bounded_text(&result.snippet, 1_000),
                published_at: bounded_text(&result.published_at, 80),
                publisher: bounded_text(&result.publisher, 160),
                source_kind: bounded_text(&result.source_kind, 40),
                credibility: result.credibility.map(|value| value.min(100)),
                stale: result.stale,
            });
        }
        self.mutate(scope, |session, wall, _mono| {
            if session.status != ResearchStatus::Running {
                return Err(ResearchError::NotRunning);
            }
            let new_urls = safe_results
                .iter()
                .map(|hit| hit.url.clone())
                .collect::<BTreeSet<_>>();
            let new_citations = new_urls
                .iter()
                .filter(|url| !session.citation_order.contains(*url))
                .count();
            if session.citation_order.len().saturating_add(new_citations) > MAX_CITATIONS {
                return Err(ResearchError::LimitExceeded("citations"));
            }
            let key = search_key(&query, kind);
            if safe_results.is_empty() {
                session.searches.remove(&key);
                session.updated_at = wall;
                return Ok(());
            }
            let entry = SearchCacheEntry {
                query: query.clone(),
                kind,
                provider: provider.clone(),
                saved_at: wall,
                time_sensitive: time_sensitive || kind == SearchKind::News,
                results: safe_results.clone(),
            };
            session.searches.insert(key, entry);
            for hit in &safe_results {
                session.add_citation(&hit.url)?;
            }
            trim_oldest_searches(&mut session.searches);
            session.updated_at = wall;
            Ok(())
        })
    }

    pub fn cached_search(
        &self,
        scope: &ResearchScope,
        query: &str,
        kind: SearchKind,
        time_sensitive: bool,
    ) -> Result<Option<SearchCacheEntry>, ResearchError> {
        let query = normalize_query(query);
        let Some(session) = self.snapshot(scope)? else {
            return Ok(None);
        };
        let Some(entry) = session.searches.get(&search_key(&query, kind)).cloned() else {
            return Ok(None);
        };
        let ttl = if time_sensitive || entry.time_sensitive {
            SEARCH_FRESH_TTL_SECONDS
        } else {
            SEARCH_STABLE_TTL_SECONDS
        };
        if self.wall_clock.unix_seconds().saturating_sub(entry.saved_at) <= ttl {
            Ok(Some(entry))
        } else {
            Ok(None)
        }
    }

    pub fn record_page(
        &self,
        scope: &ResearchScope,
        url: &str,
        title: &str,
        publisher: &str,
        published_at: &str,
        excerpt: &str,
        time_sensitive: bool,
        links: &[String],
    ) -> Result<PageEvidence, ResearchError> {
        if !valid_http_url(url) {
            return Err(ResearchError::InvalidInput("page URL"));
        }
        if links.len() > MAX_PAGE_LINKS {
            return Err(ResearchError::LimitExceeded("page links"));
        }
        self.mutate(scope, |session, wall, mono| {
            if session.status != ResearchStatus::Running {
                return Err(ResearchError::NotRunning);
            }
            if !session.known_urls().contains(url) {
                return Err(ResearchError::UnknownSource);
            }
            if !session.citation_order.iter().any(|known| known == url)
                && session.citation_order.len() >= MAX_CITATIONS
            {
                return Err(ResearchError::LimitExceeded("citations"));
            }
            let remaining = session.remaining_chars();
            if remaining == 0 {
                session.pause_at(mono, wall, "character_budget");
                return Err(ResearchError::BudgetExceeded("character"));
            }
            let sanitized = content::scrub_injection(excerpt);
            let safe_excerpt = bounded_text(
                sanitized.text.trim(),
                remaining.min(MAX_PAGE_EXCERPT_CHARS),
            );
            if safe_excerpt.is_empty() {
                return Err(ResearchError::InvalidInput("page excerpt"));
            }
            let mut safe_links = Vec::new();
            for link in links {
                if valid_http_url(link) && !safe_links.contains(link) {
                    safe_links.push(link.clone());
                    if safe_links.len() >= MAX_PAGE_LINKS {
                        break;
                    }
                }
            }
            let page = PageEvidence {
                url: url.to_owned(),
                title: bounded_text(title, 300),
                publisher: bounded_text(publisher, 160),
                published_at: bounded_text(published_at, 80),
                fetched_at: wall,
                time_sensitive,
                injection_removed: sanitized.removed_sentences.min(u32::MAX as usize) as u32,
                excerpt: safe_excerpt,
                links: safe_links,
            };
            session.usage.chars = session
                .usage
                .chars
                .saturating_add(page.excerpt.chars().count());
            session.pages.insert(url.to_owned(), page.clone());
            session.add_citation(url)?;
            trim_oldest_pages(&mut session.pages);
            session.updated_at = wall;
            Ok(page)
        })
    }

    pub fn cached_page(
        &self,
        scope: &ResearchScope,
        url: &str,
        time_sensitive: bool,
    ) -> Result<Option<PageEvidence>, ResearchError> {
        let Some(session) = self.snapshot(scope)? else {
            return Ok(None);
        };
        let Some(page) = session.pages.get(url).cloned() else {
            return Ok(None);
        };
        let ttl = if time_sensitive || page.time_sensitive {
            PAGE_FRESH_TTL_SECONDS
        } else {
            PAGE_STABLE_TTL_SECONDS
        };
        if self.wall_clock.unix_seconds().saturating_sub(page.fetched_at) <= ttl {
            Ok(Some(page))
        } else {
            Ok(None)
        }
    }

    pub fn add_finding(
        &self,
        scope: &ResearchScope,
        topic: &str,
        text: &str,
        source_urls: &[String],
    ) -> Result<ResearchFinding, ResearchError> {
        if source_urls.len() > 24 {
            return Err(ResearchError::LimitExceeded("finding sources"));
        }
        let topic = bounded_text(topic.trim(), 200);
        let text = bounded_text(text.trim(), 4_000);
        if topic.is_empty() || text.is_empty() {
            return Err(ResearchError::InvalidInput("finding"));
        }
        self.mutate(scope, |session, wall, _mono| {
            if session.status != ResearchStatus::Running {
                return Err(ResearchError::NotRunning);
            }
            let unique_sources = source_urls.iter().cloned().collect::<BTreeSet<_>>();
            let new_citations = unique_sources
                .iter()
                .filter(|url| !session.citation_order.contains(*url))
                .count();
            if session.citation_order.len().saturating_add(new_citations) > MAX_CITATIONS {
                return Err(ResearchError::LimitExceeded("citations"));
            }
            let mut sources = Vec::new();
            for url in source_urls {
                if !session.known_urls().contains(url) {
                    return Err(ResearchError::UnknownSource);
                }
                let id = session.add_citation(url)?;
                if !sources.contains(&id) {
                    sources.push(id);
                }
            }
            if session.findings.values().map(Vec::len).sum::<usize>() >= MAX_FINDINGS {
                return Err(ResearchError::LimitExceeded("findings"));
            }
            let finding = ResearchFinding {
                topic: topic.clone(),
                text: text.clone(),
                sources,
            };
            session
                .findings
                .entry(topic.clone())
                .or_default()
                .push(finding.clone());
            session.updated_at = wall;
            Ok(finding)
        })
    }

    pub fn finish_subtopic(&self, scope: &ResearchScope, topic: &str) -> Result<(), ResearchError> {
        let topic = bounded_text(topic.trim(), 200);
        if topic.is_empty() {
            return Err(ResearchError::InvalidInput("subtopic"));
        }
        self.mutate(scope, |session, wall, _mono| {
            if session.status != ResearchStatus::Running {
                return Err(ResearchError::NotRunning);
            }
            session.done_subtopics.insert(topic.clone());
            session.updated_at = wall;
            Ok(())
        })
    }

    pub(super) fn mutate<R>(
        &self,
        scope: &ResearchScope,
        mut update: impl FnMut(&mut ResearchSession, i64, Duration) -> Result<R, ResearchError>,
    ) -> Result<R, ResearchError> {
        let wall = self.wall_clock.unix_seconds();
        let mono = self.monotonic_clock.now();
        let mut output = None;
        self.repository.transact(scope, &mut |slot| {
            let Some(session) = slot.as_mut() else {
                return Err(ResearchError::NoSession);
            };
            if session.is_expired(wall) {
                *slot = None;
                return Err(ResearchError::Expired);
            }
            if session.status == ResearchStatus::Running && session.run_started_at.is_none() {
                session.pause_at(mono, wall, "recovered_after_restart");
            }
            let update_result = update(session, wall, mono);
            // A rejected operation still accounts for active time before the repository commits
            // its error-path state; pause/terminal transitions already clear the start instant.
            session.checkpoint_elapsed(mono);
            output = Some(update_result?);
            Ok(())
        })?;
        output.ok_or(ResearchError::Repository("research operation returned no value"))
    }
}

pub(super) fn ensure_running(
    session: &mut ResearchSession,
    wall: i64,
    mono: Duration,
    cancellation: Option<&CancelToken>,
) -> Result<(), ResearchError> {
    if session.status != ResearchStatus::Running {
        return if session.status.is_terminal() {
            Err(ResearchError::Finished)
        } else {
            Err(ResearchError::NotRunning)
        };
    }
    if cancellation.is_some_and(CancelToken::is_cancelled) {
        session.pause_at(mono, wall, "cancelled");
        return Err(ResearchError::Cancelled);
    }
    if session.elapsed_seconds(mono) >= u64::from(session.limits.max_seconds) {
        session.pause_at(mono, wall, "time_budget");
        return Err(ResearchError::BudgetExceeded("time"));
    }
    Ok(())
}

pub(super) fn remaining(session: &ResearchSession, mono: Duration) -> BudgetRemaining {
    let elapsed = session.elapsed_seconds(mono);
    let seconds_left = u64::from(session.limits.max_seconds).saturating_sub(elapsed);
    BudgetRemaining {
        searches: session.limits.max_searches.saturating_sub(session.usage.searches),
        pages: session.limits.max_pages.saturating_sub(session.usage.pages),
        seconds: seconds_left.min(u64::from(u32::MAX)) as u32,
        chars: session.remaining_chars(),
    }
}

pub(super) fn search_key(query: &str, kind: SearchKind) -> String {
    format!("{}|{}", normalize_query(query), kind.key())
}

pub fn normalize_query(query: &str) -> String {
    let mut normalized = String::with_capacity(query.len());
    let mut pending_space = false;
    for character in query.trim().chars() {
        let mapped = match character {
            'ي' | 'ى' => 'ی',
            'ك' => 'ک',
            '\u{200c}' | '\u{200d}' | '\u{feff}' => ' ',
            c if c.is_whitespace() => ' ',
            c => c,
        };
        if mapped == ' ' {
            pending_space = !normalized.is_empty();
        } else {
            if pending_space {
                normalized.push(' ');
                pending_space = false;
            }
            normalized.extend(mapped.to_lowercase());
        }
    }
    normalized
}

pub(super) fn bounded_text(value: &str, max_chars: usize) -> String {
    value.chars().take(max_chars).collect()
}

pub(super) fn trim_oldest_searches(searches: &mut BTreeMap<String, SearchCacheEntry>) {
    while searches.len() > 64 {
        let oldest = searches
            .iter()
            .min_by_key(|(_, entry)| entry.saved_at)
            .map(|(key, _)| key.clone());
        if let Some(key) = oldest {
            searches.remove(&key);
        } else {
            break;
        }
    }
}

pub(super) fn trim_oldest_pages(pages: &mut BTreeMap<String, PageEvidence>) {
    while pages.len() > 64 {
        let oldest = pages
            .iter()
            .min_by_key(|(_, page)| page.fetched_at)
            .map(|(key, _)| key.clone());
        if let Some(key) = oldest {
            pages.remove(&key);
        } else {
            break;
        }
    }
}

/// Checks only URL shape and provenance. DNS/IP/redirect/proxy/SSRF checks belong to the
/// network adapter and must run again immediately before connecting.
pub fn valid_http_url(value: &str) -> bool {
    if value.is_empty()
        || value.len() > 2_048
        || value
            .chars()
            .any(|character| character.is_whitespace() || character.is_control() || character == '\\')
    {
        return false;
    }
    let Some((scheme, remainder)) = value.split_once("://") else {
        return false;
    };
    if !scheme.eq_ignore_ascii_case("http") && !scheme.eq_ignore_ascii_case("https") {
        return false;
    }
    let authority = remainder.split(|character| matches!(character, '/' | '?' | '#')).next().unwrap_or("");
    !authority.is_empty()
        && !authority.contains('@')
        && !authority.starts_with('.')
        && !authority.ends_with('.')
}

