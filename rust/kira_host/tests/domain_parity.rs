use kira_host::bootstrap::{Host, HostConfig};
use serde_json::{json, Value};
use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpListener;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

fn headless_host_config(data_dir: std::path::PathBuf) -> HostConfig {
    let mut config = HostConfig::new(data_dir);
    config.device_inventory_enabled = false;
    config
}

struct FakeGeminiServer {
    url: String,
    stop: Arc<AtomicBool>,
    worker: Option<JoinHandle<()>>,
}

impl Drop for FakeGeminiServer {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

fn fake_gemini_for_parity(
    delay: Duration,
    status: u16,
    response_text: &str,
) -> (
    FakeGeminiServer,
    kira_host::credential_vault::VaultHandle,
    Arc<(Mutex<bool>, Condvar)>,
) {
    let listener = TcpListener::bind("127.0.0.1:0").expect("fake Gemini listener");
    listener
        .set_nonblocking(true)
        .expect("nonblocking fake Gemini listener");
    let url = format!(
        "http://{}",
        listener.local_addr().expect("fake Gemini address")
    );
    let stop = Arc::new(AtomicBool::new(false));
    let worker_stop = Arc::clone(&stop);
    let request_received = Arc::new((Mutex::new(false), Condvar::new()));
    let server_received = Arc::clone(&request_received);
    let response_text = response_text.to_owned();
    let worker = std::thread::spawn(move || {
        while !worker_stop.load(Ordering::Acquire) {
            match listener.accept() {
                Ok((stream, _)) => {
                    let _ = stream.set_read_timeout(Some(Duration::from_secs(2)));
                    let _ = stream.set_write_timeout(Some(Duration::from_secs(2)));
                    let mut reader = BufReader::new(stream);
                    let mut line = String::new();
                    if reader.read_line(&mut line).is_err() {
                        continue;
                    }
                    let mut content_length = 0usize;
                    loop {
                        line.clear();
                        match reader.read_line(&mut line) {
                            Ok(0) | Err(_) => break,
                            Ok(_) if line == "\r\n" || line == "\n" => break,
                            Ok(_) => {
                                if let Some((name, value)) = line.split_once(':') {
                                    if name.eq_ignore_ascii_case("content-length") {
                                        content_length = value.trim().parse().unwrap_or(0);
                                    }
                                }
                            }
                        }
                    }
                    let mut request_body = vec![0u8; content_length.min(1_048_576)];
                    if reader.read_exact(&mut request_body).is_err() {
                        continue;
                    }
                    {
                        let (lock, ready) = &*server_received;
                        *lock.lock().unwrap_or_else(|poisoned| poisoned.into_inner()) = true;
                        ready.notify_all();
                    }
                    if !delay.is_zero() {
                        std::thread::sleep(delay);
                    }
                    let (content_type, body, reason) = if status == 200 {
                        let encoded_text = serde_json::to_string(&response_text)
                            .unwrap_or_else(|_| "\"\"".to_owned());
                        let body = format!(
                            "data: {{\"candidates\":[{{\"content\":{{\"parts\":[{{\"text\":{encoded_text}}}]}}}}]}}\n\n\
                             data: {{\"candidates\":[{{\"finishReason\":\"STOP\"}}]}}\n\n"
                        );
                        ("text/event-stream", body, "OK")
                    } else {
                        let message = serde_json::to_string(&response_text)
                            .unwrap_or_else(|_| "\"provider failure\"".to_owned());
                        let body =
                            format!("{{\"error\":{{\"code\":{status},\"message\":{message}}}}}");
                        ("application/json", body, "Service Unavailable")
                    };
                    let response = format!(
                        "HTTP/1.1 {status} {reason}\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                        body.len()
                    );
                    let _ = reader.get_mut().write_all(response.as_bytes());
                }
                Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                    std::thread::sleep(Duration::from_millis(5));
                }
                Err(_) => break,
            }
        }
    });

