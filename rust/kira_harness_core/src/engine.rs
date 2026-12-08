//! The one Run execution loop (KRP-014). Ports Python `HarnessRuntime`: admission, model/action turns,
//! approval pause/resume, cancellation, deadlines, checkpoint-free finalization. Every state change goes
//! through `RunStore::apply`, which re-validates it with the same transition table; nothing runs on load.
//! Models and capabilities are ports; chat, background, plan and Kode are profiles, not separate loops.

use crate::store::{RunStore, StoreError};
use crate::{Budget, RepeatGuard, Status};
use sha2::{Digest, Sha256};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

pub const APPROVAL_TTL_SECS: i64 = 300;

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
    pub events: Vec<(u64, Status)>,
    budget: Budget,
    repeat: RepeatGuard,
    step_no: u32,
    last: Option<(bool, String, String)>,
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

pub fn ticket(
    run_id: &str,
    call: &Call,
    policy: &str,
    expires: i64,
    nonce: &str,
    capability: &str,
) -> String {
    let mut h = Sha256::new();
    for part in [
        run_id,
        &call.tool,
        &call.args,
        policy,
        &expires.to_string(),
        nonce,
        capability,
    ] {
        h.update((part.len() as u64).to_le_bytes());
        h.update(part.as_bytes());
    }
    h.finalize().iter().map(|b| format!("{b:02x}")).collect()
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

impl<'a> Engine<'a> {
    pub fn submit(
        &mut self,
        req: &RunRequest,
        limits: Limits,
        ports: &mut Ports,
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
            events: Vec::new(),
            budget: Budget::new(limits.max_turns, limits.max_active, (self.mono)()),
            repeat: RepeatGuard::default(),
            step_no: 0,
            last: None,
        };
        self.to(&mut st, Status::Admitted)?;
        self.to(&mut st, Status::ContextReady)?;
        self.guard(&mut st, ports, |e, s, p| e.run_loop(s, p))?;
        Ok(st)
    }

    pub fn cancel(&mut self, st: &mut RunState, ports: &Ports) -> Result<(), EngineError> {
        ports.cancel.store(true, Ordering::SeqCst);
        self.stop_if_cancelled(st, ports)?;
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
        let Some(p) = st.pending.take() else {
            return Err(EngineError::NotWaitingForApproval);
        };
        if self.store.take_pending(&st.run_id)?.is_none() {
            return Err(EngineError::ApprovalConsumed);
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
                } else {
                    e.run_loop(s, ports)?;
                }
            }
            Ok(())
        })
    }

    fn to(&mut self, st: &mut RunState, target: Status) -> Result<(), EngineError> {
        let name = crate::NAMES
            .iter()
            .find(|(s, _)| *s == target)
            .map(|(_, n)| *n)
            .unwrap_or("failed");
        let rec = self
            .store
            .apply(&st.run_id, name, st.sequence, (self.now_unix)())?;
        st.status = target;
        st.sequence = rec.sequence;
        st.events.push((rec.sequence, target));
        Ok(())
    }

    /// A Run always ends in a known state: failures become FAILED, never a dangling live status.
    fn guard<F>(&mut self, st: &mut RunState, ports: &mut Ports, step: F) -> Result<(), EngineError>
    where
        F: FnOnce(&mut Self, &mut RunState, &mut Ports) -> Result<(), EngineError>,
    {
        if self.stop_if_cancelled(st, ports)? {
            return Ok(());
        }
        if let Err(err) = step(self, st, ports) {
            if !st.status.is_terminal() {
                st.error = err.to_string();
                self.to(st, Status::Failed)?;
            }
        }
        if st.status == Status::Paused {
            self.stop_if_cancelled(st, ports)?;
        }
        Ok(())
    }

    fn stop_if_cancelled(&mut self, st: &mut RunState, ports: &Ports) -> Result<bool, EngineError> {
        if ports.cancel.load(Ordering::SeqCst) && !st.status.is_terminal() {
            st.pending = None;
            self.to(st, Status::Cancelled)?;
        } else if !st.status.is_terminal()
            && st.status != Status::Paused
            && st.budget.expired((self.mono)())
        {
            st.pending = None;
            st.error = "time budget exhausted".into();
            self.to(st, Status::SafeStop)?;
        }
        Ok(ports.cancel.load(Ordering::SeqCst) || st.status.is_terminal())
    }

    fn run_loop(&mut self, st: &mut RunState, ports: &mut Ports) -> Result<(), EngineError> {
        while !self.stop_if_cancelled(st, ports)? {
            let exhausted = st.budget.take_turn((self.mono)());
            if !exhausted.is_empty() {
                st.error = exhausted.into();
                return self.to(st, Status::SafeStop);
            }
            self.to(st, Status::ModelTurn)?;
            let reply = match ports.model.turn(&st.messages) {
                Ok(r) => r,
                Err(e) => {
                    if ports.cancel.load(Ordering::SeqCst) {
                        self.stop_if_cancelled(st, ports)?;
                        return Ok(());
                    }
                    st.error = e;
                    return self.to(st, Status::Failed);
                }
            };
            if self.stop_if_cancelled(st, ports)? {
                return Ok(());
            }
            let wanted = !reply.calls.is_empty() || !reply.errors.is_empty();
            let shown = if reply.text.is_empty() && wanted {
                "(tool request)".to_owned()
            } else {
                reply.text.clone()
            };
            st.messages.push(Message {
                role: "assistant".into(),
                content: shown,
            });
            if !wanted {
                st.output = reply.text;
                self.to(st, Status::Finalizing)?;
                return self.to(st, Status::Completed);
            }
            self.to(st, Status::ActionPending)?;
            self.to(st, Status::PolicyCheck)?;
            let Some(call) = reply.calls.first().cloned() else {
                self.to(st, Status::ActionResult)?;
                self.feed(st, "?", "bad_args", &reply.errors.join("; "));
                continue;
            };
            if st.budget.expired((self.mono)()) {
                st.error = "time budget exhausted".into();
                return self.to(st, Status::SafeStop);
            }
            self.execute(st, &call, false, ports)?;
            if st.status != Status::ActionResult {
                return Ok(());
            }
        }
        Ok(())
    }

    fn execute(
        &mut self,
        st: &mut RunState,
        call: &Call,
        confirmed: bool,
        ports: &mut Ports,
    ) -> Result<(), EngineError> {
        let key = format!("{}\u{1}{}", call.tool, call.args);
        if !confirmed && !st.repeat.allows(&key) {
            self.to(st, Status::ActionResult)?;
            self.feed(
                st,
                &call.tool,
                "denied",
                "this action already failed repeatedly; choose another approach",
            );
            return Ok(());
        }
        st.step_no += 1;
        let step_id = format!("{:04}", st.step_no);
        let idem = confirmed.then(|| ticket(&st.run_id, call, "idem", 0, "", ""));
        if let Some(k) = &idem {
            if !self.store.claim_idempotent(k, &st.run_id)? {
                st.error = format!(
                    "{} already ran for this approval; it is not run again",
                    call.tool
                );
                return self.to(st, Status::RecoveryRequired);
            }
        }
        self.store
            .set_step(&st.run_id, &step_id, "running", (self.now_unix)())?;
        match ports.actions.execute(call, confirmed) {
            ActionOutcome::Unknown(why) => {
                st.error = format!("outcome of {} is unknown: {why}", call.tool);
                self.to(st, Status::RecoveryRequired)
            }
            ActionOutcome::NeedsConfirm { summary } => {
                self.store
                    .set_step(&st.run_id, &step_id, "needs_confirm", (self.now_unix)())?;
                let expires = (self.now_unix)() + APPROVAL_TTL_SECS;
                let nonce = (self.nonce)();
                let t = ticket(
                    &st.run_id,
                    call,
                    &self.policy_version,
                    expires,
                    &nonce,
                    &ports.actions.capability(&call.tool),
                );
                self.to(st, Status::ApprovalRequired)?;
                self.to(st, Status::Paused)?;
                st.budget.pause((self.mono)());
                let payload = format!(
                    "{}\u{1}{}\u{1}{}\u{1}{}\u{1}{}",
                    call.tool, call.args, expires, nonce, t
                );
                self.store.save_pending(&st.run_id, &payload)?;
                st.pending = Some(Pending {
                    call: call.clone(),
                    summary,
                    expires,
                    nonce,
                    ticket: t,
                });
                Ok(())
            }
            ActionOutcome::Done { ok, status, text } => {
                self.store
                    .set_step(&st.run_id, &step_id, &status, (self.now_unix)())?;
                if let Some(k) = &idem {
                    self.store.record_idempotent(k, &status)?;
                }
                if !ok {
                    st.repeat.record_failure(&key, true);
                }
                self.to(st, Status::ActionRunning)?;
                self.to(st, Status::ActionResult)?;
                st.last = Some((ok, status.clone(), text.clone()));
                self.feed(st, &call.tool, &status, &text);
                Ok(())
            }
        }
    }

    fn finish(&mut self, st: &mut RunState, refusal: &str) -> Result<(), EngineError> {
        if !refusal.is_empty() {
            st.output = refusal.into();
        } else if let Some((_, status, text)) = &st.last {
            st.output = format!("{status}: {text}");
        }
        self.to(st, Status::Finalizing)?;
        self.to(st, Status::Completed)
    }

    fn feed(&self, st: &mut RunState, tool: &str, status: &str, text: &str) {
        st.messages.push(Message {
            role: "user".into(),
            content: format!("[result {tool} {status}]\n{text}"),
        });
    }
}
