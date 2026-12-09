use kira_kode::command::*;
use kira_kode::gates::*;
use kira_kode::process::*;
use kira_kode::workspace::*;
use std::sync::atomic::AtomicBool;
use std::time::Duration;

fn ws() -> (tempfile::TempDir, Workspace) {
    let d = tempfile::tempdir().unwrap();
    let w = Workspace::open(d.path()).unwrap();
    (d, w)
}

#[test]
fn paths_cannot_escape_or_touch_secrets() {
    let (_d, w) = ws();
    for bad in ["../x", "/etc/passwd", "a/../../x", "c:/x", ""] {
        assert_eq!(w.resolve(bad), Err(WsError::Escape), "{bad}");
    }
    for secret in [".env", "keys/id_rsa", ".ssh/config", "my passwords.txt"] {
        assert_eq!(w.write(secret, "x"), Err(WsError::Sensitive), "{secret}");
    }
    w.write("src/a.py", "print(1)").unwrap();
    assert_eq!(w.read("src/a.py", 100).unwrap(), "print(1)");
}

#[cfg(unix)]
#[test]
fn symlink_out_of_workspace_is_rejected() {
    let (d, w) = ws();
    let outside = tempfile::tempdir().unwrap();
    std::os::unix::fs::symlink(outside.path(), d.path().join("link")).unwrap();
    assert_eq!(w.write("link/x.txt", "hi"), Err(WsError::Escape));
    assert_eq!(w.read("link", 10), Err(WsError::Escape));
}

#[test]
fn replace_needs_exactly_one_match_and_bounds_hold() {
    let (_d, w) = ws();
    w.write("f.txt", "aXbXc").unwrap();
    assert_eq!(w.replace("f.txt", "X", "-"), Err(WsError::NotUnique(2)));
    assert_eq!(w.replace("f.txt", "Q", "-"), Err(WsError::NotUnique(0)));
    w.replace("f.txt", "aX", "A").unwrap();
    assert_eq!(w.read("f.txt", 100).unwrap(), "AbXc");
    assert_eq!(w.read("f.txt", 2), Err(WsError::TooLarge));
    assert_eq!(
        w.write("big", &"x".repeat(1_000_001)),
        Err(WsError::TooLarge)
    );
    w.delete("f.txt").unwrap();
    assert_eq!(w.read("f.txt", 5), Err(WsError::NotFound));
    assert_eq!(w.delete("."), Err(WsError::Escape));
}

#[test]
fn snapshot_detects_external_change_and_skips_secrets() {
    let (d, w) = ws();
    w.write("a.txt", "1").unwrap();
    std::fs::write(d.path().join(".env"), "SECRET").unwrap();
    let before = w.snapshot().unwrap();
    assert!(before.contains_key("a.txt") && !before.contains_key(".env"));
    w.write("b.txt", "2").unwrap();
    w.write("a.txt", "changed").unwrap();
    let after = w.snapshot().unwrap();
    assert_eq!(changed(&before, &after), ["a.txt", "b.txt"]);
    assert_ne!(fingerprint(&before), fingerprint(&after));
}

fn step(id: &str, deps: &[&str], ev: &str) -> Step {
    Step {
        id: id.into(),
        deps: deps.iter().map(|s| s.to_string()).collect(),
        evidence: ev.into(),
    }
}

#[test]
fn plan_validation() {
    let mut m = Mission::new("f0");
    assert_eq!(m.accept_plan(vec![]), Err(GateError::EmptyPlan));
    assert_eq!(
        m.accept_plan(vec![step("a", &[], "x"), step("a", &[], "x")]),
        Err(GateError::DuplicateStep("a".into()))
    );
    assert_eq!(
        m.accept_plan(vec![step("a", &["z"], "x")]),
        Err(GateError::UnknownDependency("z".into()))
    );
    assert_eq!(
        m.accept_plan(vec![step("a", &["b"], "x"), step("b", &["a"], "x")]),
        Err(GateError::Cycle)
    );
    assert!(!m.plan_accepted());
}

#[test]
fn write_needs_plan_and_prior_read() {
    let mut m = Mission::new("f0");
    assert_eq!(m.may_write("a.py", false), Err(GateError::NoPlan));
    m.accept_plan(vec![step("s", &[], "ok")]).unwrap();
    assert_eq!(
        m.may_write("a.py", true),
        Err(GateError::NotRead("a.py".into()))
    );
    assert!(m.may_write("new.py", false).is_ok());
    m.note_read("a.py");
    assert!(m.may_write("a.py", true).is_ok());
}

#[test]
fn steps_need_dependencies_and_real_evidence() {
    let mut m = Mission::new("f0");
    m.accept_plan(vec![
        step("one", &[], "PASSED"),
        step("two", &["one"], "DONE"),
    ])
    .unwrap();
    assert_eq!(
        m.complete_step("two", "DONE"),
        Err(GateError::DependencyNotDone("one".into()))
    );
    assert_eq!(
        m.complete_step("one", "all green"),
        Err(GateError::EvidenceMissing)
    );
    m.complete_step("one", "3 PASSED").unwrap();
    m.complete_step("two", "DONE").unwrap();
    assert_eq!(m.complete_step("zzz", "x"), Err(GateError::UnknownStep));
}

