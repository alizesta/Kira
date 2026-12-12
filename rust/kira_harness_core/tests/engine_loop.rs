use kira_harness_core::engine::*;
use kira_harness_core::store::RunStore;
use kira_harness_core::Status;
use std::cell::{Cell, RefCell};
use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

struct Script(VecDeque<Result<ModelReply, String>>, RefCell<Vec<usize>>);
impl ModelPort for Script {
    fn turn(&mut self, m: &[Message]) -> Result<ModelReply, String> {
        self.1.borrow_mut().push(m.len());
        self.0
            .pop_front()
            .unwrap_or_else(|| Err("script exhausted".into()))
    }
}
fn say(t: &str) -> Result<ModelReply, String> {
    Ok(ModelReply {
        text: t.into(),
        ..Default::default()
    })
}
fn call(tool: &str, args: &str) -> Result<ModelReply, String> {
    Ok(ModelReply {
        calls: vec![Call {
            tool: tool.into(),
            args: args.into(),
        }],
        ..Default::default()
    })
}

enum Mode {
    Ok,
    Confirm,
    Unknown,
}
struct Acts {
    mode: Mode,
    ran: Vec<(String, bool)>,
}
impl ActionPort for Acts {
    fn execute(&mut self, c: &Call, confirmed: bool) -> ActionOutcome {
        match self.mode {
            Mode::Confirm if !confirmed => ActionOutcome::NeedsConfirm {
                summary: "delete x".into(),
            },
            Mode::Unknown => ActionOutcome::Unknown("crashed".into()),
            _ => {
                self.ran.push((c.tool.clone(), confirmed));
                ActionOutcome::Done {
                    ok: true,
                    status: "ok".into(),
                    text: "done".into(),
                }
            }
        }
    }
    fn capability(&self, t: &str) -> String {
        format!("cap:{t}")
    }
    fn direct_result_output(&self, call: &kira_harness_core::engine::Call, _status: &str, text: &str) -> Option<String> {
        (call.tool == "get_datetime").then(|| format!("direct: {text}"))
    }
}

struct Rig {
    store: RunStore,
    unix: Cell<i64>,
    base: Instant,
    mono_ms: Cell<u64>,
    n: Cell<u32>,
}
impl Rig {
    fn new() -> Self {
        Self {
            store: RunStore::in_memory().unwrap(),
            unix: Cell::new(1_000),
            base: Instant::now(),
            mono_ms: Cell::new(0),
            n: Cell::new(0),
        }
    }
    fn engine(&self) -> Engine<'_> {
        Engine {
            store: &self.store,
            policy_version: "p1".into(),
            now_unix: Box::new(|| self.unix.get()),
            mono: Box::new(|| self.base + Duration::from_millis(self.mono_ms.get())),
            nonce: Box::new(|| {
                self.n.set(self.n.get() + 1);
                format!("n{}", self.n.get())
            }),
        }
    }
}
fn req(text: &str) -> RunRequest {
    RunRequest {
        run_id: "r1".into(),
        character: "kira".into(),
        text: text.into(),
        policy_version: "p1".into(),
        session: "s1".into(),
        conversation: "c1".into(),
        profile: "chat".into(),
        allowed: None,
        triage: false,
        escalate_on: vec![],
    }
}
const LIM: Limits = Limits {
    max_turns: 4,
    max_active: Duration::from_secs(60),
};
fn script(v: Vec<Result<ModelReply, String>>) -> Script {
    Script(v.into(), RefCell::new(vec![]))
}

