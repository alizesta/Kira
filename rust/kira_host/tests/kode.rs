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
            c.set_read_timeout(Some(Duration::from_millis(200))).ok();
            let mut b = [0u8; 16384];
            let _ = c.read(&mut b);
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

#[test]
fn kode_task_writes_a_file_asks_approval_for_the_check_and_completes() {
    let data = tempfile::tempdir().unwrap();
    let ws = tempfile::tempdir().unwrap();
    let mut cfg = HostConfig::new(data.path().to_path_buf());
    cfg.ollama_url = scripted(vec![
        r#"<kira_tool>{"tool":"kode.write","args":{"path":"hello.py","content":"print(1)\n"}}</kira_tool>"#,
        r#"<kira_tool>{"tool":"kode.run","args":{"command":"python -m py_compile hello.py"}}</kira_tool>"#,
        "Created hello.py and it compiles.",
    ]);
    let (h, mut rt) = Host::start(cfg).unwrap();
    let mut asked = Vec::new();
    let out = h.kode().run(&task(ws.path()), &mut |s| {
        asked.push(s.to_owned());
        true
    });
    assert_eq!(out, KodeOutcome::Completed("Created hello.py and it compiles.".into()), "{asked:?}");
    assert_eq!(asked.len(), 1);
    assert!(asked[0].contains("kode.run"));
    assert_eq!(std::fs::read_to_string(ws.path().join("hello.py")).unwrap(), "print(1)\n");
    h.close();
    rt.shutdown();
}

#[test]
fn declining_the_approval_stops_the_task_without_running_anything() {
    let data = tempfile::tempdir().unwrap();
    let ws = tempfile::tempdir().unwrap();
    let mut cfg = HostConfig::new(data.path().to_path_buf());
    cfg.ollama_url = scripted(vec![
        r#"<kira_tool>{"tool":"kode.run","args":{"command":"python -m py_compile x.py"}}</kira_tool>"#,
        "ok, stopping",
    ]);
    let (h, mut rt) = Host::start(cfg).unwrap();
    let out = h.kode().run(&task(ws.path()), &mut |_| false);
    assert!(matches!(out, KodeOutcome::Declined | KodeOutcome::Completed(_)), "{out:?}");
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
        r#"<kira_tool>{"tool":"kode.run","args":{"command":"python -m py_compile x.py"}}</kira_tool>"#,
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
    // wait for the approval event
    let mut seen = String::new();
    for _ in 0..100 {
        seen.push_str(&h.drain_events("t").join("\n"));
        if seen.contains("\"approval\"") { break; }
        std::thread::sleep(Duration::from_millis(50));
    }
    assert!(seen.contains("chat.code_output") && seen.contains("\"approval\""), "{seen}");
    // a foreign run id is refused; the owner declines
    assert_eq!(call(&h, "coding.approve", serde_json::json!({"session_id":sid,"character_id":"kira","run_id":"zzz","approved":true}))["ok"], false);
    let r = call(&h, "coding.approve", serde_json::json!({"session_id":sid,"character_id":"kira","run_id":run_id,"approved":false}));
    assert_eq!(r["payload"]["result"], true, "{r}");
    let mut end = String::new();
    for _ in 0..100 {
        end.push_str(&h.drain_events("t").join("\n"));
        if end.contains("declined") || end.contains("\"done\"") { break; }
        std::thread::sleep(Duration::from_millis(50));
    }
    assert!(end.contains("declined") || end.contains("\"done\""), "{end}");
    h.close();
    rt.shutdown();
}

fn wait_until(timeout: Duration, mut condition: impl FnMut() -> bool) -> bool {
    let deadline = Instant::now() + timeout;
    while Instant::now() < deadline {
        if condition() {
            return true;
        }
        std::thread::sleep(Duration::from_millis(20));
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
    let mut seen = String::new();
    let found = wait_until(Duration::from_secs(8), || {
        seen.push_str(&h.drain_events("t").join("\n"));
        seen.matches("\"approval\"").count() >= count
    });
    assert!(found, "expected {count} approval events, saw: {seen}");
    seen
}

#[test]
fn host_shutdown_wakes_pending_kode_approval_and_clears_registry() {
    let data = tempfile::tempdir().unwrap();
    let ws = tempfile::tempdir().unwrap();
    let mut cfg = HostConfig::new(data.path().to_path_buf());
    cfg.ollama_url = scripted(vec![
        r#"<kira_tool>{"tool":"kode.run","args":{"command":"python -m py_compile x.py"}}</kira_tool>"#,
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
    std::thread::sleep(Duration::from_millis(500));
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
        r#"<kira_tool>{"tool":"kode.run","args":{"command":"python -m py_compile a.py"}}</kira_tool>"#,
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
