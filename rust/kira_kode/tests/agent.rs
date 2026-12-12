use kira_capability::authorize::{AuthContext, Authorizer};
use kira_capability::broker::ExecutionBroker;
use kira_capability::catalogue::Catalogue;
use kira_core::kernel::ManualClock;
use kira_harness_core::engine::*;
use kira_harness_core::store::RunStore;
use kira_harness_core::Status;
use kira_kode::agent::{parse_text_calls, CapabilityActions, TextModel};
use kira_kode::capabilities::{register, KodeAdapter, BACKEND};
use kira_kode::workspace::Workspace;
use std::sync::atomic::AtomicBool;
use std::sync::Arc;
use std::time::{Duration, Instant};

fn req() -> RunRequest {
    RunRequest {
        run_id: "r1".into(),
        character: "kira".into(),
        text: "make a file".into(),
        policy_version: "p1".into(),
        session: "s1".into(),
        conversation: "c1".into(),
        profile: "chat".into(),
        allowed: None,
        triage: false,
        escalate_on: vec![],
    }
}

fn engine(store: &RunStore) -> Engine<'_> {
    let base = Instant::now();
    let mut n = 0u32;
    Engine {
        store,
        policy_version: "p1".into(),
        now_unix: Box::new(|| 1_000),
        mono: Box::new(move || base),
        nonce: Box::new(move || {
            n += 1;
            format!("n{n}")
        }),
    }
}

const LIM: Limits = Limits {
    max_turns: 6,
    max_active: Duration::from_secs(60),
};

fn rig(dir: &std::path::Path) -> (Authorizer, ExecutionBroker) {
    let mut cat = Catalogue::new();
    register(&mut cat).unwrap();
    let mut broker = ExecutionBroker::new(Arc::new(ManualClock::new(0)));
    broker.register(
        BACKEND,
        Arc::new(KodeAdapter::new(Workspace::open(dir).unwrap())),
    );
    (Authorizer::new(cat, 1), broker)
}

fn ctx() -> AuthContext {
    AuthContext {
        character_id: "kira".into(),
        session_id: "s1".into(),
        run_id: "r1".into(),
        workspace: Some("w".into()),
        user_text: "make a file".into(),
    }
}

#[test]
fn parser_reads_calls_and_reports_malformed_blocks() {
    let (t, c, e) = parse_text_calls(
        "ok <kira_tool>{\"tool\":\"kode.read\",\"args\":{\"path\":\"a\"}}</kira_tool> done \
         <kira_tool>{bad</kira_tool><kira_tool>{\"tool\":\"x\"}</kira_tool>",
    );
    assert_eq!(c.len(), 1);
    assert_eq!(c[0].tool, "kode.read");
    assert_eq!(e.len(), 2);
    assert!(t.contains("ok") && t.contains("done") && !t.contains("kira_tool"));
}

#[test]
fn engine_runs_a_kode_task_through_authorizer_and_broker_with_owner_approval() {
    let dir = tempfile::tempdir().unwrap();
    let (a, b) = rig(dir.path());
    let store = RunStore::in_memory().unwrap();
    let mut replies = vec![
        "<kira_tool>{\"tool\":\"kode.write\",\"args\":{\"path\":\"hello.py\",\"content\":\"print(1)\\n\"}}</kira_tool>".to_owned(),
        "<kira_tool>{\"tool\":\"kode.run\",\"args\":{\"command\":\"python -m py_compile hello.py\"}}</kira_tool>".to_owned(),
        "Created and checked hello.py".to_owned(),
    ]
    .into_iter();
    let mut model =
        TextModel::new(move |_m: &[Message]| replies.next().ok_or("exhausted".to_owned()));
    let cancel = Arc::new(AtomicBool::new(false));
    let mut actions = CapabilityActions {
        authorizer: &a,
        broker: &b,
        context: ctx(),
        cancel: cancel.clone(),
    };
    let flag = AtomicBool::new(false);
    let mut e = engine(&store);
    let mut st = e
        .submit(
            &req(),
            LIM,
            &mut Ports {
                model: &mut model,
                actions: &mut actions,
                cancel: &flag,
            },
        )
        .unwrap();
    // the file write is File-level (runs); executing a process is Elevated: the engine stops for the owner
    assert_eq!(st.status, Status::Paused, "{:?} {:?}", st.status, st.error);
    assert_eq!(
        std::fs::read_to_string(dir.path().join("hello.py")).unwrap(),
        "print(1)\n"
    );
    assert!(st.pending.as_ref().unwrap().summary.contains("kode.run"));
    e.resume(
        &mut st,
        true,
        false,
        &mut Ports {
            model: &mut model,
            actions: &mut actions,
            cancel: &flag,
        },
    )
    .unwrap();
    assert_eq!(st.status, Status::Completed, "{:?}", st.error);
    assert_eq!(st.output, "Created and checked hello.py");
}