#[test]
fn plain_answer_completes_with_ordered_durable_transitions() {
    let rig = Rig::new();
    let (mut m, mut a, c) = (
        script(vec![say("hi")]),
        Acts {
            mode: Mode::Ok,
            ran: vec![],
        },
        AtomicBool::new(false),
    );
    let st = rig
        .engine()
        .submit(
            &req("hello"),
            LIM,
            &mut Ports {
                model: &mut m,
                actions: &mut a,
                cancel: &c,
            },
        )
        .unwrap();
    assert_eq!(st.status, Status::Completed);
    assert_eq!(st.output, "hi");
    let seq: Vec<_> = st.events.iter().map(|e| e.1).collect();
    assert_eq!(
        seq,
        [
            Status::Admitted,
            Status::ContextReady,
            Status::ModelTurn,
            Status::Finalizing,
            Status::Completed
        ]
    );
    assert_eq!(rig.store.get("r1").unwrap().status, "completed");
    assert_eq!(st.metrics.count("completed"), 1);
    assert_eq!(st.metrics.failure_rate(), 0.0);
}

#[test]
fn transition_subscriber_observes_ordered_initial_transitions() {
    let rig = Rig::new();
    let seen = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
    let sink = seen.clone();
    let (mut m, mut a, c) = (
        script(vec![say("hello")]),
        Acts { mode: Mode::Ok, ran: vec![] },
        AtomicBool::new(false),
    );
    let st = rig.engine().submit_with_subscriber(
        &req("hello"),
        LIM,
        &mut Ports { model: &mut m, actions: &mut a, cancel: &c },
        move |run_id, sequence, status| {
            if let Ok(mut g) = sink.lock() { g.push((run_id.to_owned(), sequence, status)); }
        },
    ).unwrap();
    let observed = seen.lock().unwrap();
    assert_eq!(observed.len(), st.events.len());
    assert!(observed.iter().all(|(run_id, _, _)| run_id == "r1"));
    assert_eq!(
        observed.iter().map(|(_, _, status)| *status).collect::<Vec<_>>(),
        vec![Status::Admitted, Status::ContextReady, Status::ModelTurn, Status::Finalizing, Status::Completed]
    );
    assert!(observed.windows(2).all(|pair| pair[0].1 < pair[1].1));
}

#[test]
fn first_turn_direct_result_tool_completes_without_a_second_model_call() {
    let rig = Rig::new();
    let (mut m, mut a, c) = (
        script(vec![call("get_datetime", "{}")]),
        Acts { mode: Mode::Ok, ran: vec![] },
        AtomicBool::new(false),
    );
    let st = rig.engine().submit(
        &req("what time is it?"),
        LIM,
        &mut Ports { model: &mut m, actions: &mut a, cancel: &c },
    ).unwrap();
    assert_eq!(st.status, Status::Completed);
    assert_eq!(st.output, "direct: done");
    assert_eq!(m.1.borrow().len(), 1);
    assert_eq!(a.ran, [("get_datetime".to_owned(), false)]);
}

#[test]
fn terminal_failure_metrics_are_counted_once() {
    let rig = Rig::new();
    let (mut m, mut a, c) = (
        script(vec![Err("provider unavailable".into())]),
        Acts { mode: Mode::Ok, ran: vec![] },
        AtomicBool::new(false),
    );
    let st = rig.engine().submit(
        &req("hello"),
        LIM,
        &mut Ports { model: &mut m, actions: &mut a, cancel: &c },
    ).unwrap();
    assert_eq!(st.status, Status::Failed);
    assert_eq!(st.metrics.count("failed"), 1);
    assert_eq!(st.metrics.failure_rate(), 1.0);
}

#[test]
fn action_then_answer_feeds_the_result_back() {
    let rig = Rig::new();
    let (mut m, mut a, c) = (
        script(vec![call("read", "{}"), say("all done")]),
        Acts {
            mode: Mode::Ok,
            ran: vec![],
        },
        AtomicBool::new(false),
    );
    let st = rig
        .engine()
        .submit(
            &req("go"),
            LIM,
            &mut Ports {
                model: &mut m,
                actions: &mut a,
                cancel: &c,
            },
        )
        .unwrap();
    assert_eq!(
        (st.status, st.output.as_str()),
        (Status::Completed, "all done")
    );
    assert_eq!(a.ran, [("read".to_string(), false)]);
    assert!(st
        .messages
        .iter()
        .any(|x| x.content.starts_with("[result read ok]")));
    assert_eq!(rig.store.steps("r1").unwrap().len(), 1);
}

