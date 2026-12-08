//! Router-scoped health, cooldown and quota state. Time is an injected monotonic clock.
use kira_core::kernel::MonotonicClock;
use std::collections::HashMap;
use std::sync::{Mutex, MutexGuard};
use std::time::Duration;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Health {
    Unknown,
    Healthy,
    Degraded,
    Down,
}

#[derive(Clone, Debug, PartialEq)]
pub struct RouteState {
    pub health: Health,
    pub last_error: Option<String>,
    pub latency_ms: Option<f64>,
    pub failures: u32,
}

impl Default for RouteState {
    fn default() -> Self {
        Self {
            health: Health::Unknown,
            last_error: None,
            latency_ms: None,
            failures: 0,
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct QuotaBlock {
    pub reason: String,
    pub expires_at: Option<Duration>,
}

/// (provider, model) style scope.
pub type Scope = (String, String);

#[derive(Default)]
struct Inner {
    states: HashMap<String, RouteState>,
    cooldowns: HashMap<String, Duration>,
    model_cooldowns: HashMap<Scope, Duration>,
    quota: HashMap<Scope, QuotaBlock>,
}

#[derive(Default)]
pub struct ProviderRuntimeState {
    inner: Mutex<Inner>,
}

impl ProviderRuntimeState {
    pub fn new() -> Self {
        Self::default()
    }

    fn lock(&self) -> MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub fn state(&self, route_id: &str) -> RouteState {
        self.lock()
            .states
            .get(route_id)
            .cloned()
            .unwrap_or_default()
    }

    pub fn record_success(&self, route_id: &str, latency_ms: f64) {
        let mut g = self.lock();
        let s = g.states.entry(route_id.into()).or_default();
        s.health = Health::Healthy;
        s.latency_ms = Some(latency_ms);
        s.failures = 0;
        s.last_error = None;
    }

    pub fn record_failure(&self, route_id: &str, error: &str, down: bool) {
        let mut g = self.lock();
        let s = g.states.entry(route_id.into()).or_default();
        s.failures = s.failures.saturating_add(1);
        s.health = if down || s.failures >= 3 {
            Health::Down
        } else {
            Health::Degraded
        };
        s.last_error = Some(error.into());
    }

    /// Metadata-only snapshot; never creates entries and never exposes error text.
    pub fn health_snapshot(&self) -> Vec<(Health, u32, Option<f64>)> {
        self.lock()
            .states
            .values()
            .map(|s| (s.health, s.failures, s.latency_ms))
            .collect()
    }

    pub fn cooldown_remaining(&self, route_id: &str, clock: &dyn MonotonicClock) -> Duration {
        let now = clock.now();
        self.lock()
            .cooldowns
            .get(route_id)
            .map(|d| d.saturating_sub(now))
            .unwrap_or_default()
    }

    pub fn set_cooldown(&self, route_id: &str, deadline: Duration) {
        self.lock().cooldowns.insert(route_id.into(), deadline);
    }

    pub fn reset_cooldowns(&self, route_id: Option<&str>) {
        let mut g = self.lock();
        match route_id {
            Some(id) => {
                g.cooldowns.remove(id);
            }
            None => {
                g.cooldowns.clear();
                g.model_cooldowns.clear();
            }
        }
    }

    pub fn model_cooldown_remaining(&self, scope: &Scope, clock: &dyn MonotonicClock) -> Duration {
        let now = clock.now();
        let mut g = self.lock();
        match g.model_cooldowns.get(scope).copied() {
            Some(d) if d > now => d - now,
            Some(_) => {
                g.model_cooldowns.remove(scope);
                Duration::ZERO
            }
            None => Duration::ZERO,
        }
    }

    pub fn set_model_cooldown(&self, scope: Scope, deadline: Duration) {
        self.lock().model_cooldowns.insert(scope, deadline);
    }

    pub fn quota_status(&self, scope: &Scope, clock: &dyn MonotonicClock) -> Option<QuotaBlock> {
        let now = clock.now();
        let mut g = self.lock();
        let entry = g.quota.get(scope).cloned()?;
        if entry.expires_at.is_some_and(|e| e <= now) {
            g.quota.remove(scope);
            return None;
        }
        Some(entry)
    }

    pub fn set_quota_block(&self, scope: Scope, block: QuotaBlock) {
        self.lock().quota.insert(scope, block);
    }

    pub fn reset_quota_blocks(&self) {
        self.lock().quota.clear();
    }
}
