use kira_host::bootstrap::{Host, HostConfig};
use kira_host::kode::{KodeOutcome, KodeShutdownReport, KodeTask};
use std::io::{Read, Write};
use std::net::TcpListener;
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// Fake Ollama: answers each request with the next scripted reply (NDJSON stream).
fn scripted(replies: Vec<&'static str>) -> String {
    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}", l.local_addr().unwrap());
    let q = Arc::new(Mutex::new(replies.into_iter().collect::<std::collections::VecDeque<_>>()));
    std::thread::spawn(move || {
        for mut c in l.incoming().flatten() {
            c.set_read_timeout(Some(Duration::from_secs(5))).ok();
            // Read the request headers before consuming the next scripted reply; a single
            // short-timeout read can fire before the client has sent bytes under heavy load.
            let mut request = Vec::new();
            let mut buf = [0u8; 4096];
            while !request.windows(4).any(|w| w == b"\r\n\r\n") && request.len() < 64 * 1024 {
                match c.read(&mut buf) {
                    Ok(0) | Err(_) => break,
                    Ok(n) => request.extend_from_slice(&buf[..n]),
                }
            }
            if !request.windows(4).any(|w| w == b"\r\n\r\n") {
                continue;
            }
            let text = q.lock().unwrap().pop_front().unwrap_or("done");
            let body = format!(
                "{}\n",
                serde_json::json!({"message":{"content":text},"done":true})
            );
            let _ = c.write_all(format!("HTTP/1.1 200 OK\r\nConnection: close\r\n\r\n{body}").as_bytes());
        }
    });
    url
}

fn task(dir: &std::path::Path) -> KodeTask {
    KodeTask {
        run_id: "k1".into(),
        character: "kira".into(),
        session: "s1".into(),
        workspace: dir.to_path_buf(),
        task: "create hello.py and check it".into(),
        cancel: Arc::new(AtomicBool::new(false)),
    }
}

/// Minimal dependency-free Cargo package so `kode.run cargo check` succeeds offline.
fn seed_cargo_project(ws: &std::path::Path) {
    std::fs::create_dir_all(ws.join("src")).unwrap();
    std::fs::write(
        ws.join("Cargo.toml"),
        "[package]\nname = \"kode_fixture\"\nversion = \"0.1.0\"\nedition = \"2021\"\n",
    )
    .unwrap();
    std::fs::write(ws.join("src").join("lib.rs"), "pub fn answer() -> u8 { 42 }\n").unwrap();
}

#[test]
fn kode_task_writes_a_file_asks_approval_for_the_check_and_completes() {
    let data = tempfile::tempdir().unwrap();
    let ws = tempfile::tempdir().unwrap();
    seed_cargo_project(ws.path());
    let mut cfg = HostConfig::new(data.path().to_path_buf());
    cfg.ollama_url = scripted(vec![
        r#"<kira_tool>{"tool":"kode.write","args":{"path":"hello.txt","content":"hello\n"}}</kira_tool>"#,
        r#"<kira_tool>{"tool":"kode.run","args":{"command":"cargo check"}}</kira_tool>"#,
        "Created hello.txt and checked it.",
    ]);
    let (h, mut rt) = Host::start(cfg).unwrap();
    let mut asked = Vec::new();
    let out = h.kode().run(&task(ws.path()), &mut |s| {
        asked.push(s.to_owned());
        true
    });
    assert_eq!(
        out,
        KodeOutcome::Completed("Created hello.txt and checked it.".into()),
        "{asked:?}"
    );
    assert_eq!(asked.len(), 1, "only kode.run is elevated: {asked:?}");
    assert!(
        asked[0].contains("kode.run") && asked[0].contains("cargo check"),
        "{asked:?}"
    );
    assert_eq!(
        std::fs::read_to_string(ws.path().join("hello.txt")).unwrap(),
        "hello\n"
    );
    assert!(
        ws.path().join("Cargo.lock").exists(),
        "the approved cargo check must have executed in the workspace"
    );
    h.close();
    rt.shutdown();
}

#[test]
fn declining_the_approval_stops_the_task_without_running_anything() {
    let data = tempfile::tempdir().unwrap();
    let ws = tempfile::tempdir().unwrap();
    seed_cargo_project(ws.path());
    let mut cfg = HostConfig::new(data.path().to_path_buf());
    cfg.ollama_url = scripted(vec![
        r#"<kira_tool>{"tool":"kode.run","args":{"command":"cargo check"}}</kira_tool>"#,
        "ok, stopping",
    ]);
    let (h, mut rt) = Host::start(cfg).unwrap();
    let mut asked = Vec::new();
    let out = h.kode().run(&task(ws.path()), &mut |s| {
        asked.push(s.to_owned());
        false
    });
    assert_eq!(out, KodeOutcome::Completed("ok, stopping".into()), "{out:?}");
    assert_eq!(asked.len(), 1, "{asked:?}");
    assert!(
        !ws.path().join("Cargo.lock").exists() && !ws.path().join("target").exists(),
        "a declined elevated command must not execute"
    );
    h.close();
    rt.shutdown();
}

