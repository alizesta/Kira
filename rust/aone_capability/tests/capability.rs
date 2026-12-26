use aone_capability::authorize::*;
use aone_capability::broker::*;
use aone_capability::catalogue::*;
use aone_core::kernel::ManualClock;
use serde_json::json;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::Arc;
use std::time::Duration;

fn cap(id: &str, p: Permission) -> Capability {
    let mut c = Capability::new(id, p, "py");
    c.args = vec![ArgSpec::new("path", ArgType::Str, true)];
    c
}

fn args(v: serde_json::Value) -> Args {
    v.as_object().cloned().unwrap_or_default()
}

fn ctx(text: &str) -> AuthContext {
    AuthContext {
        character_id: "kira".into(),
        session_id: "s1".into(),
        run_id: "r1".into(),
        workspace: None,
        user_text: text.into(),
    }
}

fn auth() -> Authorizer {
    let mut c = Catalogue::new();
    c.register(cap("fs.read", Permission::Read)).unwrap();
    c.register(cap("web.fetch", Permission::Read)).unwrap();
    c.register(cap("win.volume", Permission::Control)).unwrap();
    let mut gated = cap("fs.write", Permission::File);
    gated.intent_keywords = vec!["بنویس".into(), "write".into()];
    gated.needs_workspace = true;
    c.register(gated).unwrap();
    c.register(cap("fs.delete", Permission::Protected)).unwrap();
    // mark web as external via direct construction below
    let mut web = cap("net.page", Permission::Read);
    web.external = true;
    c.register(web).unwrap();
    Authorizer::new(c, 1)
}

fn allowed(d: Decision) -> Authorized {
    match d {
        Decision::Allow(a) => a,
        other => panic!("expected allow, got {other:?}"),
    }
}

#[test]
fn catalogue_rejects_bad_and_duplicate_ids() {
    let mut c = Catalogue::new();
    assert_eq!(
        c.register(cap("Bad Id", Permission::Read)),
        Err(CatalogueError::InvalidId)
    );
    c.register(cap("a.b", Permission::Read)).unwrap();
    assert_eq!(
        c.register(cap("a.b", Permission::Read)),
        Err(CatalogueError::Duplicate)
    );
    let mut nb = cap("x", Permission::Read);
    nb.backends.clear();
    assert_eq!(c.register(nb), Err(CatalogueError::NoBackend));
    assert!(Permission::from_level(0).is_none() && Permission::from_level(9).is_none());
}

#[test]
fn unknown_capability_and_bad_args_deny() {
    let a = auth();
    assert_eq!(
        a.authorize(&ctx(""), "nope", &args(json!({}))),
        Decision::Deny(Deny::UnknownCapability)
    );
    for bad in [
        json!({}),
        json!({"path": 5}),
        json!({"path": "x", "extra": 1}),
    ] {
        assert!(matches!(
            a.authorize(&ctx(""), "fs.read", &args(bad)),
            Decision::Deny(Deny::BadArgs(_))
        ));
    }
    assert!(matches!(
        a.authorize(&ctx(""), "fs.read", &args(json!({"path": "x"}))),
        Decision::Allow(_)
    ));
}

#[test]
fn scope_and_intent_gates_fail_closed() {
    let a = auth();
    let mut c = ctx("please write it");
    c.character_id.clear();
    assert_eq!(
        a.authorize(&c, "fs.read", &args(json!({"path": "x"}))),
        Decision::Deny(Deny::ScopeMissing)
    );
    let w = args(json!({"path": "x"}));
    // no workspace → scope; with workspace but no intent → intent
    assert_eq!(
        a.authorize(&ctx("write it"), "fs.write", &w),
        Decision::Deny(Deny::ScopeMissing)
    );
    let mut c = ctx("hello");
    c.workspace = Some("w".into());
    assert_eq!(
        a.authorize(&c, "fs.write", &w),
        Decision::Deny(Deny::IntentRequired)
    );
    c.user_text = "لطفا   بنویس".into();
    assert!(matches!(
        a.authorize(&c, "fs.write", &w),
        Decision::Allow(_)
    ));
}

