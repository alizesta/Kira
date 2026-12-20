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
    let url = format!("http://{}", listener.local_addr().expect("fake Gemini address"));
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
                        let body = format!(
                            "{{\"error\":{{\"code\":{status},\"message\":{message}}}}}"
                        );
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
    let slot = kira_app::credentials::CredentialTarget::google_key_slot(1)
        .expect("Google key slot");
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
    serde_json::from_str(&host.handle(&request.to_string()))
        .expect("Host returns a JSON response")
}

fn scoped_call(host: &Host, command: &str, envelope_character: &str, payload: Value) -> Value {
    let request = json!({
        "protocol_version": 1,
        "request_id": format!("domain-parity-{command}-{envelope_character}"),
        "command": command,
        "character_id": envelope_character,
        "payload": payload
    });
    serde_json::from_str(&host.handle(&request.to_string()))
        .expect("Host returns a JSON response")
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
        let chunk = host.drain_events_wait(
            "domain-parity",
            remaining.min(Duration::from_millis(250)),
        );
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
fn host_memory_isolation_holds_for_kira_ren_and_mika() {
    let directory = tempfile::tempdir().expect("temporary host data directory");
    let mut config = headless_host_config(directory.path().to_path_buf());
    config.news_offline = true;
    let (host, mut runtime) = Host::start(config).expect("Host starts");

    let mut note_ids = Vec::new();
    for (character, marker) in [
        ("kira", "KIRA-PRIVATE-MEMORY"),
        ("ren", "REN-PRIVATE-MEMORY"),
        ("mika", "MIKA-PRIVATE-MEMORY"),
    ] {
        let added = call(
            &host,
            "memory.add_note",
            json!({"character_id": character, "text": marker}),
        );
        assert_eq!(added["ok"], json!(true), "{added}");
        note_ids.push(added["payload"]["item_id"].as_str().expect("item id").to_owned());
    }

    for (index, (character, marker)) in [
        ("kira", "KIRA-PRIVATE-MEMORY"),
        ("ren", "REN-PRIVATE-MEMORY"),
        ("mika", "MIKA-PRIVATE-MEMORY"),
    ]
    .into_iter()
    .enumerate()
    {
        let listed = call(&host, "memory.list", json!({"character_id": character}));
        assert_eq!(listed["ok"], json!(true), "{listed}");
        let items = listed["payload"]["items"].as_array().expect("memory items");
        assert!(items.iter().any(|item| item["text"].as_str().is_some_and(|t| t.contains(marker))), "{character}: {listed}");
        for other in ["KIRA-PRIVATE-MEMORY", "REN-PRIVATE-MEMORY", "MIKA-PRIVATE-MEMORY"] {
            if other != marker {
                assert!(!items.iter().any(|item| item["text"].as_str().is_some_and(|t| t.contains(other))));
            }
        }

        if index != 0 {
            let attempted = call(
                &host,
                "memory.delete_item",
                json!({"character_id": character, "item_id": note_ids[0]}),
            );
            assert_eq!(attempted["ok"], json!(true), "{attempted}");
            assert_eq!(attempted["payload"]["deleted"], json!(false));
        }
    }

    let kira_after_foreign_delete =
        call(&host, "memory.list", json!({"character_id": "kira"}));
    assert!(
        kira_after_foreign_delete["payload"]["items"]
            .as_array()
            .expect("Kira memory")
            .iter()
            .any(|item| item["text"].as_str().is_some_and(|t| t.contains("KIRA-PRIVATE-MEMORY"))),
        "Ren/Mika must not delete Kira's private memory"
    );

    let mismatch = scoped_call(
        &host,
        "memory.add_note",
        "ren",
        json!({"character_id": "mika", "text": "MUST-NOT-BE-WRITTEN"}),
    );
    assert_eq!(mismatch["ok"], json!(false));
    assert_eq!(mismatch["error"]["code"], json!("invalid_request"));

    let mika_after_mismatch = call(&host, "memory.list", json!({"character_id": "mika"}));
    assert!(
        !mika_after_mismatch["payload"]["items"]
            .as_array()
            .expect("Mika memory")
            .iter()
            .any(|item| item["text"] == "MUST-NOT-BE-WRITTEN")
    );

    host.close();
    runtime.shutdown();

    // Durable Memory remains isolated after the Host and Runtime are recreated.
    let mut restarted_config = headless_host_config(directory.path().to_path_buf());
    restarted_config.news_offline = true;
    let (restarted_host, mut restarted_runtime) =
        Host::start(restarted_config).expect("Host restarts from the same data directory");
    for (character, marker) in [
        ("kira", "KIRA-PRIVATE-MEMORY"),
        ("ren", "REN-PRIVATE-MEMORY"),
        ("mika", "MIKA-PRIVATE-MEMORY"),
    ] {
        let listed = call(
            &restarted_host,
            "memory.list",
            json!({"character_id": character}),
        );
        assert_eq!(listed["ok"], json!(true), "{listed}");
        let items = listed["payload"]["items"].as_array().expect("recovered memory");
        assert!(items.iter().any(|item| item["text"].as_str().is_some_and(|t| t.contains(marker))));
        for other in ["KIRA-PRIVATE-MEMORY", "REN-PRIVATE-MEMORY", "MIKA-PRIVATE-MEMORY"] {
            if other != marker {
                assert!(!items.iter().any(|item| item["text"].as_str().is_some_and(|t| t.contains(other))));
            }
        }
    }
    restarted_host.close();
    restarted_runtime.shutdown();
}

#[test]
fn host_chat_history_isolation_holds_for_kira_ren_and_mika() {
    let directory = tempfile::tempdir().expect("temporary host data directory");
    let mut config = headless_host_config(directory.path().to_path_buf());
    config.news_offline = true;
    let (host, mut runtime) = Host::start(config).expect("Host starts");

    let mut conversation_ids = Vec::new();
    for (character, title) in [
        ("kira", "Kira private conversation"),
        ("ren", "Ren private conversation"),
        ("mika", "Mika private conversation"),
    ] {
        let created = call(
            &host,
            "chat.create_conversation",
            json!({"character_id": character, "title": title}),
        );
        assert_eq!(created["ok"], json!(true), "{created}");
        conversation_ids.push(created["payload"]["conversation_id"].as_str().expect("conversation id").to_owned());
    }

    let mut session_ids = Vec::new();
    for character in ["kira", "ren", "mika"] {
        let created = call(
            &host,
            "session.create",
            json!({"character_id": character}),
        );
        assert_eq!(created["ok"], json!(true), "{created}");
        session_ids.push(created["payload"]["session_id"].as_str().expect("session id").to_owned());
    }

    // Character-scoped listing returns only the owning character's conversations.
    for (index, (character, expected_title)) in [
        ("kira", "Kira private conversation"),
        ("ren", "Ren private conversation"),
        ("mika", "Mika private conversation"),
    ]
    .into_iter()
    .enumerate()
    {
        let listed = call(
            &host,
            "chat.list_conversations",
            json!({"character_id": character}),
        );
        assert_eq!(listed["ok"], json!(true), "{listed}");
        let conversations = listed["payload"]["conversations"]
            .as_array()
            .expect("conversation list");
        assert!(conversations.iter().any(|item| item["title"] == expected_title));
        for other in [
            "Kira private conversation",
            "Ren private conversation",
            "Mika private conversation",
        ] {
            if other != expected_title {
                assert!(!conversations.iter().any(|item| item["title"] == other));
            }
        }

        // Even knowing a foreign conversation ID cannot mutate its title.
        if index != 0 {
            let attempted = call(
                &host,
                "chat.update_conversation",
                json!({
                    "character_id": character,
                    "conversation_id": conversation_ids[0],
                    "title": "CROSS-CHARACTER-MUTATION"
                }),
            );
            assert_eq!(attempted["ok"], json!(false), "{attempted}");
        }
    }

    // A foreign conversation cannot be used with another character's live session.
    for (character, foreign_session) in [
        ("ren", &session_ids[0]),
        ("mika", &session_ids[0]),
    ] {
        let attempted = call(
            &host,
            "chat.submit_message",
            json!({
                "character_id": character,
                "session_id": foreign_session,
                "conversation_id": conversation_ids[0],
                "text": "CROSS-CHARACTER-CHAT-MUST-NOT-RUN"
            }),
        );
        assert_eq!(attempted["ok"], json!(false), "{attempted}");
    }

    let kira_list = call(
        &host,
        "chat.list_conversations",
        json!({"character_id": "kira"}),
    );
    let kira_conversation = kira_list["payload"]["conversations"]
        .as_array()
        .expect("Kira conversation list")
        .iter()
        .find(|item| item["id"] == conversation_ids[0])
        .expect("Kira conversation remains present");
    assert_eq!(kira_conversation["title"], json!("Kira private conversation"));

    host.close();
    runtime.shutdown();

    // Conversation ownership and private titles survive a full Host restart.
    let mut restarted_config = headless_host_config(directory.path().to_path_buf());
    restarted_config.news_offline = true;
    let (restarted_host, mut restarted_runtime) =
        Host::start(restarted_config).expect("Host restarts from the same data directory");
    for (character, expected_title, foreign_titles) in [
        ("kira", "Kira private conversation", ["Ren private conversation", "Mika private conversation"]),
        ("ren", "Ren private conversation", ["Kira private conversation", "Mika private conversation"]),
        ("mika", "Mika private conversation", ["Kira private conversation", "Ren private conversation"]),
    ] {
        let listed = call(
            &restarted_host,
            "chat.list_conversations",
            json!({"character_id": character}),
        );
        assert_eq!(listed["ok"], json!(true), "{listed}");
        let conversations = listed["payload"]["conversations"]
            .as_array()
            .expect("recovered conversations");
        assert!(conversations.iter().any(|item| item["title"] == expected_title));
        for foreign_title in foreign_titles {
            assert!(!conversations.iter().any(|item| item["title"] == foreign_title));
        }
    }
    restarted_host.close();
    restarted_runtime.shutdown();
}


#[test]
fn host_settings_character_scope_isolated_and_persists_for_kira_ren_and_mika() {
    let directory = tempfile::tempdir().expect("temporary host data directory");
    let mut config = headless_host_config(directory.path().to_path_buf());
    config.news_offline = true;
    let (host, mut runtime) = Host::start(config).expect("Host starts");

    for (character, note) in [
        ("kira", "KIRA-PRIVATE-SETTING"),
        ("ren", "REN-PRIVATE-SETTING"),
        ("mika", "MIKA-PRIVATE-SETTING"),
    ] {
        let written = scoped_call(
            &host,
            "settings.set",
            character,
            json!({"character_id": character, "key": "character_notes", "value": note}),
        );
        assert_eq!(written["ok"], json!(true), "{written}");
        assert_eq!(written["payload"]["key"], json!("character_notes"));
    }

    for (character, expected, foreign) in [
        ("kira", "KIRA-PRIVATE-SETTING", ["REN-PRIVATE-SETTING", "MIKA-PRIVATE-SETTING"]),
        ("ren", "REN-PRIVATE-SETTING", ["KIRA-PRIVATE-SETTING", "MIKA-PRIVATE-SETTING"]),
        ("mika", "MIKA-PRIVATE-SETTING", ["KIRA-PRIVATE-SETTING", "REN-PRIVATE-SETTING"]),
    ] {
        let read = scoped_call(
            &host,
            "settings.get",
            character,
            json!({"keys": ["character_notes"]}),
        );
        assert_eq!(read["ok"], json!(true), "{read}");
        assert_eq!(read["payload"]["values"]["character_notes"], json!(expected));
        for marker in foreign {
            assert_ne!(read["payload"]["values"]["character_notes"], json!(marker));
        }
    }

    let settings_events: Vec<Value> = host
        .drain_events("settings-parity")
        .iter()
        .filter_map(|line| serde_json::from_str(line).ok())
        .filter(|event: &Value| event["event_type"] == "settings_changed")
        .collect();
    for (character, expected) in [
        ("kira", "KIRA-PRIVATE-SETTING"),
        ("ren", "REN-PRIVATE-SETTING"),
        ("mika", "MIKA-PRIVATE-SETTING"),
    ] {
        let event = settings_events
            .iter()
            .find(|event| {
                event["character_id"] == character
                    && event["payload"]["key"] == "character_notes"
            })
            .expect("character-scoped SettingsChanged event");
        assert_eq!(event["payload"]["apply_mode"], json!("live"));
        assert!(event["payload"]["generation"].is_number()); // SEC-018: events carry the monotonic generation
        assert!(event["payload"].get("value").is_none());
        assert_ne!(event["payload"].get("value"), Some(&json!(expected)));
    }

    let mismatch = scoped_call(
        &host,
        "settings.set",
        "ren",
        json!({"character_id": "mika", "key": "character_notes", "value": "MUST-NOT-BE-WRITTEN"}),
    );
    assert_eq!(mismatch["ok"], json!(false), "{mismatch}");

    host.close();
    runtime.shutdown();

    let mut restarted_config = headless_host_config(directory.path().to_path_buf());
    restarted_config.news_offline = true;
    let (restarted_host, mut restarted_runtime) =
        Host::start(restarted_config).expect("Host restarts from the same data directory");
    for (character, expected) in [
        ("kira", "KIRA-PRIVATE-SETTING"),
        ("ren", "REN-PRIVATE-SETTING"),
        ("mika", "MIKA-PRIVATE-SETTING"),
    ] {
        let read = scoped_call(
            &restarted_host,
            "settings.get",
            character,
            json!({"keys": ["character_notes"]}),
        );
        assert_eq!(read["ok"], json!(true), "{read}");
        assert_eq!(read["payload"]["values"]["character_notes"], json!(expected));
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
    config.news_offline = true;
    let (host, mut runtime) = Host::start(config).expect("Host starts");

    let session = call(
        &host,
        "session.create",
        json!({"character_id": "mika"}),
    );
    assert_eq!(session["ok"], json!(true), "{session}");
    let session_id = session["payload"]["session_id"]
        .as_str()
        .expect("session id")
        .to_owned();
    let conversation = call(
        &host,
        "chat.create_conversation",
        json!({"character_id": "mika", "title": "Mika provider failure parity"}),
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
            "character_id": "mika",
            "session_id": session_id,
            "conversation_id": conversation_id
        }),
    );
    assert_eq!(activated["ok"], json!(true), "{activated}");

    let submitted = call(
        &host,
        "chat.submit_message",
        json!({
            "character_id": "mika",
            "session_id": session_id,
            "conversation_id": conversation_id,
            "text": "MIKA-KEEP-USER-ON-FAILURE"
        }),
    );
    assert_eq!(submitted["ok"], json!(true), "{submitted}");
    let request_id = submitted["payload"]["request_id"]
        .as_str()
        .expect("request id")
        .to_owned();

    let events = wait_for_events(&host, Duration::from_secs(8), |events| {
        events.iter().any(|event| {
            event["event_type"] == "request_failed"
                && event["payload"]["request_id"] == request_id
        })
    });
    let failure = events
        .into_iter()
        .find(|event| {
            event["event_type"] == "request_failed"
                && event["payload"]["request_id"] == request_id
        })
        .expect("invalid provider response produces a terminal failure");
    assert_eq!(failure["character_id"], json!("mika"));
    assert_eq!(failure["session_id"], json!(session_id));
    assert!(failure["payload"]["code"].is_string());

    let history = call(
        &host,
        "chat.get_messages",
        json!({"character_id": "mika", "conversation_id": conversation_id}),
    );
    assert_eq!(history["ok"], json!(true), "{history}");
    let messages = history["payload"]["messages"]
        .as_array()
        .expect("Mika conversation messages");
    assert!(messages.iter().any(|message| {
        message["role"] == "user" && message["content"] == "MIKA-KEEP-USER-ON-FAILURE"
    }));
    assert!(!messages.iter().any(|message| message["role"] == "assistant"));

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
    config.news_offline = true;
    let (host, mut runtime) = Host::start(config).expect("Host starts");

    let session = call(
        &host,
        "session.create",
        json!({"character_id": "ren"}),
    );
    assert_eq!(session["ok"], json!(true), "{session}");
    let session_id = session["payload"]["session_id"]
        .as_str()
        .expect("session id")
        .to_owned();
    let conversation = call(
        &host,
        "chat.create_conversation",
        json!({"character_id": "ren", "title": "Ren cancellation parity"}),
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
            "character_id": "ren",
            "session_id": session_id,
            "conversation_id": conversation_id
        }),
    );
    assert_eq!(activated["ok"], json!(true), "{activated}");

    let submitted = call(
        &host,
        "chat.submit_message",
        json!({
            "character_id": "ren",
            "session_id": session_id,
            "conversation_id": conversation_id,
            "text": "REN-CANCEL-ME"
        }),
    );
    assert_eq!(submitted["ok"], json!(true), "{submitted}");
    let request_id = submitted["payload"]["request_id"]
        .as_str()
        .expect("request id")
        .to_owned();
    let start_events = wait_for_events(&host, Duration::from_secs(2), |events| {
        events.iter().any(|event| {
            event["event_type"] == "request_started"
                && event["payload"]["request_id"] == request_id
        })
    });
    assert!(
        start_events.iter().any(|event| {
            event["event_type"] == "request_started"
                && event["payload"]["request_id"] == request_id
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
        "ren",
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
    assert_eq!(terminal["character_id"], json!("ren"));
    assert_eq!(terminal["session_id"], json!(session_id));

    let history = call(
        &host,
        "chat.get_messages",
        json!({"character_id": "ren", "conversation_id": conversation_id}),
    );
    assert_eq!(history["ok"], json!(true), "{history}");
    let messages = history["payload"]["messages"]
        .as_array()
        .expect("Ren conversation messages");
    assert!(messages.iter().any(|message| message["content"] == "REN-CANCEL-ME"));
    assert!(!messages.iter().any(|message| message["content"] == "late reply"));

    host.close();
    runtime.shutdown();
}

#[test]
fn host_chat_turns_are_isolated_across_kira_ren_and_mika_sessions() {
    let directory = tempfile::tempdir().expect("temporary host data directory");
    let mut config = headless_host_config(directory.path().to_path_buf());
    let (fake, vault, _) = fake_gemini_for_parity(Duration::ZERO, 200, "Salam");
    config.gemini_url = fake.url.clone();
    config.credential_vault = Some(vault);
    config.network_policy = Some("cloud_permitted".into());
    config.news_offline = true;
    let (host, mut runtime) = Host::start(config).expect("Host starts");

    let mut owned = Vec::new();
    for (character, marker) in [
        ("kira", "KIRA-PRIVATE-TURN"),
        ("ren", "REN-PRIVATE-TURN"),
        ("mika", "MIKA-PRIVATE-TURN"),
    ] {
        let session = call(
            &host,
            "session.create",
            json!({"character_id": character}),
        );
        assert_eq!(session["ok"], json!(true), "{session}");
        let session_id = session["payload"]["session_id"]
            .as_str()
            .expect("session id")
            .to_owned();
        let conversation = call(
            &host,
            "chat.create_conversation",
            json!({"character_id": character, "title": format!("{character} parity turn")}),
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
                "character_id": character,
                "session_id": session_id,
                "conversation_id": conversation_id
            }),
        );
        assert_eq!(activated["ok"], json!(true), "{activated}");
        let submitted = call(
            &host,
            "chat.submit_message",
            json!({
                "character_id": character,
                "session_id": session_id,
                "conversation_id": conversation_id,
                "text": marker
            }),
        );
        assert_eq!(submitted["ok"], json!(true), "{submitted}");
        owned.push((character, session_id, conversation_id, marker));
    }

    let events = wait_for_events(&host, Duration::from_secs(10), |events| {
        events
            .iter()
            .filter(|event| event["event_type"] == "request_completed")
            .count()
            >= 3
    });
    let completed: Vec<Value> = events
        .into_iter()
        .filter(|event| event["event_type"] == "request_completed")
        .collect();
    assert_eq!(completed.len(), 3, "all three scoped Chat turns complete");
    for (character, session_id, _, _) in &owned {
        let event = completed
            .iter()
            .find(|event| {
                event["character_id"].as_str() == Some(*character)
                    && event["session_id"].as_str() == Some(session_id.as_str())
            })
            .expect("completion event retains the owning character and session");
        assert_eq!(event["payload"]["content"], json!("Salam"));
    }

    for (character, _, conversation_id, marker) in &owned {
        let history = call(
            &host,
            "chat.get_messages",
            json!({"character_id": character, "conversation_id": conversation_id}),
        );
        assert_eq!(history["ok"], json!(true), "{history}");
        let messages = history["payload"]["messages"]
            .as_array()
            .expect("character chat history");
        assert!(messages.iter().any(|message| message["content"] == *marker));
        assert!(messages.iter().any(|message| message["content"] == "Salam"));
        for (_, _, _, foreign_marker) in owned.iter().filter(|(_, _, _, other)| other != marker) {
            assert!(!messages.iter().any(|message| message["content"] == *foreign_marker));
        }
    }

    host.close();
    runtime.shutdown();

    // Completed turns remain durable and isolated after the entire Host is recreated.
    let mut restarted_config = headless_host_config(directory.path().to_path_buf());
    restarted_config.news_offline = true;
    let (restarted_host, mut restarted_runtime) =
        Host::start(restarted_config).expect("Host restarts from the same data directory");
    for (character, _, conversation_id, marker) in &owned {
        let history = call(
            &restarted_host,
            "chat.get_messages",
            json!({"character_id": character, "conversation_id": conversation_id}),
        );
        assert_eq!(history["ok"], json!(true), "{history}");
        let messages = history["payload"]["messages"]
            .as_array()
            .expect("recovered chat messages");
        assert!(messages.iter().any(|message| {
            message["role"] == "user" && message["content"] == *marker
        }));
        assert!(messages.iter().any(|message| {
            message["role"] == "assistant" && message["content"] == "Salam"
        }));
        for (_, _, _, foreign_marker) in owned.iter().filter(|(_, _, _, other)| other != marker) {
            assert!(!messages.iter().any(|message| message["content"] == *foreign_marker));
        }
    }
    restarted_host.close();
    restarted_runtime.shutdown();
}