    let vault = kira_host::credential_vault::MemoryCredentialVault::new();
    let marker = kira_app::credentials::CredentialTarget::google_keyset_marker();
    let slot =
        kira_app::credentials::CredentialTarget::google_key_slot(1).expect("Google key slot");
    kira_app::credentials::CredentialVault::store(
        &vault,
        &marker,
        kira_app::credentials::SecretBytes::new(b"KIRA_GOOGLE_KEYSET_V1".to_vec())
            .expect("keyset marker secret"),
    )
    .expect("store Google keyset marker");
    kira_app::credentials::CredentialVault::store(
        &vault,
        &slot,
        kira_app::credentials::SecretBytes::new(b"fake-google-key".to_vec())
            .expect("Google key secret"),
    )
    .expect("store Google key slot");

    (
        FakeGeminiServer {
            url,
            stop,
            worker: Some(worker),
        },
        kira_host::credential_vault::VaultHandle(Arc::new(vault)),
        request_received,
    )
}
fn call(host: &Host, command: &str, payload: Value) -> Value {
    let request = json!({
        "protocol_version": 1,
        "request_id": format!("domain-parity-{command}"),
        "command": command,
        "payload": payload
    });
    serde_json::from_str(&host.handle(&request.to_string())).expect("Host returns a JSON response")
}

fn scoped_call(host: &Host, command: &str, envelope_character: &str, payload: Value) -> Value {
    let request = json!({
        "protocol_version": 1,
        "request_id": format!("domain-parity-{command}-{envelope_character}"),
        "command": command,
        "character_id": envelope_character,
        "payload": payload
    });
    serde_json::from_str(&host.handle(&request.to_string())).expect("Host returns a JSON response")
}

/// Blocks on the Host event condvar until `done` matches the accumulated parsed events.
fn wait_for_events<F>(host: &Host, timeout: Duration, mut done: F) -> Vec<Value>
where
    F: FnMut(&[Value]) -> bool,
{
    let deadline = Instant::now() + timeout;
    let mut events = Vec::new();
    loop {
        let remaining = deadline.saturating_duration_since(Instant::now());
        if remaining.is_zero() {
            return events;
        }
        let chunk =
            host.drain_events_wait("domain-parity", remaining.min(Duration::from_millis(250)));
        events.extend(
            chunk
                .iter()
                .filter_map(|line| serde_json::from_str::<Value>(line).ok()),
        );
        if done(&events) || Instant::now() >= deadline {
            return events;
        }
    }
}

fn wait_for_signal(signal: &(Mutex<bool>, Condvar), timeout: Duration) -> bool {
    let (lock, ready) = signal;
    let guard = lock.lock().unwrap_or_else(|p| p.into_inner());
    let (guard, _) = ready
        .wait_timeout_while(guard, timeout, |received| !*received)
        .unwrap_or_else(|p| p.into_inner());
    *guard
}

#[test]
fn host_memory_rejects_retired_characters_and_preserves_kira_memory() {
    let directory = tempfile::tempdir().expect("temporary host data directory");
    let config = headless_host_config(directory.path().to_path_buf());
    let (host, mut runtime) = Host::start(config).expect("Host starts");

    let added = call(
        &host,
        "memory.add_note",
        json!({"character_id": "kira", "text": "KIRA-PRIVATE-MEMORY"}),
    );
    assert_eq!(added["ok"], json!(true), "{added}");
    let note_id = added["payload"]["item_id"]
        .as_str()
        .expect("Kira memory item id")
        .to_owned();

    let listed = call(&host, "memory.list", json!({"character_id": "kira"}));
    assert_eq!(listed["ok"], json!(true), "{listed}");
    assert!(listed["payload"]["items"]
        .as_array()
        .expect("Kira memory")
        .iter()
        .any(|item| item["text"]
            .as_str()
            .is_some_and(|text| text.contains("KIRA-PRIVATE-MEMORY"))));

    for retired in ["ren", "mika"] {
        for (command, payload) in [
            ("memory.list", json!({"character_id": retired})),
            (
                "memory.add_note",
                json!({"character_id": retired, "text": "MUST-NOT-BE-WRITTEN"}),
            ),
            (
                "memory.delete_item",
                json!({"character_id": retired, "item_id": note_id}),
            ),
        ] {
            let response = call(&host, command, payload);
            assert_eq!(
                response["ok"],
                json!(false),
                "{retired} {command}: {response}"
            );
            assert_eq!(response["error"]["code"], json!("unknown_character"));
        }
    }

    let mismatch = scoped_call(
        &host,
        "memory.add_note",
        "kira",
        json!({"character_id": "ren", "text": "MUST-NOT-BE-WRITTEN"}),
    );
    assert_eq!(mismatch["ok"], json!(false), "{mismatch}");

    host.close();
    runtime.shutdown();

    let config = headless_host_config(directory.path().to_path_buf());
    let (restarted_host, mut restarted_runtime) =
        Host::start(config).expect("Host restarts from the same data directory");
    let recovered = call(
        &restarted_host,
        "memory.list",
        json!({"character_id": "kira"}),
    );
    assert_eq!(recovered["ok"], json!(true), "{recovered}");
    assert!(recovered["payload"]["items"]
        .as_array()
        .expect("recovered Kira memory")
        .iter()
        .any(|item| item["text"]
            .as_str()
            .is_some_and(|text| text.contains("KIRA-PRIVATE-MEMORY"))));
    for retired in ["ren", "mika"] {
        let rejected = call(
            &restarted_host,
            "memory.list",
            json!({"character_id": retired}),
        );
        assert_eq!(rejected["ok"], json!(false), "{rejected}");
        assert_eq!(rejected["error"]["code"], json!("unknown_character"));
    }
    restarted_host.close();
    restarted_runtime.shutdown();
}

