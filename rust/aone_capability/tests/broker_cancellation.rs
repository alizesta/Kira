//! BUG-067: cancellation latency, single-flight ownership and bounded worker capacity.
use aone_capability::authorize::*;
use aone_capability::broker::*;
use aone_capability::catalogue::*;
use aone_core::kernel::ManualClock;
use serde_json::json;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

fn args(v: serde_json::Value) -> Args {
    v.as_object().cloned().unwrap_or_default()
}

fn ctx() -> AuthContext {
    AuthContext {
        character_id: "kira".into(),
        session_id: "s1".into(),
        run_id: "r1".into(),
        workspace: None,
        user_text: String::new(),
    }
}

fn authorizer(timeout: Duration) -> Authorizer {
    let mut catalogue = Catalogue::new();
    let mut capability = Capability::new("fs.read", Permission::Read, "py");
    capability.args = vec![ArgSpec::new("path", ArgType::Str, true)];
    capability.timeout = timeout;
    catalogue.register(capability).unwrap();
    Authorizer::new(catalogue, 1)
}

fn allowed(decision: Decision) -> Authorized {
    match decision {
        Decision::Allow(authorized) => authorized,
        other => panic!("expected allow, got {other:?}"),
    }
}

fn call(authorizer: &Authorizer, path: &str) -> Authorized {
    allowed(authorizer.authorize(&ctx(), "fs.read", &args(json!({ "path": path }))))
}

fn wait_until(mut predicate: impl FnMut() -> bool) -> bool {
    let deadline = Instant::now() + Duration::from_secs(3);
    while Instant::now() < deadline {
        if predicate() {
            return true;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    predicate()
}

struct CooperativeAdapter {
    starts: AtomicUsize,
    finished: AtomicUsize,
}

impl Adapter for CooperativeAdapter {
    fn execute(&self, _: &str, _: &Args, cancel: &AtomicBool) -> Result<String, AdapterError> {
        let call = self.starts.fetch_add(1, Ordering::SeqCst);
        if call == 0 {
            while !cancel.load(Ordering::SeqCst) {
                std::thread::sleep(Duration::from_millis(5));
            }
            self.finished.fetch_add(1, Ordering::SeqCst);
            return Ok("late".into());
        }
        self.finished.fetch_add(1, Ordering::SeqCst);
        Ok("ok".into())
    }
}

#[test]
fn cancellation_returns_promptly_and_keeps_worker_ownership_until_exit() {
    let authorizer = authorizer(Duration::from_secs(5));
    let adapter = Arc::new(CooperativeAdapter {
        starts: AtomicUsize::new(0),
        finished: AtomicUsize::new(0),
    });
    let mut broker = ExecutionBroker::new(Arc::new(ManualClock::new(0)));
    broker.register("py", adapter.clone());
    let authorized = call(&authorizer, "slow");
    let cancel = Arc::new(AtomicBool::new(false));
    let toggler = cancel.clone();
    let trigger = std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(40));
        toggler.store(true, Ordering::SeqCst);
    });
    let started = Instant::now();
    let result = broker.execute(&authorized, &cancel);
    let elapsed = started.elapsed();
    trigger.join().unwrap();

    assert_eq!(result.status, Status::Cancelled);
    assert!(
        elapsed < Duration::from_millis(750),
        "cancel must not wait for the adapter or deadline (took {elapsed:?})"
    );
    assert!(
        wait_until(|| adapter.finished.load(Ordering::SeqCst) == 1),
        "cooperative adapter should observe cancellation and exit"
    );
    // Give the worker slot drop a chance to complete, then verify the digest is reusable.
    std::thread::sleep(Duration::from_millis(30));
    let retry = broker.execute(&authorized, &AtomicBool::new(false));
    assert_eq!((retry.status, retry.text.as_str()), (Status::Ok, "ok"));
    assert_eq!(adapter.starts.load(Ordering::SeqCst), 2);

    // The late worker result ("late") must never be journaled as a second terminal outcome.
    let journal = broker.recent(20);
    let for_call: Vec<_> = journal
        .iter()
        .filter(|entry| entry.args.contains("path=slow"))
        .collect();
    assert_eq!(for_call.len(), 2, "expected Cancelled + final Ok only: {for_call:?}");
    assert_eq!(for_call[0].status, Status::Cancelled);
    assert_eq!(for_call[1].status, Status::Ok);
    assert!(for_call.iter().all(|entry| entry.summary != "late"));
}

struct GatedAdapter {
    calls: AtomicUsize,
    finished: AtomicUsize,
    release: AtomicBool,
}

impl Adapter for GatedAdapter {
    fn execute(&self, _: &str, _: &Args, _: &AtomicBool) -> Result<String, AdapterError> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        while !self.release.load(Ordering::SeqCst) {
            std::thread::sleep(Duration::from_millis(5));
        }
        self.finished.fetch_add(1, Ordering::SeqCst);
        Ok("done".into())
    }
}

