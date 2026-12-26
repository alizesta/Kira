//! The one execution broker. It never decides permission: it runs only `Authorized` calls
//! through registered backend adapters, with cancellation, deadline, output bounds, redaction,
//! no-blind-repeat, single-flight per digest and an audit journal.
use crate::authorize::{Args, Authorized};
use aone_core::kernel::MonotonicClock;
use aone_harness_core::RepeatGuard;
use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

pub const JOURNAL_SIZE: usize = 300;
/// Upper bound on adapter worker threads that may exist at once, including
/// non-cooperative workers that outlived their caller's timeout/cancellation.
pub const MAX_ACTIVE_WORKERS: usize = 8;
const PRIVATE_PARAMS: [&str; 9] = [
    "text", "content", "body", "password", "secret", "token", "key", "quote", "message",
];


#[derive(Debug, Eq, PartialEq)]
pub enum AdapterError {
    /// This backend cannot run here; the next one in the chain is tried.
    Unavailable,
    Failed(String),
}

pub trait Adapter: Send + Sync {
    fn execute(
        &self,
        capability: &str,
        args: &Args,
        cancel: &AtomicBool,
    ) -> Result<String, AdapterError>;
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Status {
    Ok,
    Error,
    Timeout,
    Cancelled,
    Blocked,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ExecResult {
    pub status: Status,
    pub text: String,
    pub backend: String,
    pub ms: u64,
    pub confirmed: bool,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct JournalEntry {
    pub capability: String,
    pub status: Status,
    pub backend: String,
    pub confirmed: bool,
    pub verified: bool,
    pub args: String,
    pub summary: String,
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// Mask secrets using the central structured redactor shared across AOne boundaries
/// (BUG-068): JSON quoted/multiline values, Bearer/JWT/PEM/provider tokens and text.
pub fn redact(text: &str) -> String {
    aone_core::redaction::redact_text(text)
}

pub fn args_brief(args: &Args) -> String {
    let parts: Vec<String> = args
        .iter()
        .map(|(k, v)| {
            let raw = v
                .as_str()
                .map(str::to_string)
                .unwrap_or_else(|| v.to_string());
            if PRIVATE_PARAMS.contains(&k.as_str()) || aone_core::redaction::is_sensitive_key(k) {
                format!("{k}=<{} chars>", raw.chars().count())
            } else {
                let redacted = redact(&raw);
                format!("{k}={}", redacted.chars().take(60).collect::<String>())
            }
        })
        .collect();
    redact(&parts.join(", ")).chars().take(160).collect()
}

fn clip(text: &str, max: usize) -> String {
    if text.chars().count() <= max {
        return text.to_string();
    }
    let mut s: String = text.chars().take(max).collect();
    s.push_str("\n[... output clipped ...]");
    s
}

#[derive(Default)]
struct Inner {
    journal: VecDeque<JournalEntry>,
    repeat: RepeatGuard,
    /// Digests with a logical call or an outstanding adapter worker (single-flight).
    in_flight: HashSet<String>,
    logical_calls: HashSet<String>,
    worker_counts: HashMap<String, usize>,
    active_workers: usize,
    reaper: Vec<std::thread::JoinHandle<()>>,
}

/// Owns one adapter worker's capacity reservation and the digest's single-flight
/// membership until the worker actually exits, even after the caller stopped waiting.
struct WorkerSlot {
    inner: Arc<Mutex<Inner>>,
    digest: String,
}

impl Drop for WorkerSlot {
    fn drop(&mut self) {
        let mut g = lock(&self.inner);
        g.active_workers = g.active_workers.saturating_sub(1);
        let mut zero = false;
        if let Some(count) = g.worker_counts.get_mut(&self.digest) {
            *count = count.saturating_sub(1);
            if *count == 0 {
                zero = true;
            }
        }
        if zero {
            g.worker_counts.remove(&self.digest);
            if !g.logical_calls.contains(&self.digest) {
                g.in_flight.remove(&self.digest);
            }
        }
    }
}

/// Releases the logical part of single-flight membership when `execute` returns.
/// If a timed-out/cancelled worker still runs, `WorkerSlot` keeps the digest in flight.
struct LogicalCallGuard {
    inner: Arc<Mutex<Inner>>,
    digest: String,
}

impl Drop for LogicalCallGuard {
    fn drop(&mut self) {
        let mut g = lock(&self.inner);
        g.logical_calls.remove(&self.digest);
        if g.worker_counts.get(&self.digest).copied().unwrap_or(0) == 0 {
            g.in_flight.remove(&self.digest);
        }
    }
}

enum WaitOutcome {
    Result(Result<String, AdapterError>),
    Timeout,
    Cancelled,
}

/// Run the adapter on a worker thread. Cancellation returns promptly after raising the
/// worker's private cancel flag instead of waiting for the adapter. Timeout returns
/// promptly as well; the worker's `WorkerSlot` remains owned until the thread exits so
/// detached non-cooperative adapters cannot multiply threads or free single-flight early.
fn run_with_deadline(
    adapter: Arc<dyn Adapter>,
    capability: &str,
    args: &Args,
    cancel: &AtomicBool,
    timeout: Duration,
    slot: WorkerSlot,
) -> (WaitOutcome, Option<std::thread::JoinHandle<()>>) {
    let worker_cancel = Arc::new(AtomicBool::new(false));
    let (tx, rx) = std::sync::mpsc::channel();
    let (id, args, flag) = (capability.to_owned(), args.clone(), worker_cancel.clone());
    let spawned = std::thread::Builder::new()
        .name("aone-capability-adapter".into())
        .spawn(move || {
            let out = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                adapter.execute(&id, &args, &flag)
            }))
            .unwrap_or_else(|_| Err(AdapterError::Failed("adapter panicked".into())));
            // Release the reservation before reporting completion so a caller that
            // observes the result never races a still-held single-flight digest.
            drop(slot);
            let _ = tx.send(out);
        });
    let handle = match spawned {
        Ok(handle) => handle,
        Err(_) => {
            return (
                WaitOutcome::Result(Err(AdapterError::Failed("adapter could not start".into()))),
                None,
            )
        }
    };
    let deadline = std::time::Instant::now() + timeout;
    loop {
        if cancel.load(Ordering::SeqCst) {
            worker_cancel.store(true, Ordering::SeqCst);
            return (WaitOutcome::Cancelled, Some(handle));
        }
        let left = deadline.saturating_duration_since(std::time::Instant::now());
        if left.is_zero() {
            match rx.try_recv() {
                Ok(out) => return (WaitOutcome::Result(out), Some(handle)),
                Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                    return (
                        WaitOutcome::Result(Err(AdapterError::Failed(
                            "adapter panicked".into(),
                        ))),
                        Some(handle),
                    )
                }
                Err(std::sync::mpsc::TryRecvError::Empty) => {
                    worker_cancel.store(true, Ordering::SeqCst);
                    return (WaitOutcome::Timeout, Some(handle));
                }
            }
        }
        match rx.recv_timeout(left.min(Duration::from_millis(10))) {
            Ok(out) => return (WaitOutcome::Result(out), Some(handle)),
            Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => {
                return (
                    WaitOutcome::Result(Err(AdapterError::Failed("adapter panicked".into()))),
                    Some(handle),
                )
            }
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {}
        }
    }
}