#[test]
fn host_chat_history_rejects_retired_characters_and_persists_kira_conversations() {
    let directory = tempfile::tempdir().expect("temporary host data directory");
    let config = headless_host_config(directory.path().to_path_buf());
    let (host, mut runtime) = Host::start(config).expect("Host starts");

    let created = call(
        &host,
        "chat.create_conversation",
        json!({"character_id": "kira", "title": "Kira private conversation"}),
    );
    assert_eq!(created["ok"], json!(true), "{created}");
    let conversation_id = created["payload"]["conversation_id"]
        .as_str()
        .expect("conversation id")
        .to_owned();

    let listed = call(
        &host,
        "chat.list_conversations",
        json!({"character_id": "kira"}),
    );
    assert_eq!(listed["ok"], json!(true), "{listed}");
    assert!(listed["payload"]["conversations"]
        .as_array()
        .expect("Kira conversations")
        .iter()
        .any(|item| item["id"] == conversation_id));

    for retired in ["ren", "mika"] {
        for (command, payload) in [
            (
                "chat.create_conversation",
                json!({"character_id": retired, "title": "retired conversation"}),
            ),
            ("chat.list_conversations", json!({"character_id": retired})),
            (
                "chat.get_messages",
                json!({"character_id": retired, "conversation_id": conversation_id}),
            ),
            (
                "chat.update_conversation",
                json!({
                    "character_id": retired,
                    "conversation_id": conversation_id,
                    "title": "MUST-NOT-BE-CHANGED"
                }),
            ),
        ] {
            let response = call(&host, command, payload);
            assert_eq!(
                response["ok"],
                json!(false),
                "{retired} {command}: {response}"
            );
            assert_eq!(response["error"]["code"], json!("unknown_character"));
        }
        let session = call(&host, "session.create", json!({"character_id": retired}));
        assert_eq!(session["ok"], json!(false), "{retired} session: {session}");
    }

    let still_kira = call(
        &host,
        "chat.list_conversations",
        json!({"character_id": "kira"}),
    );
    assert!(still_kira["payload"]["conversations"]
        .as_array()
        .expect("Kira conversations")
        .iter()
        .any(|item| item["id"] == conversation_id && item["title"] == "Kira private conversation"));

    host.close();
    runtime.shutdown();

    let config = headless_host_config(directory.path().to_path_buf());
    let (restarted_host, mut restarted_runtime) =
        Host::start(config).expect("Host restarts from the same data directory");
    let recovered = call(
        &restarted_host,
        "chat.list_conversations",
        json!({"character_id": "kira"}),
    );
    assert_eq!(recovered["ok"], json!(true), "{recovered}");
    assert!(recovered["payload"]["conversations"]
        .as_array()
        .expect("recovered Kira conversations")
        .iter()
        .any(|item| item["id"] == conversation_id && item["title"] == "Kira private conversation"));
    for retired in ["ren", "mika"] {
        let rejected = call(
            &restarted_host,
            "chat.list_conversations",
            json!({"character_id": retired}),
        );
        assert_eq!(rejected["ok"], json!(false), "{rejected}");
        assert_eq!(rejected["error"]["code"], json!("unknown_character"));
    }
    restarted_host.close();
    restarted_runtime.shutdown();
}

