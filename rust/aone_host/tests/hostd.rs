//! Headless proof: the real `aone-hostd` binary runs the Core without Tauri/WebView (OPT-008).
use serde_json::{json, Value};
use std::io::{BufRead, BufReader, Write};
use std::process::{Command, Stdio};
use std::sync::mpsc;
use std::time::{Duration, Instant};

struct Hostd {
    child: std::process::Child,
    stdin: Option<std::process::ChildStdin>,
    lines: mpsc::Receiver<Value>,
    seen: Vec<Value>,
}

impl Hostd {
    fn start(dir: &std::path::Path) -> Self {
        let mut child = Command::new(env!("CARGO_BIN_EXE_aone-hostd"))
            .arg(dir)
            .env("AONE_NETWORK_POLICY", "offline")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .expect("aone-hostd starts");
        let stdin = child.stdin.take();
        let stdout = child.stdout.take().unwrap();
        let (tx, lines) = mpsc::channel();
        std::thread::spawn(move || {
            for line in BufReader::new(stdout).lines().map_while(Result::ok) {
                if let Ok(v) = serde_json::from_str::<Value>(&line) {
                    if tx.send(v).is_err() {
                        break;
                    }
                }
            }
        });
        Self { child, stdin, lines, seen: Vec::new() }
    }

    fn send(&mut self, id: &str, command: &str, payload: Value) -> Value {
        let line = json!({"protocol_version": 1, "request_id": id, "command": command, "payload": payload});
        let stdin = self.stdin.as_mut().unwrap();
        writeln!(stdin, "{line}").unwrap();
        stdin.flush().unwrap();
        self.wait(|v| v["request_id"] == id && v.get("ok").is_some())
    }

    fn wait(&mut self, matches: impl Fn(&Value) -> bool) -> Value {
        if let Some(i) = self.seen.iter().position(&matches) {
            return self.seen.remove(i);
        }
        let deadline = Instant::now() + Duration::from_secs(20);
        while Instant::now() < deadline {
            if let Ok(v) = self.lines.recv_timeout(Duration::from_millis(100)) {
                if matches(&v) {
                    return v;
                }
                self.seen.push(v);
            }
        }
        panic!("timed out waiting for a host line; saw {} other lines", self.seen.len());
    }

    fn shutdown(mut self) -> std::process::ExitStatus {
        drop(self.stdin.take());
        let deadline = Instant::now() + Duration::from_secs(20);
        loop {
            if let Some(status) = self.child.try_wait().unwrap() {
                return status;
            }
            assert!(Instant::now() < deadline, "aone-hostd did not exit after stdin closed");
            // Std has no timed child wait; bounded poll of the child process after stdin closes.
            std::thread::sleep(Duration::from_millis(20));
        }
    }
}

fn terminal(v: &Value) -> bool {
    matches!(
        v["event_type"].as_str().or_else(|| v["type"].as_str()),
        Some("request_completed" | "request_failed" | "request_cancelled")
    )
}

#[test]
fn hostd_runs_a_chat_turn_persists_cancels_and_shuts_down_without_tauri() {
    let dir = tempfile::tempdir().unwrap();
    let mut host = Hostd::start(dir.path());

    let characters = host.send("c1", "character.list", json!({}));
    assert_eq!(characters["ok"], true, "{characters}");
    let session = host.send("s1", "session.create", json!({"character_id": "kira"}));
    let sid = session["payload"]["session_id"].as_str().expect("session id").to_owned();
    let active = host.send(
        "s2",
        "session.activate",
        json!({"session_id": sid, "character_id": "kira", "conversation_id": "c1"}),
    );
    assert_eq!(active["ok"], true, "{active}");

    // A turn is accepted; with no provider it ends in exactly one typed terminal, never a hang.
    let submitted = host.send(
        "t1",
        "chat.submit_message",
        json!({"session_id": sid, "character_id": "kira", "text": "hello headless"}),
    );
    assert_eq!(submitted["ok"], true, "{submitted}");
    let request_id = submitted["payload"]["request_id"].as_str().map(str::to_owned);
    let end = host.wait(terminal);
    assert!(terminal(&end), "{end}");

    // The user message was persisted by the Core.
    let messages = host.send("m1", "chat.get_messages", json!({"character_id": "kira", "conversation_id": "c1"}));
    assert_eq!(messages["ok"], true, "{messages}");
    assert!(messages.to_string().contains("hello headless"), "{messages}");

    // Cancelling a finished/unknown request is a typed answer, not a crash.
    let cancel = host.send(
        "x1",
        "chat.cancel_request",
        json!({"session_id": sid, "character_id": "kira", "request_id": request_id.unwrap_or_else(|| "none".into())}),
    );
    assert!(cancel.get("ok").is_some(), "{cancel}");

    let status = host.shutdown();
    assert!(status.success(), "clean shutdown expected, got {status}");
}
