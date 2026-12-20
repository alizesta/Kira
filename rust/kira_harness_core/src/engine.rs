//! The one Run execution loop (KRP-014). Ports Python `HarnessRuntime`: admission, model/action turns,
//! approval pause/resume, cancellation, deadlines, checkpoint-free finalization. Every state change goes
//! through `RunStore::apply`, which re-validates it with the same transition table; nothing runs on load.
//! Models and capabilities are ports; chat, background, plan and Kode are profiles, not separate loops.

use crate::durable::{Effects, Scope};
use crate::store::{RunStore, StoreError};
use crate::{Budget, RepeatGuard, Status};
use sha2::{Digest, Sha256};
use std::collections::{HashMap, VecDeque};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

mod checkpoint;
mod run_loop;

pub use checkpoint::ticket;
use checkpoint::pending_payload_matches;

pub const APPROVAL_TTL_SECS: i64 = 300;
/// A larger checkpoint is not stored: that Run then cannot be restored (fails closed).
pub const CHECKPOINT_LIMIT: usize = 256_000;
pub const MAX_RUN_EVENTS: usize = 256;
const CHECKPOINT_VERSION: u64 = 1;

/// Bounded terminal outcome counters, matching the legacy RunMetrics contract.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RunMetrics {
    counts: HashMap<&'static str, u64>,
}

impl RunMetrics {
    fn record_terminal(&mut self, status: Status) {
        if status.is_terminal() {
            let name = crate::NAMES.iter().find(|(candidate, _)| *candidate == status)
                .map(|(_, name)| *name).unwrap_or("unknown");
            *self.counts.entry(name).or_insert(0) += 1;
        }
    }

    pub fn count(&self, status: &'static str) -> u64 {
        self.counts.get(status).copied().unwrap_or(0)
    }

    pub fn failure_rate(&self) -> f64 {
        let total: u64 = self.counts.values().sum();
        let failures = self.count("failed") + self.count("safe_stop");
        if total == 0 { 0.0 } else { failures as f64 / total as f64 }
    }
}

fn push_event(events: &mut VecDeque<(u64, Status)>, event: (u64, Status)) {
    if events.len() == MAX_RUN_EVENTS {
        events.pop_front();
    }
    events.push_back(event);
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Message {
    pub role: String,
    pub content: String,
}

/// `args` is canonical JSON text so the approval ticket binds the exact invocation.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Call {
    pub tool: String,
    pub args: String,
}

#[derive(Clone, Debug, Default)]
pub struct ModelReply {
    pub text: String,
    pub calls: Vec<Call>,
    pub errors: Vec<String>,
    /// The route used native function calling: the calls were not written in `text`, so the transcript
    /// records them in canonical form (the model must see what it asked for on the next turn).
    pub native: bool,
}

/// At most this many calls are read from one model reply; only the first runs (one action at a time).
pub const MAX_CALLS_PER_ROUND: usize = 3;

/// Same canonical wire form the text protocol uses (`<kira_tool>{...}</kira_tool>`).
pub fn canonical_call(call: &Call) -> Result<String, &'static str> {
    validate_call(call)?;
    let args = serde_json::from_str::<serde_json::Value>(&call.args)
        .map_err(|_| "tool arguments must be a JSON object")?;
    let body = serde_json::json!({ "tool": call.tool, "args": args });
    Ok(format!("<kira_tool>{body}</kira_tool>"))
}

/// Reject malformed native/text calls before they cross the action boundary.
fn validate_call(call: &Call) -> Result<(), &'static str> {
    if call.tool.trim().is_empty() || call.tool.len() > 128 {
        return Err("tool name is invalid");
    }
    let args = serde_json::from_str::<serde_json::Value>(&call.args)
        .map_err(|_| "tool arguments must be a JSON object")?;
    if !args.is_object() {
        return Err("tool arguments must be a JSON object");
    }
    Ok(())
}

pub trait ModelPort {
    fn turn(&mut self, messages: &[Message]) -> Result<ModelReply, String>;
}

pub enum ActionOutcome {
    Done {
        ok: bool,
        status: String,
        text: String,
    },
    NeedsConfirm {
        summary: String,
    },
    /// The effect may or may not have happened; the Run stops for the owner and is never retried.
    Unknown(String),
}