#[test]
fn host_settings_reject_retired_character_scopes_and_persist_kira() {
    let directory = tempfile::tempdir().expect("temporary host data directory");
    let config = headless_host_config(directory.path().to_path_buf());
    let (host, mut runtime) = Host::start(config).expect("Host starts");

    let written = scoped_call(
        &host,
        "settings.set",
        "kira",
        json!({"character_id": "kira", "key": "character_notes", "value": "KIRA-PRIVATE-SETTING"}),
    );
    assert_eq!(written["ok"], json!(true), "{written}");

    let read = scoped_call(
        &host,
        "settings.get",
        "kira",
        json!({"keys": ["character_notes"]}),
    );
    assert_eq!(read["ok"], json!(true), "{read}");
    assert_eq!(
        read["payload"]["values"]["character_notes"],
        json!("KIRA-PRIVATE-SETTING")
    );

    let settings_events: Vec<Value> = host
        .drain_events("settings-kira-only")
        .iter()
        .filter_map(|line| serde_json::from_str(line).ok())
        .filter(|event: &Value| {
            event["event_type"] == "settings_changed"
                && event["payload"]["key"] == "character_notes"
        })
        .collect();
    assert_eq!(settings_events.len(), 1);
    assert_eq!(settings_events[0]["character_id"], json!("kira"));
    assert_eq!(settings_events[0]["payload"]["apply_mode"], json!("live"));
    assert!(settings_events[0]["payload"]["generation"].is_number());
    assert!(settings_events[0]["payload"].get("value").is_none());

    for retired in ["ren", "mika"] {
        let rejected_read = scoped_call(
            &host,
            "settings.get",
            retired,
            json!({"keys": ["character_notes"]}),
        );
        assert_eq!(rejected_read["ok"], json!(false), "{rejected_read}");
        assert_eq!(rejected_read["error"]["code"], json!("unknown_character"));

        let rejected_write = scoped_call(
            &host,
            "settings.set",
            retired,
            json!({
                "character_id": retired,
                "key": "character_notes",
                "value": "MUST-NOT-BE-WRITTEN"
            }),
        );
        assert_eq!(rejected_write["ok"], json!(false), "{rejected_write}");
        assert_eq!(rejected_write["error"]["code"], json!("unknown_character"));
    }

    let mismatch = scoped_call(
        &host,
        "settings.set",
        "kira",
        json!({
            "character_id": "ren",
            "key": "character_notes",
            "value": "MUST-NOT-BE-WRITTEN"
        }),
    );
    assert_eq!(mismatch["ok"], json!(false), "{mismatch}");

    host.close();
    runtime.shutdown();

    let config = headless_host_config(directory.path().to_path_buf());
    let (restarted_host, mut restarted_runtime) =
        Host::start(config).expect("Host restarts from the same data directory");
    let recovered = scoped_call(
        &restarted_host,
        "settings.get",
        "kira",
        json!({"keys": ["character_notes"]}),
    );
    assert_eq!(recovered["ok"], json!(true), "{recovered}");
    assert_eq!(
        recovered["payload"]["values"]["character_notes"],
        json!("KIRA-PRIVATE-SETTING")
    );
    for retired in ["ren", "mika"] {
        let rejected = scoped_call(
            &restarted_host,
            "settings.get",
            retired,
            json!({"keys": ["character_notes"]}),
        );
        assert_eq!(rejected["ok"], json!(false), "{rejected}");
        assert_eq!(rejected["error"]["code"], json!("unknown_character"));
    }
    restarted_host.close();
    restarted_runtime.shutdown();
}

