//! The one execution broker. It never decides permission: it runs only `Authorized` calls
//! through registered backend adapters, with cancellation, deadline, output bounds, redaction,
//! no-blind-repeat, single-flight per digest and an audit journal.
use crate::authorize::{Args, Authorized};
use kira_core::kernel::MonotonicClock;
use kira_harness_core::RepeatGuard;
use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

pub const JOURNAL_SIZE: usize = 300;
const PRIVATE_PARAMS: [&str; 9] = [
    "text", "content", "body", "password", "secret", "token", "key", "quote", "message",
];
const SECRET_MARKERS: [&str; 7] = [
    "api_key",
    "apikey",
    "api-key",
    "token",
    "secret",
    "password",
    "authorization",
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

/// Mask the value that follows a secret-looking key (`token: abc`, `api_key=abc`).
pub fn redact(text: &str) -> String {
    let lower = text.to_lowercase();
    let mut out = String::with_capacity(text.len());
    let mut i = 0;
    while i < text.len() {
        let hit = SECRET_MARKERS
            .iter()
            .filter(|m| lower.is_char_boundary(i) && lower[i..].starts_with(**m))
            .max_by_key(|m| m.len());
        if let Some(m) = hit {
            let after = i + m.len();
            let rest = &text[after..];
            let sep = rest.len() - rest.trim_start_matches([' ', ':', '=', '"', '\'']).len();
            if sep > 0 && rest[..sep].contains([':', '=']) {
                let value_end = rest[sep..]
                    .find(char::is_whitespace)
                    .map_or(rest.len(), |p| sep + p);
                out.push_str(&text[i..after + sep]);
                out.push_str("[REDACTED]");
                i = after + value_end;
                continue;
            }
        }
        let ch = text[i..].chars().next().unwrap_or(' ');
        out.push(ch);
        i += ch.len_utf8();
    }
    out
}

pub fn args_brief(args: &Args) -> String {
    let parts: Vec<String> = args
        .iter()
        .map(|(k, v)| {
            let raw = v
                .as_str()
                .map(str::to_string)
                .unwrap_or_else(|| v.to_string());
            if PRIVATE_PARAMS.contains(&k.as_str()) {
                format!("{k}=<{} chars>", raw.chars().count())
            } else {
                format!("{k}={}", raw.chars().take(60).collect::<String>())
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
    in_flight: HashSet<String>,
}

/// Run the adapter on a worker thread and stop waiting at the deadline. On timeout the worker's
/// private cancel flag is raised so a cooperative adapter winds down, and `None` is returned
/// without waiting for it. Caller cancellation is forwarded to the worker while waiting.
fn run_with_deadline(
    adapter: Arc<dyn Adapter>,
    capability: &str,
    args: &Args,
    cancel: &AtomicBool,
    timeout: Duration,
) -> Option<Result<String, AdapterError>> {
    let worker_cancel = Arc::new(AtomicBool::new(false));
    let (tx, rx) = std::sync::mpsc::channel();
    let (id, args, flag) = (capability.to_owned(), args.clone(), worker_cancel.clone());
    let spawned = std::thread::Builder::new().name("kira-capability-adapter".into()).spawn(move || {
        let out = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| adapter.execute(&id, &args, &flag)))
            .unwrap_or_else(|_| Err(AdapterError::Failed("adapter panicked".into())));
        let _ = tx.send(out);
    });
    if spawned.is_err() {
        return Some(Err(AdapterError::Failed("adapter could not start".into())));
    }
    let deadline = std::time::Instant::now() + timeout;
    loop {
        let left = deadline.saturating_duration_since(std::time::Instant::now());
        if cancel.load(Ordering::SeqCst) {
            worker_cancel.store(true, Ordering::SeqCst);
        }
        match rx.recv_timeout(left.min(Duration::from_millis(20))) {
            Ok(out) => return Some(out),
            Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => {
                return Some(Err(AdapterError::Failed("adapter panicked".into())))
            }
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {
                if left.is_zero() {
                    worker_cancel.store(true, Ordering::SeqCst);
                    return None;
                }
            }
        }
    }
}

pub struct ExecutionBroker {
    adapters: HashMap<String, Arc<dyn Adapter>>,
    clock: Arc<dyn MonotonicClock>,
    inner: Mutex<Inner>,
}

impl ExecutionBroker {
    pub fn new(clock: Arc<dyn MonotonicClock>) -> Self {
        Self {
            adapters: HashMap::new(),
            clock,
            inner: Mutex::new(Inner::default()),
        }
    }

    pub fn register(&mut self, backend: &str, adapter: Arc<dyn Adapter>) -> bool {
        self.adapters.insert(backend.into(), adapter).is_none()
    }

    pub fn recent(&self, n: usize) -> Vec<JournalEntry> {
        let g = lock(&self.inner);
        g.journal.iter().rev().take(n).rev().cloned().collect()
    }

    fn finish(&self, auth: &Authorized, res: &ExecResult, side_effect_failure: bool) {
        let mut g = lock(&self.inner);
        g.in_flight.remove(&auth.digest);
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
            summary: redact(&res.text.split_whitespace().collect::<Vec<_>>().join(" "))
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
        let start = self.clock.now();
        let side = auth.capability.permission > crate::catalogue::Permission::Read;
        {
            let mut g = lock(&self.inner);
            if !g.repeat.allows(&auth.digest) {
                drop(g);
                return self.blocked(auth, "no_blind_repeat", start);
            }
            if !g.in_flight.insert(auth.digest.clone()) {
                drop(g);
                return self.blocked_no_release(auth, "already_running", start);
            }
        }
        for backend in &auth.capability.backends {
            if cancel.load(Ordering::SeqCst) {
                return self.done(auth, Status::Cancelled, "", backend, start, side);
            }
            let Some(adapter) = self.adapters.get(backend) else {
                continue;
            };
            let Some(result) = run_with_deadline(
                adapter.clone(),
                &auth.capability.id,
                &auth.args,
                cancel,
                auth.capability.timeout,
            ) else {
                return self.done(auth, Status::Timeout, "deadline exceeded", backend, start, side);
            };
            let elapsed = self.clock.now().saturating_sub(start);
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
                Ok(text) => return self.done(auth, Status::Ok, &text, backend, start, side),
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
