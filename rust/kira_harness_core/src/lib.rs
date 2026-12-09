//! The only Harness Run transition authority (HNS-025/026).

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Status {
    Created,
    Admitted,
    ContextReady,
    ModelTurn,
    ActionPending,
    PolicyCheck,
    ApprovalRequired,
    Paused,
    ActionRunning,
    ActionResult,
    Finalizing,
    Completed,
    Failed,
    Cancelled,
    Expired,
    SafeStop,
    RecoveryRequired,
}

#[cfg(feature = "store")]
pub mod capability;
#[cfg(feature = "store")]
pub mod durable;
#[cfg(feature = "store")]
pub mod engine;
pub mod path_policy;
#[cfg(feature = "store")]
pub mod store;

use Status::*;

pub(crate) const NAMES: [(Status, &str); 17] = [
    (Created, "created"),
    (Admitted, "admitted"),
    (ContextReady, "context_ready"),
    (ModelTurn, "model_turn"),
    (ActionPending, "action_pending"),
    (PolicyCheck, "policy_check"),
    (ApprovalRequired, "approval_required"),
    (Paused, "paused"),
    (ActionRunning, "action_running"),
    (ActionResult, "action_result"),
    (Finalizing, "finalizing"),
    (Completed, "completed"),
    (Failed, "failed"),
    (Cancelled, "cancelled"),
    (Expired, "expired"),
    (SafeStop, "safe_stop"),
    (RecoveryRequired, "recovery_required"),
];

impl Status {
    pub fn parse(name: &str) -> Option<Self> {
        NAMES.iter().find(|(_, n)| *n == name).map(|(s, _)| *s)
    }
    pub fn is_terminal(self) -> bool {
        matches!(
            self,
            Completed | Failed | Cancelled | Expired | SafeStop | RecoveryRequired
        )
    }
    fn allows(self, to: Status) -> bool {
        if self.is_terminal() {
            return false;
        }
        // Any live run may end abnormally; completion only follows finalizing.
        if to.is_terminal() && to != Completed {
            return true;
        }
        matches!(
            (self, to),
            (Created, Admitted)
                | (Admitted, ContextReady)
                | (ContextReady, ModelTurn)
                | (ModelTurn, ActionPending | Finalizing)
                | (ActionPending, PolicyCheck)
                | (PolicyCheck, ActionRunning | ApprovalRequired | ActionResult)
                | (ApprovalRequired, Paused)
                | (Paused, PolicyCheck | ActionResult)
                | (ActionRunning, ActionResult)
                | (ActionResult, ModelTurn | Finalizing)
                | (Finalizing, Completed)
        )
    }
}

/// Returns the next sequence number, or why the transition is illegal.
pub fn transition(from: &str, to: &str, sequence: u64, expected: u64) -> Result<u64, String> {
    if sequence != expected {
        return Err(format!("stale sequence {expected}, current {sequence}"));
    }
    match (Status::parse(from), Status::parse(to)) {
        (Some(a), Some(b)) if a.allows(b) => Ok(sequence + 1),
        _ => Err(format!("{from} -> {to}")),
    }
}

/// Permission levels, matching `kira/tools/sysaccess.py`.
pub const CONTROL: u8 = 2;
pub const FILE: u8 = 3;
pub const ELEVATED: u8 = 4;
pub const PROTECTED: u8 = 5;

/// "" when no confirmation is needed, else why one is. Unknown levels fail closed.
pub fn confirmation_reason(permission: u8, tainted: bool) -> &'static str {
    match permission {
        ELEVATED => "elevated",
        CONTROL | FILE if tainted => "tainted",
        1..=FILE => "",
        _ => "protected",
    }
}

pub const MAX_SAME_FAILURE: u32 = 2;

/// Per-run policy rule: an action that keeps failing is not retried blindly (HNS-175).
#[derive(Default)]
pub struct RepeatGuard(std::collections::HashMap<String, u32>);

impl RepeatGuard {
    pub fn allows(&self, key: &str) -> bool {
        self.0.get(key).copied().unwrap_or(0) < MAX_SAME_FAILURE
    }
    /// A failed action that can change something may have partly happened, so it gets no second try (HNS-035).
    pub fn record_failure(&mut self, key: &str, side_effect: bool) {
        let count = self.0.entry(key.to_owned()).or_insert(0);
        *count = if side_effect {
            MAX_SAME_FAILURE
        } else {
            count.saturating_add(1)
        };
    }
}