#[test]
fn host_chat_provider_failure_keeps_user_message_and_emits_scoped_failure() {
    let directory = tempfile::tempdir().expect("temporary host data directory");
    let mut config = headless_host_config(directory.path().to_path_buf());
    let (fake, vault, _) = fake_gemini_for_parity(Duration::ZERO, 503, "provider unavailable");
    config.gemini_url = fake.url.clone();
    config.credential_vault = Some(vault);
    config.network_policy = Some("cloud_permitted".into());
    let (host, mut runtime) = Host::start(config).expect("Host starts");

    let session = call(&host, "session.create", json!({"character_id": "kira"}));
    assert_eq!(session["ok"], json!(true), "{session}");
    let session_id = session["payload"]["session_id"]
        .as_str()
        .expect("session id")
        .to_owned();
    let conversation = call(
        &host,
        "chat.create_conversation",
        json!({"character_id": "kira", "title": "Kira provider failure parity"}),
    );
    assert_eq!(conversation["ok"], json!(true), "{conversation}");
    let conversation_id = conversation["payload"]["conversation_id"]
        .as_str()
        .expect("conversation id")
        .to_owned();
    let activated = call(
        &host,
        "session.activate",
        json!({
            "character_id": "kira",
            "session_id": session_id,
            "conversation_id": conversation_id
        }),
    );
    assert_eq!(activated["ok"], json!(true), "{activated}");

    let submitted = call(
        &host,
        "chat.submit_message",
        json!({
            "character_id": "kira",
            "session_id": session_id,
            "conversation_id": conversation_id,
            "text": "KIRA-KEEP-USER-ON-FAILURE"
        }),
    );
    assert_eq!(submitted["ok"], json!(true), "{submitted}");
    let request_id = submitted["payload"]["request_id"]
        .as_str()
        .expect("request id")
        .to_owned();

    let events = wait_for_events(&host, Duration::from_secs(8), |events| {
        events.iter().any(|event| {
            event["event_type"] == "request_failed" && event["payload"]["request_id"] == request_id
        })
    });
    let failure = events
        .into_iter()
        .find(|event| {
            event["event_type"] == "request_failed" && event["payload"]["request_id"] == request_id
        })
        .expect("invalid provider response produces a terminal failure");
    assert_eq!(failure["character_id"], json!("kira"));
    assert_eq!(failure["session_id"], json!(session_id));
    assert!(failure["payload"]["code"].is_string());

    let history = call(
        &host,
        "chat.get_messages",
        json!({"character_id": "kira", "conversation_id": conversation_id}),
    );
    assert_eq!(history["ok"], json!(true), "{history}");
    let messages = history["payload"]["messages"]
        .as_array()
        .expect("Kira conversation messages");
    assert!(messages.iter().any(|message| {
        message["role"] == "user" && message["content"] == "KIRA-KEEP-USER-ON-FAILURE"
    }));
    assert!(!messages
        .iter()
        .any(|message| message["role"] == "assistant"));

    host.close();
    runtime.shutdown();
}