#[test]
fn approval_pauses_then_runs_exactly_once_after_approval() {
    let rig = Rig::new();
    let (mut m, mut a, c) = (
        script(vec![call("delete", "{\"p\":1}"), say("deleted")]),
        Acts {
            mode: Mode::Confirm,
            ran: vec![],
        },
        AtomicBool::new(false),
    );
    let mut eng = rig.engine();
    let mut st = eng
        .submit(
            &req("rm"),
            LIM,
            &mut Ports {
                model: &mut m,
                actions: &mut a,
                cancel: &c,
            },
        )
        .unwrap();
    assert_eq!(st.status, Status::Paused);
    assert!(a.ran.is_empty());
    assert_eq!(rig.store.pending_all().unwrap().len(), 1);
    eng.resume(
        &mut st,
        true,
        false,
        &mut Ports {
            model: &mut m,
            actions: &mut a,
            cancel: &c,
        },
    )
    .unwrap();
    assert_eq!(st.status, Status::Completed);
    assert_eq!(a.ran, [("delete".to_string(), true)]);
    assert!(rig.store.pending_all().unwrap().is_empty());
    assert_eq!(
        eng.resume(
            &mut st,
            true,
            false,
            &mut Ports {
                model: &mut m,
                actions: &mut a,
                cancel: &c
            }
        ),
        Err(EngineError::NotWaitingForApproval)
    );
}

#[test]
fn cancelling_a_paused_run_clears_the_durable_approval_immediately() {
    let rig = Rig::new();
    let (mut m, mut a) = (
        script(vec![call("delete", "{}")]),
        Acts { mode: Mode::Confirm, ran: vec![] },
    );
    let cancel = AtomicBool::new(false);
    let mut engine = rig.engine();
    let mut state = engine.submit(
        &req("remove the file"),
        LIM,
        &mut Ports { model: &mut m, actions: &mut a, cancel: &cancel },
    ).unwrap();

    assert_eq!(state.status, Status::Paused);
    assert_eq!(rig.store.pending_all().unwrap().len(), 1);
    engine.cancel_state(&mut state, &cancel).unwrap();

    assert!(cancel.load(Ordering::SeqCst));
    assert_eq!(state.status, Status::Cancelled);
    assert!(state.pending.is_none());
    assert!(rig.store.pending_all().unwrap().is_empty());
}

#[test]
fn declined_tampered_and_expired_approvals_never_execute() {
    for case in ["decline", "tamper", "expire"] {
        let rig = Rig::new();
        let (mut m, mut a, c) = (
            script(vec![call("delete", "{\"p\":1}"), say("ok then")]),
            Acts {
                mode: Mode::Confirm,
                ran: vec![],
            },
            AtomicBool::new(false),
        );
        let mut eng = rig.engine();
        let mut st = eng
            .submit(
                &req("rm"),
                LIM,
                &mut Ports {
                    model: &mut m,
                    actions: &mut a,
                    cancel: &c,
                },
            )
            .unwrap();
        match case {
            "tamper" => {
                if let Some(p) = st.pending.as_mut() {
                    p.call.args = "{\"p\":2}".into();
                }
            }
            "expire" => rig.unix.set(1_000 + APPROVAL_TTL_SECS + 1),
            _ => {}
        }
        eng.resume(
            &mut st,
            case != "decline",
            false,
            &mut Ports {
                model: &mut m,
                actions: &mut a,
                cancel: &c,
            },
        )
        .unwrap();
        assert!(a.ran.is_empty(), "{case} must not execute");
        if case == "tamper" {
            // A changed durable payload is fail-closed: recovery is required, nothing ran.
            assert_eq!(st.status, Status::RecoveryRequired, "{case}");
        } else {
            assert_eq!(st.status, Status::Completed, "{case}");
            assert!(
                st.messages.iter().any(|x| x.content.contains("denied")),
                "{case}"
            );
        }
    }
}