#[test]
fn declining_the_approval_never_runs_the_process() {
    let dir = tempfile::tempdir().unwrap();
    let (a, b) = rig(dir.path());
    let store = RunStore::in_memory().unwrap();
    let mut replies = vec![
        "<kira_tool>{\"tool\":\"kode.run\",\"args\":{\"command\":\"python -m py_compile nothing.py\"}}</kira_tool>".to_owned(),
        "Okay, not running it".to_owned(),
    ]
    .into_iter();
    let mut model =
        TextModel::new(move |_m: &[Message]| replies.next().ok_or("exhausted".to_owned()));
    let mut actions = CapabilityActions {
        authorizer: &a,
        broker: &b,
        context: ctx(),
        cancel: Arc::new(AtomicBool::new(false)),
    };
    let flag = AtomicBool::new(false);
    let mut e = engine(&store);
    let mut st = e
        .submit(
            &req(),
            LIM,
            &mut Ports {
                model: &mut model,
                actions: &mut actions,
                cancel: &flag,
            },
        )
        .unwrap();
    assert_eq!(st.status, Status::Paused);
    e.resume(
        &mut st,
        false,
        false,
        &mut Ports {
            model: &mut model,
            actions: &mut actions,
            cancel: &flag,
        },
    )
    .unwrap();
    assert!(b.recent(10).is_empty(), "nothing may have been executed");
}

#[test]
fn approval_is_void_when_the_workspace_changes_before_confirmation() {
    use kira_kode::agent::FingerprintBound;
    let dir = tempfile::tempdir().unwrap();
    let (a, b) = rig(dir.path());
    let mut replies = vec![
        "<kira_tool>{\"tool\":\"kode.write\",\"args\":{\"path\":\"h.py\",\"content\":\"print(1)\\n\"}}</kira_tool>".to_owned(),
        "<kira_tool>{\"tool\":\"kode.run\",\"args\":{\"command\":\"python -m py_compile h.py\"}}</kira_tool>".to_owned(),
        "done".to_owned(),
    ]
    .into_iter();
    let store = RunStore::in_memory().unwrap();
    let mut model =
        TextModel::new(move |_m: &[Message]| replies.next().ok_or("exhausted".to_owned()));
    let inner = CapabilityActions {
        authorizer: &a,
        broker: &b,
        context: ctx(),
        cancel: Arc::new(AtomicBool::new(false)),
    };
    let mut actions = FingerprintBound::new(inner, Workspace::open(dir.path()).unwrap());
    let flag = AtomicBool::new(false);
    let mut e = engine(&store);
    let mut st = e
        .submit(&req(), LIM, &mut Ports { model: &mut model, actions: &mut actions, cancel: &flag })
        .unwrap();
    assert_eq!(st.status, Status::Paused);
    // the workspace changes after the owner was shown the request
    std::fs::write(dir.path().join("h.py"), "import os\n").unwrap();
    e.resume(&mut st, true, false, &mut Ports { model: &mut model, actions: &mut actions, cancel: &flag })
        .unwrap();
    assert!(
        st.messages.iter().any(|m| m.content.contains("workspace changed since approval")),
        "{:?}",
        st.messages.iter().map(|m| m.content.clone()).collect::<Vec<_>>()
    );
}