fn call(h: &Host, cmd: &str, payload: serde_json::Value) -> serde_json::Value {
    serde_json::from_str(&h.handle(
        &serde_json::json!({"protocol_version":1,"request_id":"q","command":cmd,"payload":payload}).to_string(),
    ))
    .unwrap()
}

#[test]
fn coding_start_streams_events_waits_for_owner_approval_and_stop_cancels() {
    let data = tempfile::tempdir().unwrap();
    let ws = tempfile::tempdir().unwrap();
    let mut cfg = HostConfig::new(data.path().to_path_buf());
    cfg.ollama_url = scripted(vec![
        r#"<kira_tool>{"tool":"kode.run","args":{"command":"cargo check"}}</kira_tool>"#,
        "stopped by owner",
    ]);
    let (h, mut rt) = Host::start(cfg).unwrap();
    let sid = call(&h, "session.create", serde_json::json!({"character_id":"kira"}))["payload"]["session_id"]
        .as_str().unwrap().to_string();
    let bad = call(&h, "coding.start", serde_json::json!({"session_id":"nope","character_id":"kira","workspace":ws.path(),"task":"t"}));
    assert_eq!(bad["ok"], false);
    // an unregistered folder is refused; only owner-registered projects are workable
    let unregistered = call(&h, "coding.start", serde_json::json!({"session_id":sid,"character_id":"kira","workspace":ws.path(),"task":"check x"}));
    assert_eq!(unregistered["ok"], false, "{unregistered}");
    let added: serde_json::Value = serde_json::from_str(&h.handle(
        &serde_json::json!({"protocol_version":1,"request_id":"p","command":"project.add","character_id":"kira","payload":{"path":ws.path()}}).to_string(),
    ))
    .unwrap();
    assert_eq!(added["ok"], true, "{added}");
    let started = call(&h, "coding.start", serde_json::json!({"session_id":sid,"character_id":"kira","workspace":ws.path(),"task":"check x"}));
    assert_eq!(started["ok"], true, "{started}");
    let run_id = started["payload"]["run_id"].as_str().unwrap().to_string();
    let seen = wait_for_event(&h, Duration::from_secs(8), |events| events.contains("\"approval\""));
    assert!(seen.contains("chat.code_output") && seen.contains("\"approval\""), "{seen}");
    // a foreign run id is refused; the owner declines
    assert_eq!(call(&h, "coding.approve", serde_json::json!({"session_id":sid,"character_id":"kira","run_id":"zzz","approved":true}))["ok"], false);
    let r = call(&h, "coding.approve", serde_json::json!({"session_id":sid,"character_id":"kira","run_id":run_id,"approved":false}));
    assert_eq!(r["payload"]["result"], true, "{r}");
    let end = wait_for_event(&h, Duration::from_secs(8), |events| {
        events.contains("declined") || events.contains("\"done\"")
    });
    assert!(end.contains("declined") || end.contains("\"done\""), "{end}");
    h.close();
    rt.shutdown();
}

#[test]
fn coding_approve_runs_the_elevated_command_and_streams_done() {
    let data = tempfile::tempdir().unwrap();
    let ws = tempfile::tempdir().unwrap();
    seed_cargo_project(ws.path());
    let mut cfg = HostConfig::new(data.path().to_path_buf());
    cfg.ollama_url = scripted(vec![
        r#"<kira_tool>{"tool":"kode.run","args":{"command":"cargo check"}}</kira_tool>"#,
        "checked successfully",
    ]);
    let (h, mut rt) = Host::start(cfg).unwrap();
    let sid = call(&h, "session.create", serde_json::json!({"character_id":"kira"}))["payload"]["session_id"]
        .as_str().unwrap().to_string();
    add_project(&h, ws.path());
    let started = call(&h, "coding.start", serde_json::json!({"session_id":sid,"character_id":"kira","workspace":ws.path(),"task":"check"}));
    assert_eq!(started["ok"], true, "{started}");
    let run_id = started["payload"]["run_id"].as_str().unwrap().to_string();
    let pending = wait_for_approvals(&h, 1);
    assert!(pending.contains("kode.run") && pending.contains("cargo check"), "{pending}");

    let r = call(&h, "coding.approve", serde_json::json!({"session_id":sid,"character_id":"kira","run_id":run_id,"approved":true}));
    assert_eq!(r["payload"]["result"], true, "{r}");
    let end = wait_for_event(&h, Duration::from_secs(15), |events| {
        events.contains("\"done\"") || events.contains("\"failed\"")
    });
    assert!(end.contains("\"done\""), "{end}");
    assert!(end.contains("checked successfully"), "{end}");
    assert!(
        ws.path().join("Cargo.lock").exists(),
        "the approved command must execute in the workspace"
    );
    h.close();
    rt.shutdown();
}