#[test]
fn protected_needs_one_shot_grant_bound_to_exact_args() {
    let a = auth();
    let c = ctx("");
    let x = args(json!({"path": "a"}));
    let Decision::RequireApproval { reason, digest } = a.authorize(&c, "fs.delete", &x) else {
        panic!()
    };
    assert_eq!(reason, "protected");
    a.grant("s1", &digest);
    // a different argument is a different operation
    assert!(matches!(
        a.authorize(&c, "fs.delete", &args(json!({"path": "b"}))),
        Decision::RequireApproval { .. }
    ));
    let ok = allowed(a.authorize(&c, "fs.delete", &x));
    assert!(ok.digest() == digest);
    // one-shot
    assert!(matches!(
        a.authorize(&c, "fs.delete", &x),
        Decision::RequireApproval { .. }
    ));
    // other run, other session cannot reuse it
    a.grant("s1", &digest);
    let mut other = ctx("");
    other.run_id = "r2".into();
    assert!(matches!(
        a.authorize(&other, "fs.delete", &x),
        Decision::RequireApproval { .. }
    ));
    let mut s2 = ctx("");
    s2.session_id = "s2".into();
    assert!(matches!(
        a.authorize(&s2, "fs.delete", &x),
        Decision::RequireApproval { .. }
    ));
    a.revoke_grants("s1");
    assert!(matches!(
        a.authorize(&c, "fs.delete", &x),
        Decision::RequireApproval { .. }
    ));
}

#[test]
fn external_content_taints_until_end_of_turn() {
    let a = auth();
    let c = ctx("");
    let v = args(json!({"path": "x"}));
    let page = allowed(a.authorize(&c, "net.page", &v));
    assert!(matches!(
        a.authorize(&c, "win.volume", &v),
        Decision::Allow(_)
    ));
    a.record_result(&page, true);
    assert!(a.is_tainted("s1") && a.sources("s1") == ["net.page"]);
    let Decision::RequireApproval { reason, .. } = a.authorize(&c, "win.volume", &v) else {
        panic!()
    };
    assert_eq!(reason, "tainted");
    // another session is unaffected
    let mut s2 = ctx("");
    s2.session_id = "s2".into();
    assert!(matches!(
        a.authorize(&s2, "win.volume", &v),
        Decision::Allow(_)
    ));
    a.end_turn("s1");
    assert!(matches!(
        a.authorize(&c, "win.volume", &v),
        Decision::Allow(_)
    ));
}

struct Py {
    calls: AtomicU32,
    reply: Result<String, AdapterError>,
}
impl Adapter for Py {
    fn execute(&self, _: &str, _: &Args, _: &AtomicBool) -> Result<String, AdapterError> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        match &self.reply {
            Ok(s) => Ok(s.clone()),
            Err(AdapterError::Unavailable) => Err(AdapterError::Unavailable),
            Err(AdapterError::Failed(m)) => Err(AdapterError::Failed(m.clone())),
        }
    }
}

fn broker(reply: Result<String, AdapterError>) -> (ExecutionBroker, Arc<Py>, Arc<ManualClock>) {
    let clock = Arc::new(ManualClock::new(0));
    let py = Arc::new(Py {
        calls: AtomicU32::new(0),
        reply,
    });
    let mut b = ExecutionBroker::new(clock.clone());
    b.register("py", py.clone());
    (b, py, clock)
}

#[test]
fn broker_runs_authorized_call_redacts_and_journals() {
    let a = auth();
    let (b, _, _) = broker(Ok("done api_key=SECRET123 ok".into()));
    let call = allowed(a.authorize(&ctx(""), "fs.read", &args(json!({"path": "x"}))));
    let r = b.execute(&call, &AtomicBool::new(false));
    assert_eq!(r.status, Status::Ok);
    assert!(!r.text.contains("SECRET123") && r.text.contains("[REDACTED]"));
    let j = &b.recent(1)[0];
    assert!(j.status == Status::Ok && !j.summary.contains("SECRET123"));
}

#[test]
fn private_params_are_journaled_by_length_only() {
    let mut c = Catalogue::new();
    let mut k = cap("note.add", Permission::Read);
    k.args = vec![ArgSpec::new("content", ArgType::Str, true)];
    c.register(k).unwrap();
    let a = Authorizer::new(c, 1);
    let (b, _, _) = broker(Ok("ok".into()));
    let call = allowed(a.authorize(
        &ctx(""),
        "note.add",
        &args(json!({"content": "my secret diary"})),
    ));
    b.execute(&call, &AtomicBool::new(false));
    let j = &b.recent(1)[0];
    assert_eq!(j.args, "content=<15 chars>");
}