#[test]
fn a_second_copy_cannot_reuse_a_consumed_approval() {
    let rig = Rig::new();
    let (mut m, mut a, c) = (
        script(vec![call("delete", "{}")]),
        Acts {
            mode: Mode::Confirm,
            ran: vec![],
        },
        AtomicBool::new(false),
    );
    let mut eng = rig.engine();
    let mut st = eng
        .submit(
            &req("rm"),
            LIM,
            &mut Ports {
                model: &mut m,
                actions: &mut a,
                cancel: &c,
            },
        )
        .unwrap();
    rig.store.take_pending("r1").unwrap();
    eng.resume(
        &mut st,
        true,
        true,
        &mut Ports {
            model: &mut m,
            actions: &mut a,
            cancel: &c,
        },
    ).unwrap();
    assert_eq!(st.status, Status::RecoveryRequired);
    assert!(st.pending.is_none());
    assert!(st.error.contains("approval"));
    assert!(a.ran.is_empty());
}

#[test]
fn changed_durable_approval_payload_is_rejected_before_action_execution() {
    let rig = Rig::new();
    let (mut model, mut actions, cancel) = (
        script(vec![call("delete", "{\"path\":\"x.txt\"}")]),
        Acts { mode: Mode::Confirm, ran: vec![] },
        AtomicBool::new(false),
    );
    let mut engine = rig.engine();
    let mut state = engine.submit(
        &req("remove the file"),
        LIM,
        &mut Ports { model: &mut model, actions: &mut actions, cancel: &cancel },
    ).unwrap();
    assert_eq!(state.status, Status::Paused);

    let pending = rig.store.pending_all().unwrap();
    let (_, payload) = pending.into_iter().next().unwrap();
    let mut value: serde_json::Value = serde_json::from_str(&payload).unwrap();
    value["ticket"] = serde_json::Value::String("forged-ticket".into());
    rig.store.save_pending("r1", &value.to_string()).unwrap();

    engine.resume(
        &mut state,
        true,
        true,
        &mut Ports { model: &mut model, actions: &mut actions, cancel: &cancel },
    ).unwrap();

    assert_eq!(state.status, Status::RecoveryRequired);
    assert!(state.pending.is_none());
    assert!(actions.ran.is_empty());
}

#[test]
fn cancel_during_model_turn_is_a_stop_not_a_failure() {
    let rig = Rig::new();
    struct Aborting<'c>(&'c AtomicBool);
    impl ModelPort for Aborting<'_> {
        fn turn(&mut self, _: &[Message]) -> Result<ModelReply, String> {
            self.0.store(true, Ordering::SeqCst);
            Err("aborted".into())
        }
    }
    let c = AtomicBool::new(false);
    let (mut m, mut a) = (
        Aborting(&c),
        Acts {
            mode: Mode::Ok,
            ran: vec![],
        },
    );
    let st = rig
        .engine()
        .submit(
            &req("x"),
            LIM,
            &mut Ports {
                model: &mut m,
                actions: &mut a,
                cancel: &c,
            },
        )
        .unwrap();
    assert_eq!(st.status, Status::Cancelled);
    assert!(st.error.is_empty());
}

#[test]
fn turn_budget_ends_in_safe_stop() {
    let rig = Rig::new();
    let (mut m, mut a, c) = (
        script((0..9).map(|_| call("read", "{}")).collect()),
        Acts {
            mode: Mode::Ok,
            ran: vec![],
        },
        AtomicBool::new(false),
    );
    let st = rig
        .engine()
        .submit(
            &req("loop"),
            Limits {
                max_turns: 2,
                ..LIM
            },
            &mut Ports {
                model: &mut m,
                actions: &mut a,
                cancel: &c,
            },
        )
        .unwrap();
    assert_eq!(
        (st.status, st.error.as_str()),
        (Status::SafeStop, "turn budget exhausted")
    );
}

