use kira_harness_core::engine::*;
use kira_harness_core::store::RunStore;
use kira_harness_core::Status;
use std::collections::VecDeque;
use std::sync::atomic::AtomicBool;
use std::time::{Duration, Instant};

struct Script(VecDeque<ModelReply>);
impl ModelPort for Script {
    fn turn(&mut self, _: &[Message]) -> Result<ModelReply, String> {
        self.0.pop_front().ok_or_else(|| "script exhausted".into())
    }
}
struct Acts {
    verdict: Option<bool>,
    confirm: bool,
    ran: Vec<String>,
}
impl ActionPort for Acts {
    fn execute(&mut self, c: &Call, confirmed: bool) -> ActionOutcome {
        if self.confirm && !confirmed {
            return ActionOutcome::NeedsConfirm {
                summary: "do it".into(),
            };
        }
        self.ran.push(c.tool.clone());
        ActionOutcome::Done {
            ok: true,
            status: "ok".into(),
            text: "done".into(),
        }
    }
    fn capability(&self, t: &str) -> String {
        format!("cap:{t}")
    }
    fn verify(&mut self, _: &Call, _: &str) -> Option<bool> {
        self.verdict
    }
}

fn call(tool: &str, args: &str) -> Call {
    Call {
        tool: tool.into(),
        args: args.into(),
    }
}
fn reply(text: &str, calls: Vec<Call>, native: bool) -> ModelReply {
    ModelReply {
        text: text.into(),
        calls,
        native,
        ..Default::default()
    }
}
fn engine(store: &RunStore) -> Engine<'_> {
    let base = Instant::now();
    Engine {
        store,
        policy_version: "p1".into(),
        now_unix: Box::new(|| 1_000),
        mono: Box::new(move || base),
        nonce: Box::new(|| "n".into()),
    }
}
fn req() -> RunRequest {
    RunRequest {
        run_id: "r1".into(),
        character: "kira".into(),
        text: "go".into(),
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
    max_turns: 5,
    max_active: Duration::from_secs(60),
};

fn run(verdict: Option<bool>, replies: Vec<ModelReply>) -> (RunState, Acts) {
    let store = RunStore::in_memory().unwrap();
    let mut m = Script(replies.into());
    let mut a = Acts {
        verdict,
        confirm: false,
        ran: vec![],
    };
    let c = AtomicBool::new(false);
    let st = engine(&store)
        .submit(
            &req(),
            LIM,
            &mut Ports {
                model: &mut m,
                actions: &mut a,
                cancel: &c,
            },
        )
        .unwrap();
    (st, a)
}

fn fed(st: &RunState) -> String {
    st.messages
        .iter()
        .filter(|m| m.role == "user" && m.content.starts_with("[result"))
        .map(|m| m.content.clone())
        .collect::<Vec<_>>()
        .join("\n")
}

#[test]
fn failed_verification_turns_success_into_an_error_the_model_sees() {
    let (st, _) = run(
        Some(false),
        vec![
            reply("", vec![call("write_file", "{}")], false),
            reply("sorry, it did not work", vec![], false),
        ],
    );
    assert_eq!(st.status, Status::Completed);
    let seen = fed(&st);
    assert!(seen.contains("[result write_file error]"), "{seen}");
    assert!(seen.contains("could not be verified"), "{seen}");
}

#[test]
fn passed_or_absent_verification_keeps_the_success() {
    for v in [Some(true), None] {
        let (st, a) = run(
            v,
            vec![
                reply("", vec![call("write_file", "{}")], false),
                reply("done", vec![], false),
            ],
        );
        assert_eq!(a.ran, vec!["write_file"]);
        assert!(fed(&st).contains("[result write_file ok]"));
    }
}

#[test]
fn a_repeatedly_unverified_action_is_refused_like_any_failure() {
    let c = call("write_file", "{\"path\":\"a\"}");
    let (st, a) = run(
        Some(false),
        vec![
            reply("", vec![c.clone()], false),
            reply("", vec![c.clone()], false),
            reply("", vec![c.clone()], false),
            reply("giving up", vec![], false),
        ],
    );
    assert_eq!(st.status, Status::Completed);
    assert!(a.ran.len() <= 3, "ran {:?}", a.ran);
}

#[test]
fn native_calls_are_recorded_in_canonical_form_and_text_calls_are_not_duplicated() {
    let (st, _) = run(
        None,
        vec![
            reply(
                "checking",
                vec![call("read_file", "{\"path\":\"a.txt\"}")],
                true,
            ),
            reply("", vec![call("read_file", "{\"path\":\"b\"}")], false),
            reply("fin", vec![], false),
        ],
    );
    let assistant: Vec<&str> = st
        .messages
        .iter()
        .filter(|m| m.role == "assistant")
        .map(|m| m.content.as_str())
        .collect();
    assert_eq!(
        assistant[0],
        "checking\n<kira_tool>{\"args\":{\"path\":\"a.txt\"},\"tool\":\"read_file\"}</kira_tool>"
    );
    assert_eq!(assistant[1], "(tool request)");
    assert_eq!(
        canonical_call(&call("x", "{\\\"ok\\\":true}")).unwrap(),
        "<kira_tool>{\"args\":{\"ok\":true},\"tool\":\"x\"}</kira_tool>"
    );
    assert!(canonical_call(&call("x", "not json")).is_err());
    assert!(canonical_call(&call("x", "[]")).is_err());
}

#[test]
fn malformed_tool_arguments_are_returned_to_the_model_without_execution() {
    let store = RunStore::in_memory().unwrap();
    let mut m = Script(vec![
        reply("", vec![call("write_file", "not-json")], true),
        reply("I cannot safely execute that request", vec![], false),
    ].into());
    let mut a = Acts {
        verdict: None,
        confirm: false,
        ran: vec![],
    };
    let c = AtomicBool::new(false);
    let st = engine(&store).submit(
        &req(),
        LIM,
        &mut Ports { model: &mut m, actions: &mut a, cancel: &c },
    ).unwrap();
    assert!(a.ran.is_empty());
    assert_eq!(st.status, Status::Completed);
    assert!(fed(&st).contains("[result write_file bad_args]"));
}

#[test]
fn only_the_first_call_of_a_round_runs_and_extra_calls_are_capped() {
    let many: Vec<Call> = (0..7).map(|i| call(&format!("t{i}"), "{}")).collect();
    let (st, a) = run(None, vec![reply("", many, true), reply("end", vec![], false)]);
    assert_eq!(a.ran, vec!["t0"]);
    let first = st.messages.iter().find(|m| m.role == "assistant").unwrap();
    assert_eq!(first.content.matches("<kira_tool>").count(), MAX_CALLS_PER_ROUND);
}

#[test]
fn handoff_is_refused_while_waiting_for_approval() {
    let store = RunStore::in_memory().unwrap();
    let mut m = Script(vec![reply("", vec![call("delete", "{}")], false)].into());
    let mut a = Acts {
        verdict: None,
        confirm: true,
        ran: vec![],
    };
    let c = AtomicBool::new(false);
    let mut e = engine(&store);
    let mut st = e
        .submit(
            &req(),
            LIM,
            &mut Ports {
                model: &mut m,
                actions: &mut a,
                cancel: &c,
            },
        )
        .unwrap();
    assert_eq!(st.status, Status::Paused);
    assert!(e.handoff(&mut st, "kode", None).is_err());
    assert!(st.pending.is_some());
    assert_eq!(store.scope("r1").unwrap().unwrap().profile, "chat");
}
