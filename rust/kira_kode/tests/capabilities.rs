use kira_capability::authorize::{Args, AuthContext, Authorizer, Decision};
use kira_capability::broker::{ExecutionBroker, Status};
use kira_capability::catalogue::Catalogue;
use kira_core::kernel::ManualClock;
use kira_kode::capabilities::{register, KodeAdapter, BACKEND};
use kira_kode::workspace::Workspace;
use serde_json::json;
use std::sync::atomic::AtomicBool;
use std::sync::Arc;

fn args(v: serde_json::Value) -> Args {
    v.as_object().cloned().unwrap_or_default()
}

fn ctx(text: &str) -> AuthContext {
    AuthContext {
        character_id: "kira".into(),
        session_id: "s1".into(),
        run_id: "r1".into(),
        workspace: Some("w".into()),
        user_text: text.into(),
    }
}

fn setup() -> (tempfile::TempDir, Authorizer, ExecutionBroker) {
    let dir = tempfile::tempdir().unwrap();
    let mut cat = Catalogue::new();
    register(&mut cat).unwrap();
    let mut broker = ExecutionBroker::new(Arc::new(ManualClock::new(0)));
    broker.register(
        BACKEND,
        Arc::new(KodeAdapter::new(Workspace::open(dir.path()).unwrap())),
    );
    (dir, Authorizer::new(cat, 1), broker)
}

#[test]
fn write_read_replace_run_go_through_authorizer_and_broker() {
    let (dir, a, b) = setup();
    let cancel = AtomicBool::new(false);
    let c = ctx("");
    let go = |id: &str, v: serde_json::Value| {
        let x = args(v);
        let auth = match a.authorize(&c, id, &x) {
            Decision::Allow(t) => t,
            Decision::RequireApproval { digest, .. } => {
                a.grant("s1", &digest);
                match a.authorize(&c, id, &x) {
                    Decision::Allow(t) => t,
                    other => panic!("{other:?}"),
                }
            }
            other => panic!("{other:?}"),
        };
        b.execute(&auth, &cancel)
    };
    let w = go(
        "kode.write",
        json!({"path": "a.txt", "content": "hello world"}),
    );
    assert_eq!(w.status, Status::Ok, "{w:?}");
    assert_eq!(
        std::fs::read_to_string(dir.path().join("a.txt")).unwrap(),
        "hello world"
    );
    let r = go(
        "kode.replace",
        json!({"path": "a.txt", "old": "world", "new": "kira"}),
    );
    assert_eq!(r.status, Status::Ok, "{r:?}");
    let r = go("kode.read", json!({"path": "a.txt"}));
    assert_eq!((r.status, r.text.as_str()), (Status::Ok, "hello kira"));
    // an ambiguous replace is an error, never a guess
    go("kode.write", json!({"path": "d.txt", "content": "x x"}));
    let r = go(
        "kode.replace",
        json!({"path": "d.txt", "old": "x", "new": "y"}),
    );
    assert_eq!(r.status, Status::Error);
}

#[test]
fn escapes_and_unlisted_commands_are_refused() {
    let (_d, a, b) = setup();
    let cancel = AtomicBool::new(false);
    let c = ctx("");
    let ok = |id: &str, v: serde_json::Value| {
        let x = args(v);
        match a.authorize(&c, id, &x) {
            Decision::Allow(t) => b.execute(&t, &cancel),
            Decision::RequireApproval { digest, .. } => {
                a.grant("s1", &digest);
                let Decision::Allow(t) = a.authorize(&c, id, &x) else {
                    panic!()
                };
                b.execute(&t, &cancel)
            }
            other => panic!("{other:?}"),
        }
    };
    assert_eq!(
        ok("kode.read", json!({"path": "../x"})).status,
        Status::Error
    );
    assert_eq!(
        ok("kode.run", json!({"command": "rm -rf /"})).status,
        Status::Error
    );
    assert_eq!(
        ok("kode.run", json!({"command": "cargo --version"})).status,
        Status::Error
    );
    // no workspace → scope denial for a write
    let mut noscope = ctx("");
    noscope.workspace = None;
    assert!(matches!(
        a.authorize(
            &noscope,
            "kode.write",
            &args(json!({"path":"a","content":"b"}))
        ),
        Decision::Deny(_)
    ));
}