#[test]
fn host_session_ownership_rejects_cross_character_close_for_kira_ren_and_mika() {
    let directory = tempfile::tempdir().expect("temporary host data directory");
    let mut config = headless_host_config(directory.path().to_path_buf());
    config.news_offline = true;
    let (host, mut runtime) = Host::start(config).expect("Host starts");

    let mut sessions = Vec::new();
    for character in ["kira", "ren", "mika"] {
        let created = call(
            &host,
            "session.create",
            json!({"character_id": character}),
        );
        assert_eq!(created["ok"], json!(true), "{created}");
        assert_eq!(created["payload"]["character_id"], json!(character));
        sessions.push(created["payload"]["session_id"].as_str().expect("session id").to_owned());
    }

    // A caller cannot close a different character's live session, even with its real ID.
    for (character, foreign_session) in [
        ("ren", &sessions[0]),
        ("mika", &sessions[0]),
        ("kira", &sessions[1]),
    ] {
        let attempted = call(
            &host,
            "session.close",
            json!({"character_id": character, "session_id": foreign_session}),
        );
        assert_eq!(attempted["ok"], json!(false), "{attempted}");
    }

    let listed = call(&host, "session.list", json!({}));
    assert_eq!(listed["ok"], json!(true), "{listed}");
    let live = listed["payload"]["sessions"].as_array().expect("live sessions");
    for (character, session_id) in [
        ("kira", &sessions[0]),
        ("ren", &sessions[1]),
        ("mika", &sessions[2]),
    ] {
        assert!(
            live.iter().any(|entry| {
                entry["character_id"] == character && entry["session_id"] == *session_id
            }),
            "foreign close attempt must not remove {character}'s session"
        );
    }

    let closed = call(
        &host,
        "session.close",
        json!({"character_id": "ren", "session_id": sessions[1]}),
    );
    assert_eq!(closed["ok"], json!(true), "{closed}");
    let after = call(&host, "session.list", json!({}));
    let remaining = after["payload"]["sessions"].as_array().expect("remaining sessions");
    assert!(!remaining.iter().any(|entry| entry["session_id"] == sessions[1]));
    assert!(remaining.iter().any(|entry| entry["session_id"] == sessions[0]));
    assert!(remaining.iter().any(|entry| entry["session_id"] == sessions[2]));

    host.close();
    runtime.shutdown();
}
