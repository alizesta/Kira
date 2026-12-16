//! OPT-053: bounded local fast path and validated action dispatch.
//!
//! * `parse_fast_command` matches only exact, low-risk, read-only phrases. Anything else returns
//!   `None` and falls through to the model unchanged.
//! * `dispatch_actions` validates the whole batch (at most `MAX_BATCH`) before running anything,
//!   runs actions strictly in order, stops at the first failure or failed post-condition, and never
//!   retries. Mutating actions are never skipped past a failure.
//! * `LatencyRecorder` computes p50/p95/p99 (nearest rank) for the measurement harness.
use crate::gateway::ToolCall;
use crate::tools::{ToolPort, ToolResult};
use serde_json::{json, Value};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

pub const MAX_BATCH: usize = 8;
const MAX_PHRASE_CHARS: usize = 48;
const MAX_ARGS_BYTES: usize = 8_192;

/// Exact normalized phrase -> (tool, arguments). Read-only tools only.
fn table(phrase: &str) -> Option<(&'static str, Value)> {
    match phrase {
        "health" | "status" | "system status" | "health check" => {
            Some(("kira_diagnostics_health", json!({})))
        }
        "capabilities" | "what can you do" | "list capabilities" => {
            Some(("kira_runtime_capabilities", json!({})))
        }
        "show logs" | "console logs" | "show console logs" => {
            Some(("kira_console_logs", json!({"limit": 50})))
        }
        _ => None,
    }
}

fn normalize(text: &str) -> Option<String> {
    let t = text.trim();
    if t.is_empty() || t.chars().count() > MAX_PHRASE_CHARS {
        return None;
    }
    let t = t.trim_end_matches(|c: char| matches!(c, '.' | '!' | '?'));
    Some(t.split_whitespace().collect::<Vec<_>>().join(" ").to_lowercase())
}

/// `Some` only for an exact known phrase; never guesses.
pub fn parse_fast_command(text: &str) -> Option<ToolCall> {
    let phrase = normalize(text)?;
    let (name, arguments) = table(&phrase)?;
    Some(ToolCall {
        id: format!("fast_{}", name),
        name: name.to_owned(),
        arguments,
    })
}

/// Check after an action: run `call`, its result must be non-error and contain `expect_contains`.
#[derive(Clone, Debug)]
pub struct PostCondition {
    pub call: ToolCall,
    pub expect_contains: String,
}