pub struct ExecutionBroker {
    adapters: HashMap<String, Arc<dyn Adapter>>,
    clock: Arc<dyn MonotonicClock>,
    inner: Arc<Mutex<Inner>>,
}

impl ExecutionBroker {
    pub fn new(clock: Arc<dyn MonotonicClock>) -> Self {
        Self {
            adapters: HashMap::new(),
            clock,
            inner: Arc::new(Mutex::new(Inner::default())),
        }
    }

    pub fn register(&mut self, backend: &str, adapter: Arc<dyn Adapter>) -> bool {
        self.adapters.insert(backend.into(), adapter).is_none()
    }

    pub fn recent(&self, n: usize) -> Vec<JournalEntry> {
        let g = lock(&self.inner);
        g.journal.iter().rev().take(n).rev().cloned().collect()
    }

    fn reap_finished_workers(&self) {
        let finished: Vec<std::thread::JoinHandle<()>> = {
            let mut g = lock(&self.inner);
            let mut remaining = Vec::new();
            let mut finished = Vec::new();
            for handle in g.reaper.drain(..) {
                if handle.is_finished() {
                    finished.push(handle);
                } else {
                    remaining.push(handle);
                }
            }
            g.reaper = remaining;
            finished
        };
        for handle in finished {
            let _ = handle.join();
        }
    }

    fn track_worker(&self, handle: Option<std::thread::JoinHandle<()>>) {
        if let Some(handle) = handle {
            lock(&self.inner).reaper.push(handle);
        }
    }

    fn reserve_worker(&self, digest: &str) -> Option<WorkerSlot> {
        let mut g = lock(&self.inner);
        if g.active_workers >= MAX_ACTIVE_WORKERS {
            return None;
        }
        g.active_workers += 1;
        *g.worker_counts.entry(digest.to_owned()).or_insert(0) += 1;
        Some(WorkerSlot {
            inner: Arc::clone(&self.inner),
            digest: digest.to_owned(),
        })
    }