pub trait ActionPort {
    fn execute(&mut self, call: &Call, confirmed: bool) -> ActionOutcome;
    /// Capability contract digest bound into approval tickets.
    fn capability(&self, tool: &str) -> String;
    /// Independent postcondition after a successful action (look at the world, not at the tool's text).
    /// `None` = this tool has no unambiguous check; `Some(false)` turns the success into a failure.
    fn verify(&mut self, _call: &Call, _text: &str) -> Option<bool> {
        None
    }
    /// Secrets must never reach disk; a checkpoint that changes under redaction is not written.
    fn redact(&self, text: &str) -> String {
        text.to_owned()
    }
    /// Return a complete user-facing answer for a successful, self-explanatory first-turn tool.
    /// The adapter owns the allowlist and formatting; the engine only owns the one-turn policy.
    fn direct_result_output(&self, _call: &Call, _status: &str, _text: &str) -> Option<String> {
        None
    }
    /// Format the one result shown when a restored approval is completed without another model turn.
    fn final_result_output(&self, _call: &Call, _status: &str, _text: &str) -> Option<String> {
        None
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Limits {
    pub max_turns: u32,
    pub max_active: Duration,
}

#[derive(Clone, Debug)]
pub struct RunRequest {
    pub run_id: String,
    pub character: String,
    pub text: String,
    pub policy_version: String,
    pub session: String,
    pub conversation: String,
    pub profile: String,
    /// Run scope: only these capabilities may run. `None` = unscoped; an empty set exposes nothing (fail closed).
    pub allowed: Option<Vec<String>>,
    /// Triage runs never execute tools: a tool request escalates (the caller retries on a stronger profile).
    pub triage: bool,
    pub escalate_on: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Pending {
    pub call: Call,
    pub summary: String,
    pub expires: i64,
    pub nonce: String,
    pub ticket: String,
}

pub struct RunState {
    pub run_id: String,
    pub status: Status,
    pub sequence: u64,
    pub messages: Vec<Message>,
    pub pending: Option<Pending>,
    pub output: String,
    pub error: String,
    /// Most recent transitions only; old entries are evicted at the fixed bound.
    pub events: VecDeque<(u64, Status)>,
    pub metrics: RunMetrics,
    subscribers: Vec<Box<dyn FnMut(&str, u64, Status) + Send>>,
    budget: Budget,
    repeat: RepeatGuard,
    step_no: u32,
    last: Option<(bool, String, String)>,
    pub(crate) allowed: Option<Vec<String>>,
    pub(crate) triage: bool,
    pub(crate) escalate_on: Vec<String>,
    pub escalate: bool,
    pub restored: bool,
    pub(crate) character: String,
    pub(crate) text: String,
    pub(crate) session: String,
    pub(crate) conversation: String,
    pub(crate) profile: String,
}

#[derive(Debug, PartialEq, Eq)]
pub enum EngineError {
    Admission(&'static str),
    NotWaitingForApproval,
    ApprovalConsumed,
    Store(String),
}

impl std::fmt::Display for EngineError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Admission(m) => write!(f, "admission refused: {m}"),
            Self::NotWaitingForApproval => f.write_str("run is not waiting for approval"),
            Self::ApprovalConsumed => f.write_str("approval was already consumed"),
            Self::Store(m) => write!(f, "store: {m}"),
        }
    }
}

impl std::error::Error for EngineError {}

impl From<StoreError> for EngineError {
    fn from(e: StoreError) -> Self {
        Self::Store(e.to_string())
    }
}

pub struct Engine<'a> {
    pub store: &'a RunStore,
    pub policy_version: String,
    pub now_unix: Box<dyn Fn() -> i64 + 'a>,
    pub mono: Box<dyn Fn() -> Instant + 'a>,
    pub nonce: Box<dyn FnMut() -> String + 'a>,
}

pub struct Ports<'p> {
    pub model: &'p mut dyn ModelPort,
    pub actions: &'p mut dyn ActionPort,
    pub cancel: &'p AtomicBool,
}

impl RunState {
    /// Subscribe to subsequent durable transitions. A panicking observer is isolated from the Run.
    pub fn subscribe<F>(&mut self, callback: F)
    where
        F: FnMut(&str, u64, Status) + Send + 'static,
    {
        self.subscribers.push(Box::new(callback));
    }

    fn record_transition(&mut self, sequence: u64, status: Status) {
        push_event(&mut self.events, (sequence, status));
        self.metrics.record_terminal(status);
        for subscriber in &mut self.subscribers {
            let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                subscriber(&self.run_id, sequence, status);
            }));
        }
    }
}

impl<'a> Engine<'a> {
    pub fn submit(
        &mut self,
        req: &RunRequest,
        limits: Limits,
        ports: &mut Ports,
    ) -> Result<RunState, EngineError> {
        self.submit_inner(req, limits, ports, None)
    }

    /// Submit with an observer installed before the first state transition.
    pub fn submit_with_subscriber<F>(
        &mut self,
        req: &RunRequest,
        limits: Limits,
        ports: &mut Ports,
        subscriber: F,
    ) -> Result<RunState, EngineError>
    where
        F: FnMut(&str, u64, Status) + Send + 'static,
    {
        self.submit_inner(req, limits, ports, Some(Box::new(subscriber)))
    }