#[test]
fn finish_gate_requires_plan_checks_and_current_review() {
    let mut m = Mission::new("f0");
    assert!(m.can_finish("f0").is_ok()); // clean workspace
    assert_eq!(m.can_finish("f1"), Err(GateError::WorkspaceDirty("plan")));
    m.accept_plan(vec![step("s", &[], "ok")]).unwrap();
    assert_eq!(m.can_finish("f1"), Err(GateError::WorkspaceDirty("steps")));
    m.complete_step("s", "ok").unwrap();
    assert_eq!(m.can_finish("f1"), Err(GateError::WorkspaceDirty("checks")));
    m.record_checks(true);
    assert_eq!(m.can_finish("f1"), Err(GateError::WorkspaceDirty("review")));
    m.record_review("f1");
    assert!(m.can_finish("f1").is_ok());
    // the diff changed after review → review is stale
    assert_eq!(m.can_finish("f2"), Err(GateError::WorkspaceDirty("review")));
}

#[test]
fn external_mutation_and_resume_invalidate_gates() {
    let mut m = Mission::new("f0");
    m.accept_plan(vec![step("s", &[], "ok")]).unwrap();
    m.complete_step("s", "ok").unwrap();
    m.record_checks(true);
    m.record_review("f1");
    m.invalidate_after_external_mutation();
    assert!(!m.plan_accepted());
    assert_eq!(m.can_finish("f1"), Err(GateError::WorkspaceDirty("plan")));
    // resume with no drift keeps the plan but forces checks/review again
    let mut r = Mission::new("f0");
    r.accept_plan(vec![step("s", &[], "ok")]).unwrap();
    r.complete_step("s", "ok").unwrap();
    r.record_checks(true);
    r.record_review("f1");
    r.resume("f0");
    assert!(r.plan_accepted());
    assert_eq!(r.can_finish("f1"), Err(GateError::WorkspaceDirty("checks")));
    r.resume("f9"); // drift
    assert!(!r.plan_accepted());
}

fn argv(a: &[&str]) -> Vec<String> {
    a.iter().map(|s| s.to_string()).collect()
}

#[test]
fn command_grammar_is_an_allowlist() {
    assert!(parse_run(&argv(&["python", "-m", "pytest", "tests/test_a.py"])).is_ok());
    assert_eq!(
        parse_run(&argv(&["python3", "-m", "unittest"]))
            .unwrap()
            .program,
        "python"
    );
    assert!(parse_run(&argv(&["cargo", "test", "-p", "kira-kode"])).is_ok());
    assert_eq!(parse_run(&[]), Err(CommandError::Empty));
    for bad in [
        &["python", "-c", "import os"][..],
        &["python", "-m", "http.server"],
        &["bash", "-c", "ls"],
        &["cargo", "install", "x"],
        &["powershell", "ls"],
    ] {
        assert_eq!(
            parse_run(&argv(bad)),
            Err(CommandError::NotAllowed),
            "{bad:?}"
        );
    }
    assert!(matches!(
        parse_run(&argv(&["python", "-m", "pytest", "../x"])),
        Err(CommandError::UnsafeArgument(_))
    ));
    assert!(matches!(
        parse_run(&argv(&["python", "-m", "pytest", "/etc"])),
        Err(CommandError::UnsafeArgument(_))
    ));
}

#[cfg(unix)]
mod proc {
    use super::*;
    fn sh(script: &str, timeout_ms: u64, cap: usize, cancel: &AtomicBool) -> Output {
        run(
            "sh",
            &argv(&["-c", script]),
            std::path::Path::new("/tmp"),
            Duration::from_millis(timeout_ms),
            cap,
            cancel,
        )
    }

    #[test]
    fn captures_output_and_exit_code() {
        let o = sh(
            "echo hi; echo err 1>&2; exit 3",
            5000,
            1000,
            &AtomicBool::new(false),
        );
        assert_eq!(o.exit, Exit::Code(3));
        assert!(o.tail.contains("hi") && o.tail.contains("err"));
    }

    #[test]
    fn output_is_bounded_to_a_tail() {
        let o = sh(
            "yes abcdefghij | head -c 100000",
            5000,
            100,
            &AtomicBool::new(false),
        );
        assert!(o.truncated && o.tail.len() <= 100);
    }

    #[test]
    fn timeout_kills_the_whole_tree() {
        let t = std::time::Instant::now();
        let o = sh(
            "sleep 30 & sleep 30; wait",
            200,
            100,
            &AtomicBool::new(false),
        );
        assert_eq!(o.exit, Exit::Timeout);
        assert!(t.elapsed() < Duration::from_secs(5));
    }

    #[test]
    fn cancel_stops_the_process() {
        let c = std::sync::Arc::new(AtomicBool::new(false));
        let c2 = c.clone();
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(100));
            c2.store(true, std::sync::atomic::Ordering::SeqCst);
        });
        assert_eq!(sh("sleep 30", 20_000, 100, &c).exit, Exit::Cancelled);
    }

    #[test]
    fn environment_is_scrubbed() {
        std::env::set_var("KIRA_SECRET_TOKEN", "leak");
        let o = sh(
            "echo \"[$KIRA_SECRET_TOKEN]\"",
            5000,
            100,
            &AtomicBool::new(false),
        );
        assert!(o.tail.contains("[]"));
    }

    #[test]
    fn missing_program_reports_spawn_failure() {
        let o = run(
            "definitely-not-a-program",
            &[],
            std::path::Path::new("/tmp"),
            Duration::from_secs(1),
            10,
            &AtomicBool::new(false),
        );
        assert!(matches!(o.exit, Exit::SpawnFailed(_)));
    }
}