/// Blocks on the Host event condvar until `done` matches or `timeout` elapses.
fn wait_for_event(h: &Host, timeout: Duration, mut done: impl FnMut(&str) -> bool) -> String {
    let deadline = Instant::now() + timeout;
    let mut seen = String::new();
    loop {
        let remaining = deadline.saturating_duration_since(Instant::now());
        if remaining.is_zero() {
            return seen;
        }
        let chunk = h.drain_events_wait("t", remaining.min(Duration::from_millis(250)));
        if !chunk.is_empty() {
            seen.push_str(&chunk.join("\n"));
            seen.push('\n');
        }
        if done(&seen) || Instant::now() >= deadline {
            return seen;
        }
    }
}

/// Minimal availability probe for the optional long-process cancellation test.
fn python() -> Option<&'static str> {
    ["python3", "python"].into_iter().find(|c| {
        std::process::Command::new(c)
            .arg("--version")
            .output()
            .map(|o| o.status.success())
            .unwrap_or(false)
    })
}

fn wait_until(timeout: Duration, mut condition: impl FnMut() -> bool) -> bool {
    let deadline = Instant::now() + timeout;
    while Instant::now() < deadline {
        if condition() {
            return true;
        }
        std::thread::yield_now();
    }
    condition()
}

fn add_project(h: &Host, ws: &std::path::Path) {
    let added: serde_json::Value = serde_json::from_str(&h.handle(
        &serde_json::json!({"protocol_version":1,"request_id":"p","command":"project.add","character_id":"kira","payload":{"path":ws}}).to_string(),
    ))
    .unwrap();
    assert_eq!(added["ok"], true, "{added}");
}

fn wait_for_approvals(h: &Host, count: usize) -> String {
    let seen = wait_for_event(h, Duration::from_secs(8), |events| {
        events.matches("\"approval\"").count() >= count
    });
    assert!(
        seen.matches("\"approval\"").count() >= count,
        "expected {count} approval events, saw: {seen}"
    );
    seen
}

#[test]
fn host_shutdown_wakes_pending_kode_approval_and_clears_registry() {
    let data = tempfile::tempdir().unwrap();
    let ws = tempfile::tempdir().unwrap();
    let mut cfg = HostConfig::new(data.path().to_path_buf());
    cfg.ollama_url = scripted(vec![
        r#"<kira_tool>{"tool":"kode.run","args":{"command":"cargo check"}}</kira_tool>"#,
        "done",
    ]);
    let (h, mut rt) = Host::start(cfg).unwrap();
    let sid = call(&h, "session.create", serde_json::json!({"character_id":"kira"}))["payload"]["session_id"]
        .as_str().unwrap().to_string();
    add_project(&h, ws.path());
    let started = call(&h, "coding.start", serde_json::json!({"session_id":sid,"character_id":"kira","workspace":ws.path(),"task":"check x"}));
    assert_eq!(started["ok"], true, "{started}");
    wait_for_approvals(&h, 1);
    assert_eq!(h.kode().active_runs(), 1);

    let began = Instant::now();
    h.close();
    assert!(
        began.elapsed() < Duration::from_secs(3),
        "shutdown should wake the pending approval promptly: {:?}",
        began.elapsed()
    );
    assert_eq!(h.kode().active_runs(), 0);
    assert!(h.kode().is_shutting_down());
    assert_eq!(
        h.kode().last_shutdown_report(),
        Some(KodeShutdownReport { cancelled: 1, remaining: 0 })
    );
    let after = call(&h, "coding.start", serde_json::json!({"session_id":sid,"character_id":"kira","workspace":ws.path(),"task":"again"}));
    assert_eq!(after["ok"], false, "{after}");
    rt.shutdown();
}