    fn submit_inner(
        &mut self,
        req: &RunRequest,
        limits: Limits,
        ports: &mut Ports,
        subscriber: Option<Box<dyn FnMut(&str, u64, Status) + Send>>,
    ) -> Result<RunState, EngineError> {
        if req.text.trim().is_empty() {
            return Err(EngineError::Admission("run input is empty"));
        }
        if !req.policy_version.is_empty() && req.policy_version != self.policy_version {
            return Err(EngineError::Admission(
                "run was built for another policy version",
            ));
        }
        if limits.max_turns < 1 || limits.max_active.is_zero() {
            return Err(EngineError::Admission("run budgets must be positive"));
        }
        let rec = self
            .store
            .create(&req.run_id, &req.character, (self.now_unix)())?;
        let mut st = RunState {
            run_id: req.run_id.clone(),
            status: Status::Created,
            sequence: rec.sequence,
            messages: vec![Message {
                role: "user".into(),
                content: req.text.clone(),
            }],
            pending: None,
            output: String::new(),
            error: String::new(),
            events: VecDeque::new(),
            metrics: RunMetrics::default(),
            subscribers: subscriber.into_iter().collect(),
            budget: Budget::new(limits.max_turns, limits.max_active, (self.mono)()),
            repeat: RepeatGuard::default(),
            step_no: 0,
            last: None,
            allowed: req.allowed.clone(),
            triage: req.triage,
            escalate_on: req.escalate_on.clone(),
            escalate: false,
            restored: false,
            character: req.character.clone(),
            text: req.text.clone(),
            session: req.session.clone(),
            conversation: req.conversation.clone(),
            profile: req.profile.clone(),
        };
        let scope = self.scope_of(&st);
        self.store
            .set_scope(&st.run_id, &scope, (self.now_unix)())?;
        self.to(&mut st, Status::Admitted)?;
        self.to(&mut st, Status::ContextReady)?;
        self.guard(&mut st, ports, |e, s, p| e.run_loop(s, p))?;
        Ok(st)
    }

    pub fn cancel(&mut self, st: &mut RunState, ports: &Ports) -> Result<(), EngineError> {
        self.cancel_state(st, ports.cancel)
    }

    /// Cancel a Run even when it is paused and no model/action loop is currently polling.
    pub fn cancel_state(
        &mut self,
        st: &mut RunState,
        cancel: &AtomicBool,
    ) -> Result<(), EngineError> {
        cancel.store(true, Ordering::SeqCst);
        self.stop_if_cancelled(st, cancel)?;
        Ok(())
    }

    /// Switch to another profile inside the same Run: run id, sequence, approvals and cancellation are kept,
    /// the budget is kept unless new limits are given. Refused from a terminal state or while an approval
    /// is pending (the pending approval belongs to the old profile). The new scope is persisted.
    pub fn handoff(
        &mut self,
        st: &mut RunState,
        profile: &str,
        limits: Option<Limits>,
    ) -> Result<(), EngineError> {
        if st.status.is_terminal() {
            return Err(EngineError::Admission("cannot hand off a finished run"));
        }
        if st.status == Status::Paused || st.pending.is_some() {
            return Err(EngineError::Admission(
                "cannot hand off while waiting for approval",
            ));
        }
        let profile = profile.trim();
        if profile.is_empty() || profile.len() > 128 {
            return Err(EngineError::Admission("profile id is invalid"));
        }
        if let Some(l) = limits {
            if l.max_turns < 1 || l.max_active.is_zero() {
                return Err(EngineError::Admission("run budgets must be positive"));
            }
        }
        let old_profile = std::mem::replace(&mut st.profile, profile.to_owned());
        let old_budget = limits.map(|l| {
            std::mem::replace(
                &mut st.budget,
                Budget::new(l.max_turns, l.max_active, (self.mono)()),
            )
        });
        let scope = self.scope_of(st);
        if let Err(e) = self
            .store
            .handoff_scope(&st.run_id, &scope, (self.now_unix)())
        {
            st.profile = old_profile; // memory must not run ahead of the durable scope
            if let Some(b) = old_budget {
                st.budget = b;
            }
            return Err(e.into());
        }
        Ok(())
    }