#[test]
fn output_is_clipped() {
    let mut c = Catalogue::new();
    let mut k = cap("big", Permission::Read);
    k.max_output = 10;
    c.register(k).unwrap();
    let a = Authorizer::new(c, 1);
    let (b, _, _) = broker(Ok("x".repeat(100)));
    let call = allowed(a.authorize(&ctx(""), "big", &args(json!({"path": "p"}))));
    let r = b.execute(&call, &AtomicBool::new(false));
    assert!(r.text.starts_with("xxxxxxxxxx") && r.text.contains("clipped"));
}

#[test]
fn side_effect_failure_is_never_blindly_repeated() {
    let a = auth();
    let (b, py, _) = broker(Err(AdapterError::Failed("boom".into())));
    let c = ctx("");
    let v = args(json!({"path": "x"}));
    let call = allowed(a.authorize(&c, "win.volume", &v));
    assert_eq!(
        b.execute(&call, &AtomicBool::new(false)).status,
        Status::Error
    );
    let again = allowed(a.authorize(&c, "win.volume", &v));
    let r = b.execute(&again, &AtomicBool::new(false));
    assert_eq!(
        (r.status, r.text.as_str()),
        (Status::Blocked, "no_blind_repeat")
    );
    assert_eq!(py.calls.load(Ordering::SeqCst), 1);
}

#[test]
fn unavailable_backend_falls_through_and_records_the_real_one() {
    let mut c = Catalogue::new();
    let mut k = cap("multi", Permission::Read);
    k.backends = vec!["uia".into(), "py".into()];
    c.register(k).unwrap();
    let a = Authorizer::new(c, 1);
    let clock = Arc::new(ManualClock::new(0));
    let mut b = ExecutionBroker::new(clock);
    b.register(
        "uia",
        Arc::new(Py {
            calls: AtomicU32::new(0),
            reply: Err(AdapterError::Unavailable),
        }),
    );
    b.register(
        "py",
        Arc::new(Py {
            calls: AtomicU32::new(0),
            reply: Ok("fine".into()),
        }),
    );
    let call = allowed(a.authorize(&ctx(""), "multi", &args(json!({"path": "p"}))));
    let r = b.execute(&call, &AtomicBool::new(false));
    assert_eq!((r.status, r.backend.as_str()), (Status::Ok, "py"));
}

#[test]
fn missing_adapter_and_cancel_are_reported() {
    let a = auth();
    let clock = Arc::new(ManualClock::new(0));
    let b = ExecutionBroker::new(clock);
    let call = allowed(a.authorize(&ctx(""), "fs.read", &args(json!({"path": "x"}))));
    assert_eq!(
        b.execute(&call, &AtomicBool::new(false)).text,
        "no backend available"
    );
    let (b, py, _) = broker(Ok("x".into()));
    let call2 = allowed(a.authorize(&ctx(""), "web.fetch", &args(json!({"path": "x"}))));
    assert_eq!(
        b.execute(&call2, &AtomicBool::new(true)).status,
        Status::Cancelled
    );
    assert_eq!(py.calls.load(Ordering::SeqCst), 0);
}

#[test]
fn slow_adapter_is_a_timeout() {
    struct Slow(Arc<ManualClock>);
    impl Adapter for Slow {
        fn execute(&self, _: &str, _: &Args, _: &AtomicBool) -> Result<String, AdapterError> {
            self.0.advance(Duration::from_secs(60));
            Ok("late".into())
        }
    }
    let a = auth();
    let clock = Arc::new(ManualClock::new(0));
    let mut b = ExecutionBroker::new(clock.clone());
    b.register("py", Arc::new(Slow(clock)));
    let call = allowed(a.authorize(&ctx(""), "fs.read", &args(json!({"path": "x"}))));
    assert_eq!(
        b.execute(&call, &AtomicBool::new(false)).status,
        Status::Timeout
    );
}