    fn finish(&self, auth: &Authorized, res: &ExecResult, side_effect_failure: bool) {
        let mut g = lock(&self.inner);
        if matches!(res.status, Status::Error | Status::Timeout) {
            g.repeat.record_failure(&auth.digest, side_effect_failure);
        }
        if g.journal.len() >= JOURNAL_SIZE {
            g.journal.pop_front();
        }
        g.journal.push_back(JournalEntry {
            capability: auth.capability.id.clone(),
            status: res.status,
            backend: res.backend.clone(),
            confirmed: res.confirmed && res.status == Status::Ok,
            verified: auth.capability.verifies && res.status == Status::Ok,
            args: args_brief(&auth.args),
            summary: redact(&res.text)
                .split_whitespace()
                .collect::<Vec<_>>()
                .join(" ")
                .chars()
                .take(220)
                .collect(),
        });
    }

    fn done(
        &self,
        auth: &Authorized,
        status: Status,
        text: &str,
        backend: &str,
        start: Duration,
        side: bool,
    ) -> ExecResult {
        let r = ExecResult {
            status,
            text: clip(&redact(text), auth.capability.max_output),
            backend: backend.into(),
            ms: self.clock.now().saturating_sub(start).as_millis() as u64,
            confirmed: auth.confirmed,
        };
        self.finish(auth, &r, side);
        r
    }

    pub fn execute(&self, auth: &Authorized, cancel: &AtomicBool) -> ExecResult {
        self.reap_finished_workers();
        let start = self.clock.now();
        let side = auth.capability.permission > crate::catalogue::Permission::Read;
        let _call_guard = {
            let mut g = lock(&self.inner);
            if !g.repeat.allows(&auth.digest) {
                drop(g);
                return self.blocked(auth, "no_blind_repeat", start);
            }
            if g.in_flight.contains(&auth.digest) {
                drop(g);
                return self.blocked_no_release(auth, "already_running", start);
            }
            if g.active_workers >= MAX_ACTIVE_WORKERS {
                drop(g);
                return self.blocked(auth, "execution_capacity", start);
            }
            g.in_flight.insert(auth.digest.clone());
            g.logical_calls.insert(auth.digest.clone());
            LogicalCallGuard {
                inner: Arc::clone(&self.inner),
                digest: auth.digest.clone(),
            }
        };
        for backend in &auth.capability.backends {
            if cancel.load(Ordering::SeqCst) {
                return self.done(auth, Status::Cancelled, "", backend, start, side);
            }
            let Some(adapter) = self.adapters.get(backend) else {
                continue;
            };
            let Some(slot) = self.reserve_worker(&auth.digest) else {
                return self.blocked(auth, "execution_capacity", start);
            };
            let (outcome, handle) = run_with_deadline(
                adapter.clone(),
                &auth.capability.id,
                &auth.args,
                cancel,
                auth.capability.timeout,
                slot,
            );
            self.track_worker(handle);
            let elapsed = self.clock.now().saturating_sub(start);
            match outcome {
                WaitOutcome::Cancelled => {
                    return self.done(auth, Status::Cancelled, "", backend, start, side);
                }
                WaitOutcome::Timeout => {
                    return self.done(auth, Status::Timeout, "deadline exceeded", backend, start, side);
                }
                WaitOutcome::Result(result) => {
                    if cancel.load(Ordering::SeqCst) {
                        return self.done(auth, Status::Cancelled, "", backend, start, side);
                    }
                    match result {
                        Err(AdapterError::Unavailable) => continue,
                        Err(AdapterError::Failed(m)) => {
                            return self.done(auth, Status::Error, &m, backend, start, side)
                        }
                        Ok(_) if elapsed > auth.capability.timeout => {
                            return self.done(
                                auth,
                                Status::Timeout,
                                "deadline exceeded",
                                backend,
                                start,
                                side,
                            )
                        }
                        Ok(text) => {
                            return self.done(auth, Status::Ok, &text, backend, start, side)
                        }
                    }
                }
            }
        }
        self.done(
            auth,
            Status::Error,
            "no backend available",
            "",
            start,
            false,
        )
    }

    fn blocked(&self, auth: &Authorized, why: &str, start: Duration) -> ExecResult {
        let r = ExecResult {
            status: Status::Blocked,
            text: why.into(),
            backend: String::new(),
            ms: self.clock.now().saturating_sub(start).as_millis() as u64,
            confirmed: false,
        };
        let mut g = lock(&self.inner);
        if g.journal.len() >= JOURNAL_SIZE {
            g.journal.pop_front();
        }
        g.journal.push_back(JournalEntry {
            capability: auth.capability.id.clone(),
            status: Status::Blocked,
            backend: String::new(),
            confirmed: false,
            verified: false,
            args: args_brief(&auth.args),
            summary: why.into(),
        });
        r
    }

    fn blocked_no_release(&self, auth: &Authorized, why: &str, start: Duration) -> ExecResult {
        self.blocked(auth, why, start)
    }
}