#[test]
fn host_shutdown_terminates_a_long_kode_process_before_it_can_write() {
    // The production Python runtime is gone; this integration fixture still uses a tiny
    // Python child because `kode.run` only accepts python/cargo commands. Skip cleanly on
    // machines without Python — approval and cancellation coverage lives in the other tests.
    if python().is_none() {
        return;
    }
    let data = tempfile::tempdir().unwrap();
    let ws = tempfile::tempdir().unwrap();
    std::fs::write(
        ws.path().join("slow_test.py"),
        "import time, unittest\nfrom pathlib import Path\n\nclass Slow(unittest.TestCase):\n    def test_slow(self):\n        Path('started.flag').write_text('started', encoding='utf-8')\n        time.sleep(30)\n        Path('after_shutdown.txt').write_text('late', encoding='utf-8')\n",
    )
    .unwrap();
    let mut cfg = HostConfig::new(data.path().to_path_buf());
    cfg.ollama_url = scripted(vec![
        r#"<kira_tool>{"tool":"kode.run","args":{"command":"python -m unittest slow_test"}}</kira_tool>"#,
        "done",
    ]);
    let (h, mut rt) = Host::start(cfg).unwrap();
    let sid = call(&h, "session.create", serde_json::json!({"character_id":"kira"}))["payload"]["session_id"]
        .as_str().unwrap().to_string();
    add_project(&h, ws.path());
    let started = call(&h, "coding.start", serde_json::json!({"session_id":sid,"character_id":"kira","workspace":ws.path(),"task":"run slow test"}));
    assert_eq!(started["ok"], true, "{started}");
    wait_for_approvals(&h, 1);
    let run_id = started["payload"]["run_id"].as_str().unwrap().to_string();
    let approved = call(&h, "coding.approve", serde_json::json!({"session_id":sid,"character_id":"kira","run_id":run_id,"approved":true}));
    assert_eq!(approved["ok"], true, "{approved}");
    assert!(
        wait_until(Duration::from_secs(10), || ws.path().join("started.flag").exists()),
        "long-running kode process never started"
    );

    let began = Instant::now();
    h.close();
    let elapsed = began.elapsed();
    assert_eq!(
        h.kode().last_shutdown_report(),
        Some(KodeShutdownReport { cancelled: 1, remaining: 0 }),
        "cancelled kode process was not drained within the grace deadline"
    );
    assert!(
        elapsed < Duration::from_secs(4),
        "shutdown waited too long for the kode process: {elapsed:?}"
    );
    assert_eq!(h.kode().active_runs(), 0);
    // Negative window: the fake test sleeps 30 s before writing, so any short settle period
    // proves the process is not still owned by Kira; the Job/shutdown report above is the
    // authoritative drain check.
    std::thread::sleep(Duration::from_millis(100));
    assert!(
        !ws.path().join("after_shutdown.txt").exists(),
        "kode process kept running and wrote after shutdown"
    );
    rt.shutdown();
}

#[test]
fn session_close_cancels_its_kode_run() {
    let data = tempfile::tempdir().unwrap();
    let ws = tempfile::tempdir().unwrap();
    let mut cfg = HostConfig::new(data.path().to_path_buf());
    cfg.ollama_url = scripted(vec![
        r#"<kira_tool>{"tool":"kode.run","args":{"command":"cargo check"}}</kira_tool>"#,
        "done",
    ]);
    let (h, mut rt) = Host::start(cfg).unwrap();
    let sid = call(&h, "session.create", serde_json::json!({"character_id":"kira"}))["payload"]["session_id"]
        .as_str().unwrap().to_string();
    add_project(&h, ws.path());
    let started = call(&h, "coding.start", serde_json::json!({"session_id":sid,"character_id":"kira","workspace":ws.path(),"task":"check"}));
    assert_eq!(started["ok"], true, "{started}");
    wait_for_approvals(&h, 1);
    assert_eq!(h.kode().active_runs(), 1);

    let closed = call(&h, "session.close", serde_json::json!({"session_id":sid,"character_id":"kira"}));
    assert_eq!(closed["ok"], true, "{closed}");
    assert_eq!(closed["payload"]["cancelled_runs"], 1, "{closed}");
    let cancelled = wait_for_event(&h, Duration::from_secs(3), |events| {
        events.contains("\"cancelled\"")
    });
    assert!(cancelled.contains("\"cancelled\""), "{cancelled}");
    assert!(
        wait_until(Duration::from_secs(3), || h.kode().active_runs() == 0),
        "closing the session did not drain its kode run"
    );

    h.close();
    assert_eq!(
        h.kode().last_shutdown_report(),
        Some(KodeShutdownReport { cancelled: 0, remaining: 0 })
    );
    rt.shutdown();
}
