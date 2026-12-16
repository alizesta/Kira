//! Per-session generations, freshness, budgets and a capacity-bounded latest-frame queue.
use std::collections::{HashMap, HashSet, VecDeque};
use std::time::Duration;

pub const MAX_PAYLOAD_BYTES: usize = 4 * 1024 * 1024;

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct FrameContext {
    pub frame_id: String,
    pub session_id: String,
    pub generation: u64,
    pub captured_at: Duration,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Route {
    Live,
    Analysis,
    Drop(&'static str),
}

pub struct FrameJob {
    pub context: FrameContext,
    pub payload: Vec<u8>,
}

#[derive(Clone, Copy, Debug)]
pub struct Budget {
    pub per_minute: usize,
    pub min_interval: Duration,
}

impl Default for Budget {
    /// Conservative default: at most 12 analysed frames a minute, one per second.
    fn default() -> Self {
        Self {
            per_minute: 12,
            min_interval: Duration::from_secs(1),
        }
    }
}

pub struct Orchestrator {
    capacity: usize,
    max_age: Duration,
    default_budget: Budget,
    generations: HashMap<String, u64>,
    sent: HashMap<String, VecDeque<Duration>>,
    decisions: HashMap<String, Route>,
    reserved: HashMap<String, (String, Duration)>,
    pending: VecDeque<FrameJob>,
    in_flight: HashSet<String>,
    next: u64,
    pub dropped_pending: u64,
    pub cancelled: u64,
}

impl Orchestrator {
    pub fn new(capacity: usize, max_age: Duration, default_budget: Budget) -> Self {
        Self {
            capacity: capacity.max(1),
            max_age,
            default_budget,
            generations: HashMap::new(),
            sent: HashMap::new(),
            decisions: HashMap::new(),
            reserved: HashMap::new(),
            pending: VecDeque::new(),
            in_flight: HashSet::new(),
            next: 0,
            dropped_pending: 0,
            cancelled: 0,
        }
    }

    pub fn context(&mut self, session: &str, now: Duration) -> FrameContext {
        self.next += 1;
        let generation = *self.generations.entry(session.into()).or_insert(0);
        FrameContext {
            frame_id: format!("f{}", self.next),
            session_id: session.into(),
            generation,
            captured_at: now,
        }
    }

    pub fn set_budget(&mut self, budget: Budget) {
        self.default_budget = budget;
    }

    pub fn is_current(&self, c: &FrameContext) -> bool {
        c.generation == self.generations.get(&c.session_id).copied().unwrap_or(0)
    }

    /// Stale frames are evidence of nothing: old timestamp or old generation.
    pub fn is_fresh(&self, c: &FrameContext, now: Duration) -> bool {
        self.is_current(c) && now.saturating_sub(c.captured_at) <= self.max_age
    }

    fn over_budget(&mut self, session: &str, now: Duration) -> bool {
        let b = self.default_budget;
        let Some(q) = self.sent.get_mut(session) else {
            return false;
        };
        while q
            .front()
            .is_some_and(|t| now.saturating_sub(*t) >= Duration::from_secs(60))
        {
            q.pop_front();
        }
        (b.per_minute > 0 && q.len() >= b.per_minute)
            || (!b.min_interval.is_zero()
                && q.back()
                    .is_some_and(|t| now.saturating_sub(*t) < b.min_interval))
    }

    /// One route per frame; repeated calls return the first decision.
    pub fn decide(
        &mut self,
        c: &FrameContext,
        live_ready: bool,
        analysis_allowed: bool,
        now: Duration,
    ) -> Route {
        if !self.is_current(c) {
            return Route::Drop("stale_session_generation");
        }
        if !self.is_fresh(c, now) {
            return Route::Drop("stale_frame");
        }
        if let Some(r) = self.decisions.get(&c.frame_id) {
            return r.clone();
        }
        let route = if self.over_budget(&c.session_id, now) {
            Route::Drop("frame_budget_exhausted")
        } else if live_ready {
            Route::Live
        } else if analysis_allowed {
            Route::Analysis
        } else {
            Route::Drop("no_eligible_route")
        };
        if !matches!(route, Route::Drop(_)) {
            self.sent
                .entry(c.session_id.clone())
                .or_default()
                .push_back(now);
            self.reserved
                .insert(c.frame_id.clone(), (c.session_id.clone(), now));
        }
        if self.decisions.len() >= 4096 {
            // Only frames still queued or in flight need their reservation/decision;
            // `sent` keeps the rate-limit window on its own.
            let live: HashSet<&String> = self
                .in_flight
                .iter()
                .chain(self.pending.iter().map(|p| &p.context.frame_id))
                .collect();
            self.reserved.retain(|k, _| live.contains(k));
            self.decisions.retain(|k, _| live.contains(k));
        }
        self.decisions.insert(c.frame_id.clone(), route.clone());
        route
    }

    /// Return the immutable route selected for a frame while its reservation is retained.
    pub fn route_for(&self, frame_id: &str) -> Option<&Route> {
        self.decisions.get(frame_id)
    }

    fn release(&mut self, frame_id: &str) {
        self.in_flight.remove(frame_id);
        if let Some((s, t)) = self.reserved.remove(frame_id) {
            if let Some(q) = self.sent.get_mut(&s) {
                if let Some(i) = q.iter().position(|x| *x == t) {
                    q.remove(i);
                }
            }
        }
    }

    /// Keep at most `capacity` pending per session; a newer frame evicts the oldest.
    pub fn enqueue(&mut self, job: FrameJob) -> bool {
        let c = &job.context;
        if !self.is_current(c) {
            self.cancelled += 1;
            return false;
        }
        if job.payload.is_empty() || job.payload.len() > MAX_PAYLOAD_BYTES {
            return false;
        }
        if !matches!(
            self.decisions.get(&c.frame_id),
            Some(Route::Analysis | Route::Live)
        ) || !self.reserved.contains_key(&c.frame_id)
            || self.in_flight.contains(&c.frame_id)
            || self
                .pending
                .iter()
                .any(|p| p.context.frame_id == c.frame_id)
        {
            return false;
        }
        let same: Vec<usize> = self
            .pending
            .iter()
            .enumerate()
            .filter(|(_, p)| p.context.session_id == c.session_id)
            .map(|(i, _)| i)
            .collect();
        if same.len() >= self.capacity {
            if let Some(old) = self.pending.remove(same[0]) {
                self.release(&old.context.frame_id);
                self.dropped_pending += 1;
            }
        }
        self.pending.push_back(job);
        true
    }

    /// Next job for any session whose generation is still current; stale jobs are discarded.
    pub fn take(&mut self) -> Option<FrameJob> {
        while let Some(job) = self.pending.pop_front() {
            if self.is_current(&job.context) {
                self.in_flight.insert(job.context.frame_id.clone());
                return Some(job);
            }
            self.release(&job.context.frame_id);
            self.cancelled += 1;
        }
        None
    }

    pub fn finish(&mut self, frame_id: &str) {
        self.in_flight.remove(frame_id);
        // The timestamp stays in `sent` for the rate-limit window; the rollback
        // reservation and cached decision are no longer needed.
        self.reserved.remove(frame_id);
        self.decisions.remove(frame_id);
    }

    /// Release a reservation when capture or downstream processing fails.
    pub fn abandon(&mut self, frame_id: &str) {
        self.release(frame_id);
        self.decisions.remove(frame_id);
    }

    /// Cancel one session: bump its generation and drop its queued frames. Others are untouched.
    pub fn cancel_session(&mut self, session: &str) -> u64 {
        let g = self.generations.entry(session.into()).or_insert(0);
        *g += 1;
        let gen = *g;
        let ids: Vec<String> = self
            .pending
            .iter()
            .filter(|p| p.context.session_id == session)
            .map(|p| p.context.frame_id.clone())
            .collect();
        self.pending.retain(|p| p.context.session_id != session);
        for id in ids {
            self.release(&id);
            self.cancelled += 1;
        }
        gen
    }

    /// `(reserved, decisions)` entries held; bounded regardless of how many frames completed.
    pub fn bookkeeping_len(&self) -> (usize, usize) {
        (self.reserved.len(), self.decisions.len())
    }

    pub fn pending_len(&self) -> usize {
        self.pending.len()
    }
}