#[test]
fn timed_out_non_cooperative_workers_stay_in_flight_and_capacity_is_bounded() {
    let authorizer = authorizer(Duration::from_millis(25));
    let adapter = Arc::new(GatedAdapter {
        calls: AtomicUsize::new(0),
        finished: AtomicUsize::new(0),
        release: AtomicBool::new(false),
    });
    let mut broker = ExecutionBroker::new(Arc::new(aone_core::kernel::SystemMonotonic::new()));
    broker.register("py", adapter.clone());

    // Fill every worker slot with non-cooperative timed-out workers.
    let mut calls = Vec::new();
    for index in 0..MAX_ACTIVE_WORKERS {
        calls.push((format!("p{index}"), call(&authorizer, &format!("p{index}"))));
    }
    for (path, authorized) in &calls {
        let result = broker.execute(authorized, &AtomicBool::new(false));
        assert_eq!(result.status, Status::Timeout, "path {path} should time out");
    }
    assert_eq!(adapter.calls.load(Ordering::SeqCst), MAX_ACTIVE_WORKERS);

    // The same digest must still be treated as running while its timed-out worker is alive.
    let duplicate = broker.execute(&calls[0].1, &AtomicBool::new(false));
    assert_eq!(duplicate.status, Status::Blocked);
    assert_eq!(duplicate.text, "already_running");

    // No new worker may start once the capacity is exhausted.
    let overflow = call(&authorizer, "overflow");
    let blocked = broker.execute(&overflow, &AtomicBool::new(false));
    assert_eq!(blocked.status, Status::Blocked);
    assert_eq!(blocked.text, "execution_capacity");
    assert_eq!(adapter.calls.load(Ordering::SeqCst), MAX_ACTIVE_WORKERS);

    // Release the non-cooperative workers; capacity and single-flight recover only after exit.
    adapter.release.store(true, Ordering::SeqCst);
    assert!(
        wait_until(|| adapter.finished.load(Ordering::SeqCst) == MAX_ACTIVE_WORKERS),
        "all released workers should finish"
    );
    let retried = wait_until(|| {
        let result = broker.execute(&overflow, &AtomicBool::new(false));
        result.status == Status::Ok
    });
    assert!(retried, "capacity should recover after workers exit");
    assert_eq!(adapter.calls.load(Ordering::SeqCst), MAX_ACTIVE_WORKERS + 1);

    // Exactly one terminal Timeout journal entry for the original digest, plus the retry Ok.
    let journal = broker.recent(JOURNAL_SIZE);
    let timed_out: Vec<_> = journal
        .iter()
        .filter(|entry| entry.args.contains("path=p0") && entry.status == Status::Timeout)
        .collect();
    assert_eq!(timed_out.len(), 1);
    let late_success: Vec<_> = journal
        .iter()
        .filter(|entry| entry.args.contains("path=p0") && entry.status == Status::Ok)
        .collect();
    assert!(late_success.is_empty(), "late timed-out worker must not publish a result");
}

struct SleepFirstAdapter {
    starts: AtomicUsize,
}

impl Adapter for SleepFirstAdapter {
    fn execute(&self, _: &str, _: &Args, _: &AtomicBool) -> Result<String, AdapterError> {
        if self.starts.fetch_add(1, Ordering::SeqCst) == 0 {
            std::thread::sleep(Duration::from_millis(220));
        }
        Ok("done".into())
    }
}

#[test]
fn cancellation_is_fast_even_for_a_non_cooperative_adapter() {
    let authorizer = authorizer(Duration::from_secs(5));
    let adapter = Arc::new(SleepFirstAdapter {
        starts: AtomicUsize::new(0),
    });
    let mut broker = ExecutionBroker::new(Arc::new(aone_core::kernel::SystemMonotonic::new()));
    broker.register("py", adapter.clone());
    let authorized = call(&authorizer, "sleepy");
    let cancel = Arc::new(AtomicBool::new(false));
    let toggler = cancel.clone();
    let trigger = std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(30));
        toggler.store(true, Ordering::SeqCst);
    });
    let started = Instant::now();
    let result = broker.execute(&authorized, &cancel);
    let elapsed = started.elapsed();
    trigger.join().unwrap();
    assert_eq!(result.status, Status::Cancelled);
    assert!(
        elapsed < Duration::from_millis(180),
        "cancel must return promptly without waiting for a non-cooperative adapter (took {elapsed:?})"
    );
    let duplicate = broker.execute(&authorized, &AtomicBool::new(false));
    assert_eq!(duplicate.status, Status::Blocked);
    assert_eq!(duplicate.text, "already_running");
    // Wait for the original worker to exit, then the digest is reusable.
    assert!(wait_until(|| {
        let retry = broker.execute(&authorized, &AtomicBool::new(false));
        retry.status == Status::Ok
    }));
    assert_eq!(adapter.starts.load(Ordering::SeqCst), 2);
}