#[test]
fn time_budget_counts_active_time_only() {
    let rig = Rig::new();
    let (mut m, mut a, c) = (
        script(vec![call("delete", "{}"), say("fin")]),
        Acts {
            mode: Mode::Confirm,
            ran: vec![],
        },
        AtomicBool::new(false),
    );
    let mut eng = rig.engine();
    let mut st = eng
        .submit(
            &req("rm"),
            Limits {
                max_turns: 4,
                max_active: Duration::from_secs(10),
            },
            &mut Ports {
                model: &mut m,
                actions: &mut a,
                cancel: &c,
            },
        )
        .unwrap();
    rig.mono_ms.set(3_600_000); // the owner takes an hour to decide
    eng.resume(
        &mut st,
        true,
        false,
        &mut Ports {
            model: &mut m,
            actions: &mut a,
            cancel: &c,
        },
    )
    .unwrap();
    assert_eq!(st.status, Status::Completed);
}

#[test]
fn unknown_outcome_requires_recovery_and_is_never_retried() {
    let rig = Rig::new();
    let (mut m, mut a, c) = (
        script(vec![call("write", "{}"), say("never")]),
        Acts {
            mode: Mode::Unknown,
            ran: vec![],
        },
        AtomicBool::new(false),
    );
    let st = rig
        .engine()
        .submit(
            &req("w"),
            LIM,
            &mut Ports {
                model: &mut m,
                actions: &mut a,
                cancel: &c,
            },
        )
        .unwrap();
    assert_eq!(st.status, Status::RecoveryRequired);
    assert!(st.error.contains("unknown"));
    assert_eq!(m.1.borrow().len(), 1);
}

#[test]
fn admission_refuses_empty_input_wrong_policy_and_zero_budget() {
    let rig = Rig::new();
    let (mut m, mut a, c) = (
        script(vec![]),
        Acts {
            mode: Mode::Ok,
            ran: vec![],
        },
        AtomicBool::new(false),
    );
    let mut p = Ports {
        model: &mut m,
        actions: &mut a,
        cancel: &c,
    };
    let mut eng = rig.engine();
    assert!(matches!(
        eng.submit(&req("   "), LIM, &mut p),
        Err(EngineError::Admission(_))
    ));
    let mut r = req("x");
    r.policy_version = "old".into();
    assert!(matches!(
        eng.submit(&r, LIM, &mut p),
        Err(EngineError::Admission(_))
    ));
    assert!(matches!(
        eng.submit(
            &req("x"),
            Limits {
                max_turns: 0,
                ..LIM
            },
            &mut p
        ),
        Err(EngineError::Admission(_))
    ));
    assert!(rig.store.get("r1").is_err());
}

#[test]
fn model_failure_ends_failed_with_the_reason() {
    let rig = Rig::new();
    let (mut m, mut a, c) = (
        script(vec![Err("provider down".into())]),
        Acts {
            mode: Mode::Ok,
            ran: vec![],
        },
        AtomicBool::new(false),
    );
    let st = rig
        .engine()
        .submit(
            &req("x"),
            LIM,
            &mut Ports {
                model: &mut m,
                actions: &mut a,
                cancel: &c,
            },
        )
        .unwrap();
    assert_eq!(
        (st.status, st.error.as_str()),
        (Status::Failed, "provider down")
    );
}