#[test]
fn hung_adapter_is_stopped_at_the_deadline_without_waiting_for_it() {
    struct Hang(Arc<AtomicBool>);
    impl Adapter for Hang {
        fn execute(&self, _: &str, _: &Args, cancel: &AtomicBool) -> Result<String, AdapterError> {
            while !cancel.load(Ordering::SeqCst) {
                std::thread::sleep(Duration::from_millis(5));
            }
            self.0.store(true, Ordering::SeqCst);
            Ok("late".into())
        }
    }
    let mut c = Catalogue::new();
    let mut quick = cap("fs.read", Permission::Read);
    quick.timeout = Duration::from_millis(150);
    c.register(quick).unwrap();
    let a = Authorizer::new(c, 1);
    let saw_cancel = Arc::new(AtomicBool::new(false));
    let mut b = ExecutionBroker::new(Arc::new(aone_core::kernel::SystemMonotonic::default()));
    b.register("py", Arc::new(Hang(saw_cancel.clone())));
    let call = allowed(a.authorize(&ctx(""), "fs.read", &args(json!({"path": "x"}))));
    let t = std::time::Instant::now();
    assert_eq!(b.execute(&call, &AtomicBool::new(false)).status, Status::Timeout);
    assert!(t.elapsed() < Duration::from_secs(5));
    for _ in 0..200 {
        if saw_cancel.load(Ordering::SeqCst) { break; }
        std::thread::sleep(Duration::from_millis(10));
    }
    assert!(saw_cancel.load(Ordering::SeqCst), "worker must be told to cancel");
}

#[test]
fn redact_masks_values_only() {
    assert_eq!(redact("token: abc def"), "token: [REDACTED] def");
    assert_eq!(redact("password=\"p\" x"), "password=\"[REDACTED]\" x");
    assert_eq!(redact("tokens are fine"), "tokens are fine");
    assert_eq!(redact("سلام token=1"), "سلام token=[REDACTED]");
}

#[test]
fn broker_redacts_json_multiword_and_known_tokens_in_result_and_journal() {
    let jwt = "eyJhbGciOiJIUzI1NiJ9.eyJzdWIiOiIxMjM0NTY3ODkwIn0.SflKxwRJSMeKKF2QT4fwpMeJf36POk6yJV_adQssw5c";
    let reply = format!(
        "{{\"api_key\":\"my secret phrase\",\"authorization\":\"Bearer super-token-123\",\"note\":\"sk-abcdefghijklmnopqrstuvwxyz {jwt}\"}}"
    );
    let a = auth();
    let (b, _, _) = broker(Ok(reply));
    let call = allowed(a.authorize(&ctx(""), "fs.read", &args(json!({"path": "x"}))));
    let r = b.execute(&call, &AtomicBool::new(false));
    assert_eq!(r.status, Status::Ok);
    let journal = &b.recent(1)[0];
    for secret in ["my secret phrase", "secret phrase", "super-token-123", "sk-abcdefghijklmnopqrstuvwxyz", jwt] {
        assert!(!r.text.contains(secret), "result leaked {secret}: {}", r.text);
        assert!(!journal.summary.contains(secret), "journal leaked {secret}: {}", journal.summary);
    }
    assert!(r.text.contains("[REDACTED]"));
}

#[test]
fn path_arguments_obey_the_harness_path_policy() {
    let mut c = Catalogue::new();
    let mut k = cap("file.read", Permission::Read);
    k.args = vec![ArgSpec::new("path", ArgType::Str, true).path()];
    k.needs_workspace = true;
    c.register(k).unwrap();
    let a = Authorizer::new(c, 1).with_blocked_roots(vec!["/opt/kira".into()]);
    let mut context = ctx("read");
    context.workspace = Some("/work/proj".into());
    let try_path = |p: &str| a.authorize(&context, "file.read", &args(json!({ "path": p })));
    assert!(matches!(try_path("src/main.rs"), Decision::Allow(_)));
    assert!(matches!(try_path("/work/proj/a/../b.txt"), Decision::Allow(_)));
    for bad in ["../secret.txt", "a/../../etc/passwd", "/etc/passwd", "/opt/kira/x", ".ssh/id_rsa", "src/.env", "a\0b"] {
        assert!(
            matches!(try_path(bad), Decision::Deny(Deny::BadArgs(_))),
            "{bad} must be refused"
        );
    }
}
