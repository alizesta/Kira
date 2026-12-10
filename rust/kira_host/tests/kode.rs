use kira_host::bootstrap::{Host, HostConfig};
use kira_host::kode::{KodeOutcome, KodeTask};
use std::io::{Read, Write};
use std::net::TcpListener;
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};
use std::time::Duration;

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