#[test]
fn host_chat_cancellation_is_scoped_and_persists_only_the_user_turn() {
    let directory = tempfile::tempdir().expect("temporary host data directory");
    let mut config = headless_host_config(directory.path().to_path_buf());
    let (fake, vault, request_received) =
        fake_gemini_for_parity(Duration::from_millis(500), 200, "late reply");
    config.gemini_url = fake.url.clone();
    config.credential_vault = Some(vault);
    config.network_policy = Some("cloud_permitted".into());
    let (host, mut runtime) = Host::start(config).expect("Host starts");

    let session = call(&host, "session.create", json!({"character_id": "kira"}));
    assert_eq!(session["ok"], json!(true), "{session}");
    let session_id = session["payload"]["session_id"]
        .as_str()
        .expect("session id")
        .to_owned();
    let conversation = call(
        &host,
        "chat.create_conversation",
        json!({"character_id": "kira", "title": "Kira cancellation parity"}),
    );
    assert_eq!(conversation["ok"], json!(true), "{conversation}");
    let conversation_id = conversation["payload"]["conversation_id"]
        .as_str()
        .expect("conversation id")
        .to_owned();
    let activated = call(
        &host,
        "session.activate",
        json!({
            "character_id": "kira",
            "session_id": session_id,
            "conversation_id": conversation_id
        }),
    );
    assert_eq!(activated["ok"], json!(true), "{activated}");

    let submitted = call(
        &host,
        "chat.submit_message",
        json!({
            "character_id": "kira",
            "session_id": session_id,
            "conversation_id": conversation_id,
            "text": "KIRA-CANCEL-ME"
        }),
    );
    assert_eq!(submitted["ok"], json!(true), "{submitted}");
    let request_id = submitted["payload"]["request_id"]
        .as_str()
        .expect("request id")
        .to_owned();
    let start_events = wait_for_events(&host, Duration::from_secs(2), |events| {
        events.iter().any(|event| {
            event["event_type"] == "request_started" && event["payload"]["request_id"] == request_id
        })
    });
    assert!(
        start_events.iter().any(|event| {
            event["event_type"] == "request_started" && event["payload"]["request_id"] == request_id
        }),
        "request reaches the provider before cancellation"
    );
    assert!(
        wait_for_signal(&request_received, Duration::from_secs(2)),
        "provider received the in-flight request"
    );

    let cancelled = scoped_call(
        &host,
        "chat.cancel_request",
        "kira",
        json!({
            "request_id": request_id
        }),
    );
    assert_eq!(cancelled["ok"], json!(true), "{cancelled}");
    assert_eq!(cancelled["payload"]["cancel_requested"], json!(true));

    let cancel_events = wait_for_events(&host, Duration::from_secs(5), |events| {
        events.iter().any(|event| {
            event["event_type"] == "request_cancelled"
                && event["payload"]["request_id"] == request_id
        })
    });
    let terminal = cancel_events
        .into_iter()
        .find(|event| {
            event["event_type"] == "request_cancelled"
                && event["payload"]["request_id"] == request_id
        })
        .expect("Chat emits one cancellation terminal event");
    assert_eq!(terminal["character_id"], json!("kira"));
    assert_eq!(terminal["session_id"], json!(session_id));

    let history = call(
        &host,
        "chat.get_messages",
        json!({"character_id": "kira", "conversation_id": conversation_id}),
    );
    assert_eq!(history["ok"], json!(true), "{history}");
    let messages = history["payload"]["messages"]
        .as_array()
        .expect("Kira conversation messages");
    assert!(messages
        .iter()
        .any(|message| message["content"] == "KIRA-CANCEL-ME"));
    assert!(!messages
        .iter()
        .any(|message| message["content"] == "late reply"));

    host.close();
    runtime.shutdown();
}