pub const GRANT_TTL: std::time::Duration = std::time::Duration::from_secs(300);

/// One-shot, expiring approvals bound to a digest of exactly one tool call.
#[derive(Default)]
pub struct Grants(std::collections::HashMap<String, std::time::Instant>);

impl Grants {
    pub fn grant(&mut self, digest: &str, now: std::time::Instant) {
        self.0.retain(|_, expiry| *expiry > now);
        self.0.insert(digest.to_owned(), now + GRANT_TTL);
    }
    pub fn consume(&mut self, digest: &str, now: std::time::Instant) -> bool {
        self.0.remove(digest).is_some_and(|expiry| expiry > now)
    }
    pub fn clear(&mut self) {
        self.0.clear();
    }
}

/// Per-run limits (HNS-032). Only active time counts: waiting for the owner's approval does not.
pub struct Budget {
    turns_left: u32,
    time_left: std::time::Duration,
    running_since: Option<std::time::Instant>,
}

impl Budget {
    pub fn new(max_turns: u32, max_active: std::time::Duration, now: std::time::Instant) -> Self {
        Self {
            turns_left: max_turns,
            time_left: max_active,
            running_since: Some(now),
        }
    }
    pub(crate) fn turns_left(&self) -> u32 {
        self.turns_left
    }
    pub(crate) fn remaining(&self, now: std::time::Instant) -> std::time::Duration {
        let running = self
            .running_since
            .map_or_else(Default::default, |s| now.saturating_duration_since(s));
        self.time_left.saturating_sub(running)
    }
    pub fn pause(&mut self, now: std::time::Instant) {
        if let Some(since) = self.running_since.take() {
            self.time_left = self
                .time_left
                .saturating_sub(now.saturating_duration_since(since));
        }
    }
    pub fn resume(&mut self, now: std::time::Instant) {
        self.running_since.get_or_insert(now);
    }
    pub fn expired(&self, now: std::time::Instant) -> bool {
        let running = self
            .running_since
            .map_or_else(Default::default, |s| now.saturating_duration_since(s));
        running >= self.time_left
    }
    /// "" when another model turn is allowed (and consumed), else the exhausted limit.
    pub fn take_turn(&mut self, now: std::time::Instant) -> &'static str {
        if self.expired(now) {
            "time budget exhausted"
        } else if self.turns_left == 0 {
            "turn budget exhausted"
        } else {
            self.turns_left -= 1;
            ""
        }
    }
}

#[cfg(all(feature = "python-extension", feature = "store"))]
mod python_engine;

#[cfg(feature = "python-extension")]
pub(crate) mod python {
    use pyo3::exceptions::PyValueError;
    use pyo3::prelude::*;

    #[pyfunction]
    fn transition(from: &str, to: &str, sequence: u64, expected: u64) -> PyResult<u64> {
        super::transition(from, to, sequence, expected).map_err(PyValueError::new_err)
    }

    #[pyclass(name = "RepeatGuard")]
    #[derive(Default)]
    struct PyRepeatGuard(super::RepeatGuard);

    #[pymethods]
    impl PyRepeatGuard {
        #[new]
        fn new() -> Self {
            Self::default()
        }
        fn allows(&self, key: &str) -> bool {
            self.0.allows(key)
        }
        fn record_failure(&mut self, key: &str, side_effect: bool) {
            self.0.record_failure(key, side_effect)
        }
    }

    #[pyclass(name = "Grants")]
    #[derive(Default)]
    struct PyGrants(super::Grants);

    #[pymethods]
    impl PyGrants {
        #[new]
        fn new() -> Self {
            Self::default()
        }
        fn grant(&mut self, digest: &str) {
            self.0.grant(digest, std::time::Instant::now())
        }
        fn consume(&mut self, digest: &str) -> bool {
            self.0.consume(digest, std::time::Instant::now())
        }
        fn clear(&mut self) {
            self.0.clear()
        }
    }

    #[pyclass(name = "Budget")]
    struct PyBudget(super::Budget);

