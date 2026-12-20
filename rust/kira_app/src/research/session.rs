//! `ResearchSession` behavior: budgets, citations, pause/resume checkpoints and state validation.

#[allow(unused_imports)]
use super::*;

impl ResearchSession {
    pub(super) fn new(topic: String, limits: ResearchLimits, wall_now: i64, mono_now: Duration) -> Self {
        Self {
            schema_version: SESSION_SCHEMA_VERSION,
            topic,
            status: ResearchStatus::Running,
            created_at: wall_now,
            updated_at: wall_now,
            limits,
            usage: ResearchUsage::default(),
            subtopics: Vec::new(),
            done_subtopics: BTreeSet::new(),
            searches: BTreeMap::new(),
            pages: BTreeMap::new(),
            user_urls: BTreeSet::new(),
            citation_order: Vec::new(),
            findings: BTreeMap::new(),
            errors: Vec::new(),
            engine_note: String::new(),
            stop_reason: String::new(),
            rounds: 0,
            run_started_at: Some(mono_now),
        }
    }

    /// Whether this Running session still has a monotonic clock from the current process.
    /// Durable repositories use this to recover sessions after restart without accessing internals.
    pub fn has_process_clock(&self) -> bool {
        self.run_started_at.is_some()
    }

    /// Validate the public persisted session document before a repository accepts it.
    pub fn is_valid_persisted_state(&self) -> bool {
        self.valid_persisted_state()
    }

    pub fn elapsed_seconds(&self, mono_now: Duration) -> u64 {
        self.usage.elapsed_seconds.saturating_add(
            self.run_started_at
                .map(|started| mono_now.saturating_sub(started).as_secs())
                .unwrap_or(0),
        )
    }

    pub fn is_expired(&self, wall_now: i64) -> bool {
        wall_now.saturating_sub(self.updated_at) > SESSION_TTL_SECONDS
    }

    pub(super) fn pause_at(&mut self, mono_now: Duration, wall_now: i64, reason: &str) {
        if let Some(started) = self.run_started_at.take() {
            self.usage.elapsed_seconds = self
                .usage
                .elapsed_seconds
                .saturating_add(mono_now.saturating_sub(started).as_secs());
        }
        self.status = ResearchStatus::Paused;
        self.stop_reason = bounded_text(reason, 120);
        self.updated_at = wall_now;
    }

    pub(super) fn checkpoint_elapsed(&mut self, mono_now: Duration) {
        if let Some(started) = self.run_started_at {
            self.usage.elapsed_seconds = self
                .usage
                .elapsed_seconds
                .saturating_add(mono_now.saturating_sub(started).as_secs());
            self.run_started_at = Some(mono_now);
        }
    }

    pub(super) fn add_citation(&mut self, url: &str) -> Result<u32, ResearchError> {
        if let Some(index) = self.citation_order.iter().position(|known| known == url) {
            return Ok(index as u32 + 1);
        }
        if self.citation_order.len() >= MAX_CITATIONS {
            return Err(ResearchError::LimitExceeded("citations"));
        }
        self.citation_order.push(url.to_owned());
        Ok(self.citation_order.len() as u32)
    }

    pub(super) fn known_urls(&self) -> BTreeSet<String> {
        let mut known = self.user_urls.clone();
        known.extend(self.citation_order.iter().cloned());
        for search in self.searches.values() {
            known.extend(search.results.iter().map(|hit| hit.url.clone()));
        }
        for page in self.pages.values() {
            known.insert(page.url.clone());
            known.extend(page.links.iter().cloned());
        }
        known
    }

    pub(super) fn remaining_chars(&self) -> usize {
        self.limits.max_chars.saturating_sub(self.usage.chars)
    }

    pub(super) fn valid_persisted_state(&self) -> bool {
        let finding_count = self.findings.values().map(Vec::len).sum::<usize>();
        let citation_set = self.citation_order.iter().collect::<BTreeSet<_>>();
        self.schema_version == SESSION_SCHEMA_VERSION
            && !self.topic.trim().is_empty()
            && self.topic.chars().count() <= 500
            && !self.topic.chars().any(char::is_control)
            && self.limits == self.limits.clamped()
            && self.usage.searches <= self.limits.max_searches
            && self.usage.pages <= self.limits.max_pages
            && self.usage.chars <= self.limits.max_chars
            && self.subtopics.len() <= 64
            && self.done_subtopics.len() <= 64
            && self.searches.len() <= 64
            && self.pages.len() <= 64
            && self.user_urls.len() <= 24
            && self.citation_order.len() <= MAX_CITATIONS
            && citation_set.len() == self.citation_order.len()
            && self.citation_order.iter().all(|url| valid_http_url(url))
            && self.user_urls.iter().all(|url| valid_http_url(url))
            && self.errors.len() <= 64
            && self.engine_note.chars().count() <= 500
            && self.stop_reason.chars().count() <= 120
            && self.rounds <= 256
            && finding_count <= MAX_FINDINGS
            && self.searches.iter().all(|(key, entry)| {
                key == &search_key(&entry.query, entry.kind)
                    && !entry.query.is_empty()
                    && entry.query.chars().count() <= MAX_QUERY_CHARS
                    && entry.provider.chars().count() <= 80
                    && entry.results.len() <= MAX_SEARCH_RESULTS
                    && entry.results.iter().all(|hit| {
                        valid_http_url(&hit.url)
                            && hit.title.chars().count() <= 300
                            && hit.snippet.chars().count() <= 1_000
                            && hit.publisher.chars().count() <= 160
                            && hit.published_at.chars().count() <= 80
                            && hit.source_kind.chars().count() <= 40
                            && hit.credibility.is_none_or(|value| value <= 100)
                    })
            })
            && self.pages.iter().all(|(key, page)| {
                key == &page.url
                    && valid_http_url(&page.url)
                    && page.title.chars().count() <= 300
                    && page.publisher.chars().count() <= 160
                    && page.published_at.chars().count() <= 80
                    && page.excerpt.chars().count() <= MAX_PAGE_EXCERPT_CHARS
                    && page.injection_removed <= MAX_PAGE_EXCERPT_CHARS as u32
                    && page.links.len() <= MAX_PAGE_LINKS
                    && page.links.iter().all(|url| valid_http_url(url))
            })
            && self.findings.iter().all(|(topic, entries)| {
                !topic.is_empty()
                    && topic.chars().count() <= 200
                    && entries.iter().all(|finding| {
                        finding.topic.as_str() == topic.as_str()
                            && !finding.text.is_empty()
                            && finding.text.chars().count() <= 4_000
                            && finding.sources.len() <= 24
                            && finding.sources.iter().all(|source| {
                                *source > 0 && (*source as usize) <= self.citation_order.len()
                            })
                    })
            })
    }
}