#[test]
fn host_chat_turns_are_isolated_across_kira_conversations() {
    let directory = tempfile::tempdir().expect("temporary host data directory");
    let mut config = headless_host_config(directory.path().to_path_buf());
    let (fake, vault, _) = fake_gemini_for_parity(Duration::ZERO, 200, "Salam");
    config.gemini_url = fake.url.clone();
    config.credential_vault = Some(vault);
    config.network_policy = Some("cloud_permitted".into());
    let (host, mut runtime) = Host::start(config).expect("Host starts");

    let mut owned = Vec::new();
    for (index, marker) in ["KIRA-PRIVATE-TURN-ONE", "KIRA-PRIVATE-TURN-TWO"]
        .into_iter()
        .enumerate()
    {
        let session = call(&host, "session.create", json!({"character_id": "kira"}));
        assert_eq!(session["ok"], json!(true), "{session}");
        let session_id = session["payload"]["session_id"]
            .as_str()
            .expect("Kira session id")
            .to_owned();
        let conversation = call(
            &host,
            "chat.create_conversation",
            json!({
                "character_id": "kira",
                "title": format!("Kira parity turn {index}")
            }),
        );
        assert_eq!(conversation["ok"], json!(true), "{conversation}");
        let conversation_id = conversation["payload"]["conversation_id"]
            .as_str()
            .expect("conversation id")
            .to_owned();
        let activated = call(
            &host,
            "session.activate",
            json!({
                "character_id": "kira",
                "session_id": session_id,
                "conversation_id": conversation_id
            }),
        );
        assert_eq!(activated["ok"], json!(true), "{activated}");
        let submitted = call(
            &host,
            "chat.submit_message",
            json!({
                "character_id": "kira",
                "session_id": session_id,
                "conversation_id": conversation_id,
                "text": marker
            }),
        );
        assert_eq!(submitted["ok"], json!(true), "{submitted}");
        let request_id = submitted["payload"]["request_id"]
            .as_str()
            .expect("request id")
            .to_owned();
        let events = wait_for_events(&host, Duration::from_secs(8), |events| {
            events.iter().any(|event| {
                event["event_type"] == "request_completed"
                    && event["payload"]["request_id"] == request_id
            })
        });
        let completed = events
            .iter()
            .find(|event| {
                event["event_type"] == "request_completed"
                    && event["payload"]["request_id"] == request_id
            })
            .expect("Kira chat turn completes");
        assert_eq!(completed["character_id"], json!("kira"));
        assert_eq!(completed["payload"]["content"], json!("Salam"));

        let closed = call(
            &host,
            "session.close",
            json!({"character_id": "kira", "session_id": session_id}),
        );
        assert_eq!(closed["ok"], json!(true), "{closed}");
        owned.push((conversation_id, marker));
    }

    for (conversation_id, marker) in &owned {
        let history = call(
            &host,
            "chat.get_messages",
            json!({"character_id": "kira", "conversation_id": conversation_id}),
        );
        assert_eq!(history["ok"], json!(true), "{history}");
        let messages = history["payload"]["messages"]
            .as_array()
            .expect("Kira chat history");
        assert!(messages.iter().any(|message| message["content"] == *marker));
        assert!(messages.iter().any(|message| message["content"] == "Salam"));
        for (_, foreign_marker) in owned.iter().filter(|(_, other)| other != marker) {
            assert!(!messages
                .iter()
                .any(|message| message["content"] == *foreign_marker));
        }
    }

    host.close();
    runtime.shutdown();

    let config = headless_host_config(directory.path().to_path_buf());
    let (restarted_host, mut restarted_runtime) =
        Host::start(config).expect("Host restarts from the same data directory");
    for (conversation_id, marker) in &owned {
        let history = call(
            &restarted_host,
            "chat.get_messages",
            json!({"character_id": "kira", "conversation_id": conversation_id}),
        );
        assert_eq!(history["ok"], json!(true), "{history}");
        let messages = history["payload"]["messages"]
            .as_array()
            .expect("recovered Kira chat messages");
        assert!(messages
            .iter()
            .any(|message| { message["role"] == "user" && message["content"] == *marker }));
        assert!(messages
            .iter()
            .any(|message| { message["role"] == "assistant" && message["content"] == "Salam" }));
    }
    restarted_host.close();
    restarted_runtime.shutdown();
}

#[test]
fn host_session_ownership_rejects_retired_characters() {
    let directory = tempfile::tempdir().expect("temporary host data directory");
    let config = headless_host_config(directory.path().to_path_buf());
    let (host, mut runtime) = Host::start(config).expect("Host starts");

    let created = call(&host, "session.create", json!({"character_id": "kira"}));
    assert_eq!(created["ok"], json!(true), "{created}");
    assert_eq!(created["payload"]["character_id"], json!("kira"));
    let session_id = created["payload"]["session_id"]
        .as_str()
        .expect("Kira session id")
        .to_owned();

    for retired in ["ren", "mika"] {
        let create = call(&host, "session.create", json!({"character_id": retired}));
        assert_eq!(
            create["ok"],
            json!(false),
            "{retired} session creation: {create}"
        );

        let close = call(
            &host,
            "session.close",
            json!({"character_id": retired, "session_id": session_id}),
        );
        assert_eq!(
            close["ok"],
            json!(false),
            "{retired} foreign close: {close}"
        );
    }

    let listed = call(&host, "session.list", json!({}));
    assert_eq!(listed["ok"], json!(true), "{listed}");
    let live = listed["payload"]["sessions"]
        .as_array()
        .expect("live sessions");
    assert_eq!(live.len(), 1);
    assert_eq!(live[0]["character_id"], json!("kira"));
    assert_eq!(live[0]["session_id"], json!(session_id));

    let closed = call(
        &host,
        "session.close",
        json!({"character_id": "kira", "session_id": session_id}),
    );
    assert_eq!(closed["ok"], json!(true), "{closed}");
    let after = call(&host, "session.list", json!({}));
    assert_eq!(
        after["payload"]["sessions"].as_array().map(Vec::len),
        Some(0)
    );

    host.close();
    runtime.shutdown();
}