    #[pymethods]
    impl PyBudget {
        #[new]
        fn new(max_turns: u32, max_active_seconds: u64) -> Self {
            Self(super::Budget::new(
                max_turns,
                std::time::Duration::from_secs(max_active_seconds),
                std::time::Instant::now(),
            ))
        }
        fn take_turn(&mut self) -> &'static str {
            self.0.take_turn(std::time::Instant::now())
        }
        fn expired(&self) -> bool {
            self.0.expired(std::time::Instant::now())
        }
        fn pause(&mut self) {
            self.0.pause(std::time::Instant::now())
        }
        fn resume(&mut self) {
            self.0.resume(std::time::Instant::now())
        }
    }

    #[cfg(feature = "store")]
    #[pyclass(name = "RunStore")]
    pub(crate) struct PyRunStore(pub(crate) std::sync::Arc<crate::store::RunStore>);

    #[cfg(feature = "store")]
    #[pymethods]
    impl PyRunStore {
        /// `path=None` keeps the store in memory (tests, incognito).
        #[new]
        #[pyo3(signature = (path=None))]
        fn new(path: Option<&str>) -> PyResult<Self> {
            let store = match path {
                Some(p) => crate::store::RunStore::open(std::path::Path::new(p)),
                None => crate::store::RunStore::in_memory(),
            };
            store.map(|store| Self(std::sync::Arc::new(store))).map_err(err)
        }
        fn create(&self, run_id: &str, character: &str, now: i64) -> PyResult<(String, u64)> {
            self.0
                .create(run_id, character, now)
                .map(|r| (r.status, r.sequence))
                .map_err(err)
        }
        fn get(&self, run_id: &str) -> PyResult<(String, u64)> {
            self.0
                .get(run_id)
                .map(|r| (r.status, r.sequence))
                .map_err(err)
        }
        /// Returns the new sequence; raises ValueError on an illegal or stale transition.
        fn apply(&self, run_id: &str, to: &str, expected: u64, now: i64) -> PyResult<u64> {
            self.0
                .apply(run_id, to, expected, now)
                .map(|r| r.sequence)
                .map_err(err)
        }
        fn stop_all(&self, now: i64) -> PyResult<usize> {
            self.0.stop_all(now).map_err(err)
        }
        fn save_pending(&self, run_id: &str, payload: &str) -> PyResult<()> {
            self.0.save_pending(run_id, payload).map_err(err)
        }
        fn take_pending(&self, run_id: &str) -> PyResult<Option<String>> {
            self.0.take_pending(run_id).map_err(err)
        }
        fn pending_all(&self) -> PyResult<Vec<(String, String)>> {
            self.0.pending_all().map_err(err)
        }
        fn put_doc(&self, name: &str, body: &str, now: i64) -> PyResult<()> {
            self.0.put_doc(name, body, now).map_err(err)
        }
        fn get_doc(&self, name: &str) -> PyResult<Option<String>> {
            self.0.get_doc(name).map_err(err)
        }
        fn set_step(&self, run_id: &str, step_id: &str, status: &str, now: i64) -> PyResult<()> {
            self.0.set_step(run_id, step_id, status, now).map_err(err)
        }
        fn steps(&self, run_id: &str) -> PyResult<Vec<(String, String)>> {
            self.0.steps(run_id).map_err(err)
        }
        fn acquire_lease(
            &self,
            resource: &str,
            run_id: &str,
            now: i64,
            ttl: i64,
        ) -> PyResult<bool> {
            self.0
                .acquire_lease(resource, run_id, now, ttl)
                .map_err(err)
        }
        fn release_lease(&self, resource: &str, run_id: &str) -> PyResult<()> {
            self.0.release_lease(resource, run_id).map_err(err)
        }
        fn claim_idempotent(&self, key: &str, run_id: &str) -> PyResult<bool> {
            self.0.claim_idempotent(key, run_id).map_err(err)
        }
        fn record_idempotent(&self, key: &str, result: &str) -> PyResult<()> {
            self.0.record_idempotent(key, result).map_err(err)
        }
        fn idempotent_result(&self, key: &str) -> PyResult<Option<String>> {
            self.0.idempotent_result(key).map_err(err)
        }
    }

    #[cfg(feature = "store")]
    fn err(e: crate::store::StoreError) -> PyErr {
        PyValueError::new_err(e.to_string())
    }

    #[pyfunction]
    fn sensitive_name(name: &str) -> bool {
        crate::path_policy::sensitive_name(name)
    }

    #[pyfunction]
    fn path_inside(path: &str, root: &str) -> bool {
        crate::path_policy::inside(path, root)
    }

    #[pyfunction]
    fn path_root_of(real: &str, roots: Vec<String>) -> Option<String> {
        crate::path_policy::root_of(real, &roots).map(str::to_owned)
    }

    /// None when allowed, else ("system", "") / ("dir", part) / ("name", "").
    #[pyfunction]
    #[pyo3(signature = (real, root, blocked_roots))]
    fn path_blocked(
        real: &str,
        root: Option<&str>,
        blocked_roots: Vec<String>,
    ) -> Option<(&'static str, String)> {
        use crate::path_policy::Blocked;
        crate::path_policy::blocked(real, root, &blocked_roots).map(|b| match b {
            Blocked::SystemRoot => ("system", String::new()),
            Blocked::SensitiveDir(part) => ("dir", part),
            Blocked::SensitiveName => ("name", String::new()),
        })
    }

    #[pyfunction]
    fn confirmation_reason(permission: u8, tainted: bool) -> &'static str {
        super::confirmation_reason(permission, tainted)
    }

    #[pymodule]
    fn kira_harness_core(m: &Bound<'_, PyModule>) -> PyResult<()> {
        m.add_class::<PyRepeatGuard>()?;
        m.add_class::<PyGrants>()?;
        m.add_class::<PyBudget>()?;
        #[cfg(feature = "store")]
        m.add_class::<PyRunStore>()?;
        #[cfg(feature = "store")]
        m.add_class::<super::python_engine::PyHarnessEngine>()?;
        m.add_function(wrap_pyfunction!(sensitive_name, m)?)?;
        m.add_function(wrap_pyfunction!(path_inside, m)?)?;
        m.add_function(wrap_pyfunction!(path_root_of, m)?)?;
        m.add_function(wrap_pyfunction!(path_blocked, m)?)?;
        m.add_function(wrap_pyfunction!(confirmation_reason, m)?)?;
        m.add_function(wrap_pyfunction!(transition, m)?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn repeats_are_blocked() {
        let mut g = RepeatGuard::default();
        g.record_failure("a", false);
        assert!(g.allows("a"));
        g.record_failure("a", false);
        assert!(!g.allows("a") && g.allows("b"));
        g.record_failure("c", true);
        assert!(!g.allows("c"));
    }

    #[test]
    fn grants_are_one_shot_and_expire() {
        let (mut g, now) = (Grants::default(), std::time::Instant::now());
        g.grant("a", now);
        assert!(g.consume("a", now) && !g.consume("a", now));
        g.grant("a", now);
        assert!(!g.consume("a", now + GRANT_TTL));
    }

    #[test]
    fn budget_ignores_paused_time() {
        let s = std::time::Duration::from_secs;
        let now = std::time::Instant::now();
        let mut b = Budget::new(2, s(10), now);
        assert_eq!(b.take_turn(now), "");
        b.pause(now + s(4));
        b.resume(now + s(100));
        assert_eq!(b.take_turn(now + s(105)), "");
        assert_eq!(b.take_turn(now + s(105)), "turn budget exhausted");
        assert_eq!(b.take_turn(now + s(106)), "time budget exhausted");
    }

    #[test]
    fn confirmations() {
        assert_eq!(confirmation_reason(1, true), "");
        assert_eq!(confirmation_reason(CONTROL, false), "");
        assert_eq!(confirmation_reason(FILE, true), "tainted");
        assert_eq!(confirmation_reason(ELEVATED, false), "elevated");
        assert_eq!(confirmation_reason(PROTECTED, false), "protected");
        assert_eq!(confirmation_reason(0, false), "protected");
    }

    #[test]
    fn guards() {
        assert_eq!(transition("created", "admitted", 0, 0), Ok(1));
        assert!(transition("created", "completed", 0, 0).is_err());
        assert!(transition("completed", "failed", 3, 3).is_err());
        assert!(transition("paused", "cancelled", 3, 2).is_err());
        assert_eq!(transition("paused", "cancelled", 3, 3), Ok(4));
    }
}
