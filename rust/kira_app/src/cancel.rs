//! Cooperative cancellation tree and the request lifecycle registry (KRP-016).
//! Cancelling a parent cancels every child; a request has exactly one terminal outcome and a
//! completion that wins the race stays completed (cancellation never fabricates a stop).

use kira_core::kernel::{Deadline, MonotonicClock, RequestId};
use std::collections::{HashMap, VecDeque};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};

#[derive(Clone, Debug, Default)]
pub struct CancelToken {
    flag: Arc<AtomicBool>,
    children: Arc<Mutex<Vec<CancelToken>>>,
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

impl CancelToken {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn child(&self) -> Self {
        self.child_with_hook(|| {})
    }

    /// Atomically links a child while checking the parent's cancel flag under the same lock.
    /// `cancel()` sets the flag before snapshotting `children`, so a racing `child()` either
    /// lands in the snapshot or observes the flag here; it can never escape cancellation.
    fn child_with_hook(&self, hook: impl FnOnce()) -> Self {
        let c = Self::new();
        let mut children = lock(&self.children);
        hook();
        if self.is_cancelled() {
            c.cancel();
        }
        children.push(c.clone());
        c
    }

    pub fn cancel(&self) {
        if !self.flag.swap(true, Ordering::SeqCst) {
            let kids: Vec<CancelToken> = lock(&self.children).clone();
            for k in kids {
                k.cancel();
            }
        }
    }

    pub fn is_cancelled(&self) -> bool {
        self.flag.load(Ordering::SeqCst)
    }