#[derive(Clone, Debug)]
pub struct Action {
    pub call: ToolCall,
    pub post: Option<PostCondition>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Step {
    Done(String),
    Failed(String),
    PostConditionFailed(String),
    Skipped,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Dispatch {
    /// Nothing ran: the batch was invalid.
    Rejected(String),
    Ran(Vec<Step>),
}

fn valid_call(call: &ToolCall) -> Result<(), String> {
    if call.id.trim().is_empty() || call.id.chars().count() > 256 {
        return Err("invalid call id".into());
    }
    if call.name.trim().is_empty() || call.name.chars().count() > 128 {
        return Err("invalid tool name".into());
    }
    if !call.arguments.is_object() {
        return Err(format!("{}: arguments must be an object", call.name));
    }
    if call.arguments.to_string().len() > MAX_ARGS_BYTES {
        return Err(format!("{}: arguments too large", call.name));
    }
    Ok(())
}

pub fn validate_batch(actions: &[Action]) -> Result<(), String> {
    if actions.is_empty() {
        return Err("empty batch".into());
    }
    if actions.len() > MAX_BATCH {
        return Err(format!("batch of {} exceeds {}", actions.len(), MAX_BATCH));
    }
    let mut seen = std::collections::HashSet::new();
    for a in actions {
        valid_call(&a.call)?;
        if !seen.insert(a.call.id.as_str()) {
            return Err(format!("duplicate call id {}", a.call.id));
        }
        if let Some(p) = &a.post {
            valid_call(&p.call)?;
        }
    }
    Ok(())
}

/// Validate everything first, then run in order. First failure stops the batch (the rest are
/// `Skipped`), because later mutations may depend on earlier ones. No retries.
pub fn dispatch_actions(port: &dyn ToolPort, actions: &[Action], cancel: &AtomicBool) -> Dispatch {
    if let Err(e) = validate_batch(actions) {
        return Dispatch::Rejected(e);
    }
    let mut steps = Vec::with_capacity(actions.len());
    let mut stopped = false;
    for a in actions {
        if stopped || cancel.load(Ordering::SeqCst) {
            stopped = true;
            steps.push(Step::Skipped);
            continue;
        }
        let r: ToolResult = port.execute(&a.call, cancel);
        if r.is_error {
            stopped = true;
            steps.push(Step::Failed(r.text));
            continue;
        }
        if let Some(p) = &a.post {
            let c = port.execute(&p.call, cancel);
            if c.is_error || !c.text.contains(&p.expect_contains) {
                stopped = true;
                steps.push(Step::PostConditionFailed(c.text));
                continue;
            }
        }
        steps.push(Step::Done(r.text));
    }
    Dispatch::Ran(steps)
}

/// Latency samples with nearest-rank percentiles.
#[derive(Default)]
pub struct LatencyRecorder {
    samples: Vec<Duration>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct LatencySummary {
    pub count: usize,
    pub p50: Duration,
    pub p95: Duration,
    pub p99: Duration,
}

impl LatencyRecorder {
    pub fn record(&mut self, d: Duration) {
        self.samples.push(d);
    }

    pub fn time<T>(&mut self, f: impl FnOnce() -> T) -> T {
        let t = Instant::now();
        let out = f();
        self.record(t.elapsed());
        out
    }

    pub fn summary(&self) -> Option<LatencySummary> {
        if self.samples.is_empty() {
            return None;
        }
        let mut s = self.samples.clone();
        s.sort();
        let rank = |p: usize| {
            let idx = (p * s.len()).div_ceil(100).saturating_sub(1);
            s[idx.min(s.len() - 1)]
        };
        Some(LatencySummary { count: s.len(), p50: rank(50), p95: rank(95), p99: rank(99) })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gateway::ToolSpec;
    use std::sync::Mutex;

    struct Port {
        log: Mutex<Vec<String>>,
        fail: &'static str,
    }
    impl ToolPort for Port {
        fn specs(&self) -> Vec<ToolSpec> {
            Vec::new()
        }
        fn execute(&self, call: &ToolCall, _c: &AtomicBool) -> ToolResult {
            if let Ok(mut l) = self.log.lock() {
                l.push(call.name.clone());
            }
            ToolResult {
                text: if call.name == self.fail { "boom".into() } else { format!("ok {}", call.name) },
                is_error: call.name == self.fail,
            }
        }
    }
    fn act(id: &str, name: &str) -> Action {
        Action { call: ToolCall { id: id.into(), name: name.into(), arguments: json!({}) }, post: None }
    }
    fn port(fail: &'static str) -> Port {
        Port { log: Mutex::new(Vec::new()), fail }
    }
    fn names(p: &Port) -> Vec<String> {
        p.log.lock().map(|l| l.clone()).unwrap_or_default()
    }

    #[test]
    fn exact_phrases_match_and_unknown_falls_through() {
        assert_eq!(parse_fast_command("  Health!! ").map(|c| c.name), Some("kira_diagnostics_health".into()));
        assert_eq!(parse_fast_command("show   LOGS.").map(|c| c.name), Some("kira_console_logs".into()));
        assert!(parse_fast_command("show logs and delete them").is_none());
        assert!(parse_fast_command("how is my health today").is_none());
        assert!(parse_fast_command("").is_none());
        assert!(parse_fast_command(&"status ".repeat(20)).is_none());
    }

    #[test]
    fn batch_limit_and_validation_reject_before_running() {
        let p = port("");
        let big: Vec<Action> = (0..9).map(|i| act(&format!("a{i}"), "t")).collect();
        assert!(matches!(dispatch_actions(&p, &big, &AtomicBool::new(false)), Dispatch::Rejected(_)));
        let dup = vec![act("a", "t"), act("a", "u")];
        assert!(matches!(dispatch_actions(&p, &dup, &AtomicBool::new(false)), Dispatch::Rejected(_)));
        let mut bad = act("b", "t");
        bad.call.arguments = json!([1]);
        assert!(matches!(dispatch_actions(&p, &[act("a", "t"), bad], &AtomicBool::new(false)), Dispatch::Rejected(_)));
        assert!(names(&p).is_empty());
        let eight: Vec<Action> = (0..8).map(|i| act(&format!("a{i}"), "t")).collect();
        assert!(matches!(dispatch_actions(&p, &eight, &AtomicBool::new(false)), Dispatch::Ran(_)));
    }

    #[test]
    fn order_kept_and_failure_stops_without_retry() {
        let p = port("b");
        let r = dispatch_actions(&p, &[act("1", "a"), act("2", "b"), act("3", "c")], &AtomicBool::new(false));
        assert_eq!(names(&p), vec!["a", "b"]);
        assert_eq!(
            r,
            Dispatch::Ran(vec![Step::Done("ok a".into()), Step::Failed("boom".into()), Step::Skipped])
        );
    }

    #[test]
    fn postcondition_is_checked_and_failure_stops() {
        let p = port("");
        let mut a = act("1", "set");
        a.post = Some(PostCondition {
            call: ToolCall { id: "v".into(), name: "get".into(), arguments: json!({}) },
            expect_contains: "never".into(),
        });
        let r = dispatch_actions(&p, &[a, act("2", "next")], &AtomicBool::new(false));
        assert_eq!(r, Dispatch::Ran(vec![Step::PostConditionFailed("ok get".into()), Step::Skipped]));
        assert_eq!(names(&p), vec!["set", "get"]);
    }

    #[test]
    fn percentiles_are_nearest_rank() {
        let mut l = LatencyRecorder::default();
        assert!(l.summary().is_none());
        for ms in 1..=100u64 {
            l.record(Duration::from_millis(ms));
        }
        let s = l.summary();
        assert_eq!(
            s.map(|s| (s.count, s.p50, s.p95, s.p99)),
            Some((100, Duration::from_millis(50), Duration::from_millis(95), Duration::from_millis(99)))
        );
    }
    /// Local-only harness: prints p50/p95/p99 for the fast path and a 3-action dispatch.
    #[test]
    fn latency_harness_reports_local_percentiles() {
        let p = port("");
        let batch = [act("1", "a"), act("2", "b"), act("3", "c")];
        let (mut fast, mut disp) = (LatencyRecorder::default(), LatencyRecorder::default());
        for _ in 0..500 {
            let c = fast.time(|| parse_fast_command("health"));
            assert!(c.is_some());
            let r = disp.time(|| dispatch_actions(&p, &batch, &AtomicBool::new(false)));
            assert!(matches!(r, Dispatch::Ran(_)));
        }
        for (label, rec) in [("fast_parse", &fast), ("dispatch3", &disp)] {
            let s = rec.summary();
            assert!(s.is_some());
            if let Some(s) = s {
                assert!(s.p50 <= s.p95 && s.p95 <= s.p99);
                println!("local {label} n={} p50={:?} p95={:?} p99={:?}", s.count, s.p50, s.p95, s.p99);
            }
        }
    }
}