#[test]
fn scope_triage_and_restore() {
    // out-of-scope capability is denied and never executes
    let rig = Rig::new();
    let (mut m, mut a, c) = (
        script(vec![call("shell", "{}"), say("fine")]),
        Acts {
            mode: Mode::Ok,
            ran: vec![],
        },
        AtomicBool::new(false),
    );
    let mut r = req("x");
    r.allowed = Some(vec!["read".into()]);
    let st = rig
        .engine()
        .submit(
            &r,
            LIM,
            &mut Ports {
                model: &mut m,
                actions: &mut a,
                cancel: &c,
            },
        )
        .unwrap();
    assert!(
        a.ran.is_empty()
            && st
                .messages
                .iter()
                .any(|x| x.content.contains("outside the scope"))
    );
    // an empty scope exposes nothing at all
    let rig = Rig::new();
    let (mut m, mut a) = (
        script(vec![call("read", "{}"), say("fine")]),
        Acts {
            mode: Mode::Ok,
            ran: vec![],
        },
    );
    let mut r = req("x");
    r.allowed = Some(vec![]);
    rig.engine()
        .submit(
            &r,
            LIM,
            &mut Ports {
                model: &mut m,
                actions: &mut a,
                cancel: &c,
            },
        )
        .unwrap();
    assert!(a.ran.is_empty());
    // triage never runs tools: it escalates
    let rig = Rig::new();
    let (mut m, mut a) = (
        script(vec![call("read", "{}")]),
        Acts {
            mode: Mode::Ok,
            ran: vec![],
        },
    );
    let mut r = req("x");
    r.triage = true;
    let st = rig
        .engine()
        .submit(
            &r,
            LIM,
            &mut Ports {
                model: &mut m,
                actions: &mut a,
                cancel: &c,
            },
        )
        .unwrap();
    assert!(
        st.escalate && a.ran.is_empty() && st.output.is_empty() && st.status == Status::Completed
    );
}

#[test]
fn paused_run_restores_without_executing_and_keeps_its_budget() {
    let rig = Rig::new();
    let c = AtomicBool::new(false);
    let (mut m, mut a) = (
        script(vec![call("delete", "{\"p\":1}")]),
        Acts {
            mode: Mode::Confirm,
            ran: vec![],
        },
    );
    let lim = Limits {
        max_turns: 4,
        max_active: Duration::from_secs(10),
    };
    rig.mono_ms.set(0);
    let mut eng = rig.engine();
    let st = eng
        .submit(
            &req("rm"),
            lim,
            &mut Ports {
                model: &mut m,
                actions: &mut a,
                cancel: &c,
            },
        )
        .unwrap();
    assert_eq!(st.status, Status::Paused);
    drop(st); // "restart": only the store survives
    let mut st = eng.restore("r1", lim).unwrap().expect("restorable");
    assert!(st.restored && a.ran.is_empty());
    assert_eq!(st.messages[0].content, "rm");
    let (mut m2, mut a2) = (
        script(vec![]),
        Acts {
            mode: Mode::Confirm,
            ran: vec![],
        },
    );
    eng.resume(
        &mut st,
        true,
        true,
        &mut Ports {
            model: &mut m2,
            actions: &mut a2,
            cancel: &c,
        },
    )
    .unwrap();
    assert_eq!(a2.ran, [("delete".to_string(), true)]);
    assert_eq!(st.status, Status::Completed);
    assert!(eng.restore("r1", lim).unwrap().is_none());
    assert!(eng.restore("r1", lim).unwrap().is_none());
}

#[test]
fn secret_bearing_approval_arguments_are_never_written_to_pending_storage() {
    struct Redacting(Acts);
    impl ActionPort for Redacting {
        fn execute(&mut self, call: &Call, confirmed: bool) -> ActionOutcome {
            self.0.execute(call, confirmed)
        }
        fn capability(&self, tool: &str) -> String {
            self.0.capability(tool)
        }
        fn redact(&self, value: &str) -> String {
            value.replace("sk-secret", "***")
        }
    }

    let rig = Rig::new();
    let (mut model, mut actions) = (
        script(vec![call("delete", "{\"token\":\"sk-secret\"}")]),
        Redacting(Acts { mode: Mode::Confirm, ran: vec![] }),
    );
    let cancel = AtomicBool::new(false);
    let mut engine = rig.engine();
    let mut state = engine.submit(
        &req("delete the resource"),
        LIM,
        &mut Ports { model: &mut model, actions: &mut actions, cancel: &cancel },
    ).unwrap();

    assert_eq!(state.status, Status::Paused);
    let pending = rig.store.pending_all().unwrap();
    assert_eq!(pending.len(), 1);
    assert!(!pending[0].1.contains("sk-secret"));
    assert!(!pending[0].1.contains("token"));
    assert!(!pending[0].1.contains("ticket"));
    assert!(pending[0].1.contains("checkpoint_unavailable"));
    assert!(engine.restore("r1", LIM).unwrap().is_none());

    // The marker remains consumable by the live in-memory approval, but cannot restore after restart.
    engine.resume(
        &mut state,
        true,
        true,
        &mut Ports { model: &mut model, actions: &mut actions, cancel: &cancel },
    ).unwrap();
    assert_eq!(state.status, Status::Completed);
    assert_eq!(actions.0.ran, [("delete".to_owned(), true)]);
}