    /// The flag a blocking adapter (model stream, worker) can poll without knowing the tree.
    pub fn flag(&self) -> Arc<AtomicBool> {
        self.flag.clone()
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Outcome {
    Completed,
    Failed,
    Cancelled,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum RequestPhase {
    Admitted,
    Queued,
    Running,
    Finalizing,
    Completed,
    Failed,
    Cancelled,
}

impl RequestPhase {
    fn is_terminal(self) -> bool {
        matches!(self, Self::Completed | Self::Failed | Self::Cancelled)
    }
}

#[derive(Debug, Eq, PartialEq)]
pub enum RegistryError {
    Duplicate,
    Unknown,
    Full,
}

struct Entry {
    token: CancelToken,
    deadline: Option<Deadline>,
    phase: RequestPhase,
    outcome: Option<Outcome>,
}

/// One registry maps request IDs to their cancellation handle and terminal state.
pub struct RequestRegistry {
    max_live: usize,
    entries: Mutex<HashMap<RequestId, Entry>>,
    finished_order: Mutex<VecDeque<RequestId>>,
}

impl RequestRegistry {
    pub fn new(max_live: usize) -> Self {
        Self {
            max_live,
            entries: Mutex::new(HashMap::new()),
            finished_order: Mutex::new(VecDeque::new()),
        }
    }

    pub fn begin(
        &self,
        id: RequestId,
        deadline: Option<Deadline>,
    ) -> Result<CancelToken, RegistryError> {
        let mut e = lock(&self.entries);
        if e.contains_key(&id) {
            return Err(RegistryError::Duplicate);
        }
        if e.values().filter(|x| x.outcome.is_none()).count() >= self.max_live {
            return Err(RegistryError::Full);
        }
        let token = CancelToken::new();
        e.insert(
            id,
            Entry {
                token: token.clone(),
                deadline,
                phase: RequestPhase::Admitted,
                outcome: None,
            },
        );
        Ok(token)
    }

    /// Cooperative: returns whether the request was still live. A finished request is left untouched.
    pub fn cancel(&self, id: &RequestId) -> Result<bool, RegistryError> {
        let e = lock(&self.entries);
        let entry = e.get(id).ok_or(RegistryError::Unknown)?;
        if entry.phase.is_terminal() || entry.phase == RequestPhase::Finalizing {
            return Ok(false);
        }
        entry.token.cancel();
        Ok(true)
    }

    /// Cooperatively cancel every request that has not entered finalization.
    /// Finalizing requests have already won the completion/cancellation race and stay terminal.
    pub fn cancel_all_live(&self) -> usize {
        let entries = lock(&self.entries);
        let mut cancelled = 0;
        for entry in entries.values() {
            if entry.outcome.is_none()
                && entry.phase != RequestPhase::Finalizing
                && !entry.token.is_cancelled()
            {
                entry.token.cancel();
                cancelled += 1;
            }
        }
        cancelled
    }

    /// Records the single terminal outcome; the first one wins, later calls return the stored one.
    pub fn finish(&self, id: &RequestId, outcome: Outcome) -> Result<Outcome, RegistryError> {
        let mut e = lock(&self.entries);
        let entry = e.get_mut(id).ok_or(RegistryError::Unknown)?;
        if let Some(existing) = entry.outcome {
            return Ok(existing);
        }
        entry.phase = RequestPhase::Finalizing;
        entry.outcome = Some(outcome);
        entry.phase = match outcome {
            Outcome::Completed => RequestPhase::Completed,
            Outcome::Failed => RequestPhase::Failed,
            Outcome::Cancelled => RequestPhase::Cancelled,
        };
        lock(&self.finished_order).push_back(id.clone());
        Ok(outcome)
    }

    /// Current lifecycle phase, including terminal outcomes retained for bounded history.
    pub fn phase(&self, id: &RequestId) -> Option<RequestPhase> {
        lock(&self.entries).get(id).map(|entry| entry.phase)
    }

    /// Move an admitted request into its per-session FIFO queue.
    pub fn mark_queued(&self, id: &RequestId) -> Result<bool, RegistryError> {
        let mut entries = lock(&self.entries);
        let entry = entries.get_mut(id).ok_or(RegistryError::Unknown)?;
        if entry.phase != RequestPhase::Admitted {
            return Ok(false);
        }
        entry.phase = RequestPhase::Queued;
        Ok(true)
    }

    /// Admit execution from either the direct-dispatch or queued path.
    pub fn mark_running(&self, id: &RequestId) -> Result<bool, RegistryError> {
        let mut entries = lock(&self.entries);
        let entry = entries.get_mut(id).ok_or(RegistryError::Unknown)?;
        if !matches!(entry.phase, RequestPhase::Admitted | RequestPhase::Queued) {
            return Ok(false);
        }
        entry.phase = RequestPhase::Running;
        Ok(true)
    }

    /// Atomically claim finalization. Once this succeeds, cancellation can no longer win.
    pub fn begin_finalizing(&self, id: &RequestId) -> Result<bool, RegistryError> {
        let mut entries = lock(&self.entries);
        let entry = entries.get_mut(id).ok_or(RegistryError::Unknown)?;
        if entry.phase.is_terminal() || entry.phase == RequestPhase::Finalizing {
            return Ok(false);
        }
        entry.phase = RequestPhase::Finalizing;
        Ok(true)
    }

    /// True only for a known request that has not reached a terminal outcome.
    pub fn is_live(&self, id: &RequestId) -> bool {
        lock(&self.entries)
            .get(id)
            .is_some_and(|e| e.outcome.is_none())
    }

    pub fn outcome(&self, id: &RequestId) -> Option<Outcome> {
        lock(&self.entries).get(id).and_then(|e| e.outcome)
    }

    /// Cancels every live request whose deadline has passed.
    pub fn expire(&self, clock: &dyn MonotonicClock) -> usize {
        let e = lock(&self.entries);
        let mut n = 0;
        for entry in e.values() {
            if entry.outcome.is_none()
                && entry.phase != RequestPhase::Finalizing
                && !entry.token.is_cancelled()
                && entry.deadline.is_some_and(|d| d.expired(clock))
            {
                entry.token.cancel();
                n += 1;
            }
        }
        n
    }

    /// Drops finished entries once more than `limit` of them pile up. Recent outcomes stay
    /// queryable; a long-running Host no longer grows without bound.
    pub fn reap_finished_over(&self, limit: usize) -> usize {
        let mut entries = lock(&self.entries);
        let mut order = lock(&self.finished_order);
        let mut removed = 0;
        while order.len() > limit {
            let Some(oldest) = order.pop_front() else {
                break;
            };
            if entries
                .get(&oldest)
                .is_some_and(|entry| entry.outcome.is_some())
            {
                entries.remove(&oldest);
                removed += 1;
            }
        }
        removed
    }

    /// Drops every finished entry so the registry can be reset during controlled teardown.
    pub fn reap(&self) -> usize {
        let mut entries = lock(&self.entries);
        let mut order = lock(&self.finished_order);
        let before = entries.len();
        entries.retain(|_, v| v.outcome.is_none());
        order.clear();
        before - entries.len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use kira_core::kernel::ManualClock;
    use std::time::Duration;

    fn id(s: &str) -> RequestId {
        RequestId::new(s).unwrap()
    }

    #[test]
    fn parent_cancel_reaches_every_child_and_late_children() {
        let root = CancelToken::new();
        let (a, b) = (root.child(), root.child());
        let grand = a.child();
        root.cancel();
        assert!(a.is_cancelled() && b.is_cancelled() && grand.is_cancelled());
        assert!(root.child().is_cancelled());
    }

    #[test]
    fn child_cancel_does_not_cancel_the_parent() {
        let root = CancelToken::new();
        let c = root.child();
        c.cancel();
        assert!(!root.is_cancelled());
    }

    #[test]
    fn cancel_racing_child_registration_cancels_the_child() {
        use std::sync::{Arc, Barrier};

        // Deterministic interleaving: the child holds the parent's children lock after building
        // itself but before checking the flag, while cancel() sets the flag and waits for the lock.
        let root = CancelToken::new();
        let entered = Arc::new(Barrier::new(2));
        let release = Arc::new(Barrier::new(2));
        let entered_child = Arc::clone(&entered);
        let release_child = Arc::clone(&release);
        let child_root = root.clone();
        let handle = std::thread::spawn(move || {
            child_root.child_with_hook(|| {
                entered_child.wait();
                release_child.wait();
            })
        });
        entered.wait();
        let cancel_root = root.clone();
        let cancel_handle = std::thread::spawn(move || cancel_root.cancel());
        // Wait until cancel() has set the flag; it is now blocked on the children mutex the
        // child still owns. Releasing the child then tests the exact race window deterministically.
        while !root.is_cancelled() {
            std::thread::yield_now();
        }
        release.wait();
        let child = handle.join().unwrap();
        cancel_handle.join().unwrap();
        assert!(root.is_cancelled());
        assert!(
            child.is_cancelled(),
            "a child registered during cancel() must be cancelled"
        );
    }

    #[test]
    fn cancel_before_child_registration_is_seen_by_child() {
        let root = CancelToken::new();
        root.cancel();
        let child = root.child();
        assert!(child.is_cancelled());
    }

    #[test]
    fn completion_that_wins_the_race_stays_completed() {
        let r = RequestRegistry::new(4);
        let t = r.begin(id("r1"), None).unwrap();
        assert_eq!(
            r.finish(&id("r1"), Outcome::Completed),
            Ok(Outcome::Completed)
        );
        assert_eq!(r.cancel(&id("r1")), Ok(false));
        assert!(!t.is_cancelled());
        assert_eq!(
            r.finish(&id("r1"), Outcome::Cancelled),
            Ok(Outcome::Completed)
        );
    }

    #[test]
    fn registry_recovers_after_a_poisoned_lock() {
        let r = RequestRegistry::new(4);
        let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let _guard = r.entries.lock().unwrap();
            panic!("poison the registry lock");
        }));
        assert!(r.entries.is_poisoned());
        let request = id("after-poison");
        let token = r
            .begin(request.clone(), None)
            .expect("poison-safe lock helper recovers the guard");
        assert!(!token.is_cancelled());
        assert_eq!(
            r.finish(&request, Outcome::Completed),
            Ok(Outcome::Completed)
        );
    }

    #[test]
    fn cancel_then_terminal_is_recorded_once_and_unknown_is_an_error() {
        let r = RequestRegistry::new(4);
        let t = r.begin(id("r1"), None).unwrap();
        assert_eq!(r.cancel(&id("r1")), Ok(true));
        assert!(t.is_cancelled());
        assert_eq!(
            r.finish(&id("r1"), Outcome::Cancelled),
            Ok(Outcome::Cancelled)
        );
        assert_eq!(r.cancel(&id("zz")), Err(RegistryError::Unknown));
        assert_eq!(
            r.begin(id("r1"), None).err(),
            Some(RegistryError::Duplicate)
        );
    }

    #[test]
    fn cancel_all_live_cancels_admitted_and_running_but_not_finalizing_requests() {
        let registry = RequestRegistry::new(4);
        let admitted = id("admitted");
        let running = id("running");
        let finalizing = id("finalizing");
        let admitted_token = registry.begin(admitted.clone(), None).unwrap();
        let running_token = registry.begin(running.clone(), None).unwrap();
        let finalizing_token = registry.begin(finalizing.clone(), None).unwrap();
        registry.mark_running(&running).unwrap();
        registry.begin_finalizing(&finalizing).unwrap();

        assert_eq!(registry.cancel_all_live(), 2);
        assert!(admitted_token.is_cancelled());
        assert!(running_token.is_cancelled());
        assert!(!finalizing_token.is_cancelled());
        assert_eq!(registry.cancel_all_live(), 0);
    }

    #[test]
    fn registry_is_bounded_and_reaps_finished_requests() {
        let r = RequestRegistry::new(2);
        r.begin(id("a"), None).unwrap();
        r.begin(id("b"), None).unwrap();
        assert_eq!(r.begin(id("c"), None).err(), Some(RegistryError::Full));
        r.finish(&id("a"), Outcome::Completed).unwrap();
        assert!(r.begin(id("c"), None).is_ok());
        assert_eq!(r.reap(), 1);
    }

    #[test]
    fn reaping_keeps_only_the_most_recent_terminal_outcomes() {
        let registry = RequestRegistry::new(4);
        for index in 0..4 {
            let request = id(&format!("r{index}"));
            registry.begin(request.clone(), None).unwrap();
            registry.finish(&request, Outcome::Completed).unwrap();
        }
        assert_eq!(registry.reap_finished_over(2), 2);
        assert_eq!(registry.outcome(&id("r0")), None);
        assert_eq!(registry.outcome(&id("r1")), None);
        assert_eq!(registry.outcome(&id("r2")), Some(Outcome::Completed));
        assert_eq!(registry.outcome(&id("r3")), Some(Outcome::Completed));
    }

    #[test]
    fn request_lifecycle_enforces_admission_queue_run_and_finalization() {
        let registry = RequestRegistry::new(4);
        let request = id("lifecycle");
        registry.begin(request.clone(), None).unwrap();
        assert_eq!(registry.phase(&request), Some(RequestPhase::Admitted));

        assert!(registry.mark_queued(&request).unwrap());
        assert_eq!(registry.phase(&request), Some(RequestPhase::Queued));
        assert!(!registry.mark_queued(&request).unwrap());
        assert!(registry.mark_running(&request).unwrap());
        assert_eq!(registry.phase(&request), Some(RequestPhase::Running));
        assert!(!registry.mark_running(&request).unwrap());

        assert!(registry.begin_finalizing(&request).unwrap());
        assert_eq!(registry.phase(&request), Some(RequestPhase::Finalizing));
        assert!(!registry.begin_finalizing(&request).unwrap());
        assert_eq!(registry.cancel(&request), Ok(false));
        assert_eq!(
            registry.finish(&request, Outcome::Completed),
            Ok(Outcome::Completed)
        );
        assert_eq!(registry.phase(&request), Some(RequestPhase::Completed));
        assert_eq!(
            registry.finish(&request, Outcome::Failed),
            Ok(Outcome::Completed)
        );
    }

    #[test]
    fn direct_dispatch_can_run_and_failed_admission_can_finalize() {
        let registry = RequestRegistry::new(4);
        let direct = id("direct");
        registry.begin(direct.clone(), None).unwrap();
        assert!(registry.mark_running(&direct).unwrap());
        assert_eq!(registry.phase(&direct), Some(RequestPhase::Running));

        let rejected = id("rejected");
        registry.begin(rejected.clone(), None).unwrap();
        assert!(registry.begin_finalizing(&rejected).unwrap());
        assert_eq!(
            registry.finish(&rejected, Outcome::Failed),
            Ok(Outcome::Failed)
        );
        assert_eq!(registry.phase(&rejected), Some(RequestPhase::Failed));
    }

    #[test]
    fn deadline_sweeper_does_not_cancel_a_request_already_finalizing() {
        let clock = ManualClock::new(0);
        let registry = RequestRegistry::new(4);
        let request = id("finalizing");
        let token = registry
            .begin(
                request.clone(),
                Some(Deadline::after(&clock, Duration::from_secs(1))),
            )
            .unwrap();
        assert!(registry.begin_finalizing(&request).unwrap());
        clock.advance(Duration::from_secs(2));
        assert_eq!(registry.expire(&clock), 0);
        assert!(!token.is_cancelled());
    }

    #[test]
    fn deadlines_cancel_without_sleeping() {
        let clock = ManualClock::new(0);
        let r = RequestRegistry::new(4);
        let t = r
            .begin(
                id("slow"),
                Some(Deadline::after(&clock, Duration::from_secs(5))),
            )
            .unwrap();
        assert_eq!(r.expire(&clock), 0);
        clock.advance(Duration::from_secs(6));
        assert_eq!(r.expire(&clock), 1);
        assert!(t.is_cancelled());
    }
}