    /// Answer the approval. Consumed exactly once; the ticket is revalidated against the exact invocation.
    pub fn resume(
        &mut self,
        st: &mut RunState,
        approved: bool,
        finish: bool,
        ports: &mut Ports,
    ) -> Result<(), EngineError> {
        if st.status != Status::Paused || st.pending.is_none() {
            return Err(EngineError::NotWaitingForApproval);
        }
        let Some(p) = st.pending.as_ref().cloned() else {
            return Err(EngineError::NotWaitingForApproval);
        };
        // A storage error leaves the in-memory ticket untouched so the caller may retry safely.
        let durable = self.store.take_pending(&st.run_id)?;
        let valid = durable
            .as_deref()
            .is_some_and(|payload| pending_payload_matches(payload, &p));
        st.pending = None;
        if !valid {
            st.error = "approval ticket is missing or its durable payload changed; action was not run".into();
            st.output = "Approval is no longer valid; the action was not run.".into();
            self.to(st, Status::RecoveryRequired)?;
            return Ok(());
        }
        st.budget.resume((self.mono)());
        let intact = p.ticket
            == ticket(
                &st.run_id,
                &p.call,
                &self.policy_version,
                p.expires,
                &p.nonce,
                &ports.actions.capability(&p.call.tool),
            );
        let stale = p.expires != 0 && (self.now_unix)() > p.expires;
        self.guard(st, ports, move |e, s, ports| {
            let refusal = if approved && stale {
                "approval expired; not run. Ask again if needed."
            } else if approved && !intact {
                "the operation changed after approval was requested; not run."
            } else if !approved {
                "the owner declined this operation; not run."
            } else {
                ""
            };
            if !refusal.is_empty() {
                e.to(s, Status::ActionResult)?;
                e.feed(s, &p.call.tool, "denied", refusal);
            } else {
                e.to(s, Status::PolicyCheck)?;
                e.execute(s, &p.call, true, ports)?;
            }
            if s.status == Status::ActionResult {
                if finish {
                    e.finish(s, refusal)?;
                    if refusal.is_empty() {
                        if let Some((true, status, text)) = s.last.as_ref() {
                            if let Some(output) = ports.actions.final_result_output(&p.call, status, text) {
                                s.output = output;
                            }
                        }
                    }
                } else {
                    e.run_loop(s, ports)?;
                }
            }
            Ok(())
        })
    }
}

#[cfg(test)]
mod handoff_tests {
    use super::*;
    use std::time::Duration;

    struct Fixed;
    impl ModelPort for Fixed {
        fn turn(&mut self, _: &[Message]) -> Result<ModelReply, String> {
            Ok(ModelReply {
                text: "ok".into(),
                ..Default::default()
            })
        }
    }
    struct NoActs;
    impl ActionPort for NoActs {
        fn execute(&mut self, _: &Call, _: bool) -> ActionOutcome {
            ActionOutcome::Unknown("unused".into())
        }
        fn capability(&self, _: &str) -> String {
            String::new()
        }
    }

    fn req() -> RunRequest {
        RunRequest {
            run_id: "r1".into(),
            character: "kira".into(),
            text: "hi".into(),
            policy_version: "p1".into(),
            session: "s1".into(),
            conversation: "c1".into(),
            profile: "chat".into(),
            allowed: None,
            triage: false,
            escalate_on: vec![],
        }
    }

    #[test]
    fn handoff_keeps_the_run_and_persists_the_new_profile_and_budget() {
        let store = RunStore::in_memory().unwrap();
        let mut e = Engine {
            store: &store,
            policy_version: "p1".into(),
            now_unix: Box::new(|| 1_000),
            mono: Box::new(Instant::now),
            nonce: Box::new(|| "n".into()),
        };
        let cancel = AtomicBool::new(false);
        let (mut m, mut a) = (Fixed, NoActs);
        let lim = Limits {
            max_turns: 4,
            max_active: Duration::from_secs(60),
        };
        let mut st = e
            .submit(
                &req(),
                lim,
                &mut Ports {
                    model: &mut m,
                    actions: &mut a,
                    cancel: &cancel,
                },
            )
            .unwrap();
        // a finished run cannot be handed off
        assert!(e.handoff(&mut st, "kode", None).is_err());
        assert_eq!(st.profile, "chat");

        st.status = Status::ModelTurn; // a live Run between model turns
        let seq = st.sequence;
        assert!(e.handoff(&mut st, "  ", None).is_err());
        assert!(e
            .handoff(
                &mut st,
                "kode",
                Some(Limits {
                    max_turns: 0,
                    max_active: Duration::from_secs(1)
                })
            )
            .is_err());
        assert_eq!(st.profile, "chat");

        e.handoff(
            &mut st,
            "kode",
            Some(Limits {
                max_turns: 9,
                max_active: Duration::from_secs(120),
            }),
        )
        .unwrap();
        assert_eq!((st.run_id.as_str(), st.sequence), ("r1", seq));
        let scope = store.scope("r1").unwrap().unwrap();
        assert_eq!(scope.profile, "kode");
        assert_eq!(scope.turns_left, 9);
        assert_eq!(scope.session, "s1");

        // without new limits the budget is kept
        e.handoff(&mut st, "plan", None).unwrap();
        let scope = store.scope("r1").unwrap().unwrap();
        assert_eq!((scope.profile.as_str(), scope.turns_left), ("plan", 9));
    }
}