#[test]
fn secret_bearing_or_oversized_checkpoints_are_not_restorable() {
    struct Redacting(Acts);
    impl ActionPort for Redacting {
        fn execute(&mut self, c: &Call, k: bool) -> ActionOutcome {
            self.0.execute(c, k)
        }
        fn capability(&self, t: &str) -> String {
            self.0.capability(t)
        }
        fn redact(&self, text: &str) -> String {
            text.replace("sk-secret", "***")
        }
    }
    let rig = Rig::new();
    let c = AtomicBool::new(false);
    let (mut m, mut a) = (
        script(vec![call("delete", "{}")]),
        Redacting(Acts {
            mode: Mode::Confirm,
            ran: vec![],
        }),
    );
    let mut eng = rig.engine();
    let st = eng
        .submit(
            &req("key is sk-secret"),
            LIM,
            &mut Ports {
                model: &mut m,
                actions: &mut a,
                cancel: &c,
            },
        )
        .unwrap();
    assert_eq!(st.status, Status::Paused);
    assert!(eng.restore("r1", LIM).unwrap().is_none());
    let stored = rig.store.pending_all().unwrap();
    assert!(!stored[0].1.contains("sk-secret"));
}


struct DirectActs(Acts);
impl ActionPort for DirectActs {
    fn execute(&mut self, c: &Call, confirmed: bool) -> ActionOutcome {
        self.0.execute(c, confirmed)
    }
    fn capability(&self, t: &str) -> String {
        self.0.capability(t)
    }
    fn direct_result_output(&self, call: &Call, status: &str, text: &str) -> Option<String> {
        (call.tool == "get_datetime" && status == "ok").then(|| format!("direct: {text}"))
    }
}

#[test]
fn first_turn_direct_result_finishes_without_a_second_model_call() {
    let rig = Rig::new();
    let (mut m, mut a, c) = (
        script(vec![call("get_datetime", "{}")]),
        DirectActs(Acts { mode: Mode::Ok, ran: vec![] }),
        AtomicBool::new(false),
    );
    let st = rig.engine().submit(
        &req("what time is it?"),
        LIM,
        &mut Ports { model: &mut m, actions: &mut a, cancel: &c },
    ).unwrap();

    assert_eq!(st.status, Status::Completed);
    assert_eq!(st.output, "direct: done");
    assert_eq!(a.0.ran, [("get_datetime".into(), false)]);
    assert_eq!(m.1.borrow().len(), 1);
}


#[test]
fn unavailable_secure_nonce_fails_the_approval_without_leaving_a_running_step() {
    let rig = Rig::new();
    let mut engine = Engine {
        store: &rig.store,
        policy_version: "p1".into(),
        now_unix: Box::new(|| 1_000),
        mono: Box::new(|| rig.base + Duration::from_millis(rig.mono_ms.get())),
        nonce: Box::new(String::new),
    };
    let (mut model, mut actions, cancel) = (
        script(vec![call("delete_file", "{}")]),
        Acts { mode: Mode::Confirm, ran: vec![] },
        AtomicBool::new(false),
    );
    let state = engine.submit(
        &req("delete the file"),
        LIM,
        &mut Ports { model: &mut model, actions: &mut actions, cancel: &cancel },
    ).unwrap();

    assert_eq!(state.status, Status::Failed);
    assert!(state.pending.is_none());
    assert!(state.error.contains("secure approval nonce unavailable"));
    assert_eq!(rig.store.steps("r1").unwrap(), [("0001".into(), "failed".into())]);
    assert!(rig.store.pending_all().unwrap().is_empty());
}
