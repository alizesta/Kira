use kira_host::bootstrap::{Host, HostConfig};
use serde_json::{json, Value};
use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpListener;
use std::process::{Command, Stdio};
use std::sync::{atomic::{AtomicBool, Ordering}, Arc};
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

fn fake_gemini() -> (FakeGeminiServer, kira_host::credential_vault::VaultHandle) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    listener.set_nonblocking(true).unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let stop = Arc::new(AtomicBool::new(false));
    let worker_stop = Arc::clone(&stop);
    let worker = std::thread::spawn(move || {
        while !worker_stop.load(Ordering::Acquire) {
            match listener.accept() {
                Ok((mut stream, _)) => {
                    // A cancelled Host may close the request before the full JSON body arrives.
                    // Bound mock-server reads so its joined worker cannot stall the restart test.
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
                    let body = concat!(
                        "data: {\"candidates\":[{\"content\":{\"parts\":[{\"text\":\"Salam\"}]}}]}\n\n",
                        "data: {\"candidates\":[{\"finishReason\":\"STOP\"}]}\n\n"
                    );
                    let response = format!(
                        "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                        body.len(),
                        body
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
    let slot = kira_app::credentials::CredentialTarget::google_key_slot(1).unwrap();
    kira_app::credentials::CredentialVault::store(
        &vault,
        &marker,
        kira_app::credentials::SecretBytes::new(b"KIRA_GOOGLE_KEYSET_V1".to_vec()).unwrap(),
    )
    .unwrap();
    kira_app::credentials::CredentialVault::store(
        &vault,
        &slot,
        kira_app::credentials::SecretBytes::new(b"fake-google-key".to_vec()).unwrap(),
    )
    .unwrap();

    (
        FakeGeminiServer {
            url,
            stop,
            worker: Some(worker),
        },
        kira_host::credential_vault::VaultHandle(Arc::new(vault)),
    )
}

fn call(h: &Host, cmd: &str, payload: Value) -> Value {
    serde_json::from_str(&h.handle(
        &json!({"protocol_version":1,"request_id":"q","command":cmd,"payload":payload}).to_string(),
    ))
    .unwrap()
}

/// Blocks on the Host event condvar until `done` matches the accumulated events or `timeout` elapses.
fn wait_for_events<F>(h: &Host, timeout: Duration, mut done: F) -> Vec<Value>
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
        let chunk = h.drain_events_wait("test", remaining.min(Duration::from_millis(250)));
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

#[test]
fn host_exposes_runtime_diagnostics_with_a_live_character_profile_probe() {
    use kira_app::diagnostics::{DiagnosticsPhase, HealthStatus};

    let directory = tempfile::tempdir().expect("temporary host data directory");
    let (host, mut runtime) =
        Host::start(headless_host_config(directory.path().to_path_buf())).expect("Host start");
    let diagnostics = host.diagnostics_handle();

    let status = diagnostics.status().expect("Diagnostics status");
    assert_eq!(status.phase, DiagnosticsPhase::Ready);
    assert_eq!(status.registered_probes, 1);

    let health = diagnostics.check_health(None).expect("health snapshot");
    assert_eq!(health.snapshot.overall, HealthStatus::Healthy);
    let profile = health
        .observations
        .iter()
        .find(|observation| observation.component_id == "character_profiles")
        .expect("character profile probe");
    assert_eq!(profile.status, HealthStatus::Healthy);
    assert_eq!(profile.reason_code, "OK");

    host.close();
    runtime.shutdown();
    assert_eq!(
        diagnostics
            .status()
            .expect("stopped Diagnostics status")
            .phase,
        DiagnosticsPhase::Stopped
    );
}

#[test]
fn host_mcp_list_exposes_only_safe_configuration_metadata() {
    let directory = tempfile::tempdir().expect("temporary host data directory");
    std::fs::write(
        directory.path().join(kira_app::mcp_config::FILE_NAME),
        r#"{
            "servers": {
                "notes": {
                    "command": "private-server-binary",
                    "args": ["--token", "do-not-return"],
                    "env": {"PRIVATE_API_KEY": "PRIVATE_API_KEY_SOURCE"},
                    "headers_env": {"Authorization": "PRIVATE_BEARER_ENV"},
                    "enabled": true,
                    "allow": ["search"],
                    "deny": ["delete"],
                    "default_level": "read",
                    "timeout": 17,
                    "max_tools": 9
                }
            },
            "agents": {
                "helper": {
                    "url": "https://agent.example",
                    "token_env": "PRIVATE_AGENT_TOKEN",
                    "enabled": true
                }
            }
        }"#,
    )
    .expect("write MCP config");

    let (host, mut runtime) =
        Host::start(headless_host_config(directory.path().to_path_buf())).expect("Host start");
    let response = call(&host, "mcp.list", json!({}));
    assert_eq!(response["ok"], true, "{response}");
    let payload = &response["payload"];
    assert_eq!(payload["available"], false);
    assert!(["starting", "failed", "not_connected"].contains(&payload["runtime_state"].as_str().unwrap_or("")), "{payload}");
    assert_eq!(payload["configuration_valid"], true);
    assert_eq!(payload["configured_server_count"], 1);
    assert_eq!(payload["configured_agent_count"], 1);
    assert_eq!(payload["servers"][0]["name"], "notes");
    assert_eq!(payload["servers"][0]["transport"], "stdio");
    assert_eq!(payload["servers"][0]["default_level"], "read");
    assert_eq!(payload["servers"][0]["allow_count"], 1);
    assert_eq!(payload["servers"][0]["deny_count"], 1);
    assert_eq!(payload["agents"][0]["name"], "helper");
    let serialized = payload.to_string();
    for secret in [
        "private-server-binary",
        "do-not-return",
        "PRIVATE_API_KEY",
        "PRIVATE_API_KEY_SOURCE",
        "PRIVATE_BEARER_ENV",
        "PRIVATE_AGENT_TOKEN",
        "agent.example",
    ] {
        assert!(!serialized.contains(secret), "MCP response leaked {secret}");
    }

    host.close();
    runtime.shutdown();
}

#[test]
fn full_turn_through_the_composition_root() {
    let dir = tempfile::tempdir().unwrap();
    let mut cfg = headless_host_config(dir.path().to_path_buf());
    let (fake, vault) = fake_gemini();
    cfg.gemini_url = fake.url.clone();
    cfg.credential_vault = Some(vault);
    let (h, mut rt) = Host::start(cfg).unwrap();
    let sid = call(&h, "session.create", json!({"character_id": "kira"}))["payload"]["session_id"]
        .as_str()
        .unwrap()
        .to_string();
    let conv = call(
        &h,
        "chat.create_conversation",
        json!({"character_id": "kira"}),
    )["payload"]["conversation_id"]
        .as_str()
        .unwrap()
        .to_string();
    let act = call(
        &h,
        "session.activate",
        json!({"session_id": sid, "character_id": "kira", "conversation_id": conv}),
    );
    assert_eq!(act["ok"], json!(true), "{act}");
    let sub = call(
        &h,
        "chat.submit_message",
        json!({"session_id": sid, "character_id": "kira", "text": "salam"}),
    );
    assert_eq!(sub["ok"], json!(true), "{sub}");
    let events = wait_for_events(&h, Duration::from_secs(10), |events| {
        events.iter().any(|e| e["event_type"] == "request_completed")
    });
    let done = events
        .iter()
        .find(|e| e["event_type"] == "request_completed")
        .expect("completed");
    assert_eq!(done["payload"]["content"], json!("Salam"));
    assert_eq!(
        (done["character_id"].clone(), done["session_id"].clone()),
        (json!("kira"), json!(sid))
    );
    let msgs = call(
        &h,
        "chat.get_messages",
        json!({"character_id": "kira", "conversation_id": conv}),
    );
    let roles: Vec<&str> = msgs["payload"]["messages"]
        .as_array()
        .unwrap()
        .iter()
        .map(|m| m["role"].as_str().unwrap())
        .collect();
    assert_eq!(roles, ["user", "assistant"]);
    h.close();
    assert_eq!(
        call(&h, "session.list", json!({}))["error"]["code"],
        json!("bridge_closed")
    );
    rt.shutdown();
}


#[test]
fn host_settings_reads_and_writes_through_the_runtime_owned_service() {
    let dir = tempfile::tempdir().unwrap();
    let (host, mut runtime) = Host::start(headless_host_config(dir.path().to_path_buf())).unwrap();

    let initial = call(&host, "settings.get", json!({"keys": ["appearance.glow"]}));
    assert_eq!(initial["ok"], json!(true), "{initial}");
    assert_eq!(initial["payload"]["values"]["appearance.glow"], json!(58));

    let written = call(
        &host,
        "settings.set",
        json!({"key": "appearance.glow", "value": 73}),
    );
    assert_eq!(written["ok"], json!(true), "{written}");
    assert_eq!(written["payload"]["key"], json!("appearance.glow"));
    assert_eq!(written["payload"]["value"], json!(73));
    assert!(written["payload"]["revision"].is_number());

    let change_events: Vec<Value> = host
        .drain_events("test")
        .iter()
        .filter_map(|line| serde_json::from_str(line).ok())
        .filter(|event: &Value| event["event_type"] == "settings_changed")
        .collect();
    let changed = change_events.last().expect("SettingsChanged event reaches Host stream");
    assert_eq!(changed["payload"]["key"], json!("appearance.glow"));
    assert_eq!(changed["payload"]["apply_mode"], json!("live"));
    assert!(written["payload"]["generation"].is_number());
    assert_eq!(changed["payload"]["generation"], written["payload"]["generation"]);
    assert!(changed["payload"].get("revision").is_none(), "events carry the generation, never the ETag");
    assert!(changed["payload"].get("value").is_none(), "events must remain metadata-only");

    let reread = call(&host, "settings.get", json!({"keys": ["appearance.glow"]}));
    assert_eq!(reread["ok"], json!(true), "{reread}");
    assert_eq!(reread["payload"]["values"]["appearance.glow"], json!(73));

    host.close();
    runtime.shutdown();
}

#[test]
fn host_exposes_only_aggregate_telemetry_counters() {
    let dir = tempfile::tempdir().unwrap();
    let (host, mut runtime) = Host::start(headless_host_config(dir.path().to_path_buf())).unwrap();

    let response = call(&host, "telemetry.status", json!({}));
    assert_eq!(response["ok"], json!(true), "{response}");
    assert!(response["payload"]["dropped_events"].is_number());
    assert!(response["payload"]["sink_failures"].is_number());
    assert!(response["payload"].get("events").is_none());
    assert!(response["payload"].get("records").is_none());

    let flushed = call(&host, "telemetry.flush", json!({}));
    assert_eq!(flushed["ok"], json!(true), "{flushed}");
    assert!(flushed["payload"]["flushed"].is_boolean());
    assert!(flushed["payload"]["dropped_events"].is_number());
    assert!(flushed["payload"]["sink_failures"].is_number());

    host.close();
    runtime.shutdown();
}

#[test]
fn host_exposes_character_scoped_brain_status_and_reset() {
    let dir = tempfile::tempdir().unwrap();
    let (host, mut runtime) = Host::start(headless_host_config(dir.path().to_path_buf())).unwrap();

    for character in ["kira", "ren", "mika"] {
        let status = call(&host, "brain.status", json!({"character_id": character}));
        assert_eq!(status["ok"], json!(true), "{status}");
        assert_eq!(status["payload"]["turn"], json!(0));
        assert_eq!(status["payload"]["hint_pending"], json!(false));
        assert_eq!(status["payload"]["background_running"], json!([]));
    }

    let reset = call(&host, "brain.reset", json!({"character_id": "ren"}));
    assert_eq!(reset["ok"], json!(true), "{reset}");
    assert_eq!(reset["payload"]["reset"], json!(true));

    let invalid = call(&host, "brain.status", json!({}));
    assert_eq!(invalid["ok"], json!(false));
    assert_eq!(invalid["error"]["code"], json!("invalid_argument"));

    let unknown = call(&host, "brain.status", json!({"character_id": "not-a-profile"}));
    assert_eq!(unknown["ok"], json!(false));
    assert_eq!(unknown["error"]["code"], json!("invalid_argument"));

    let mismatch: Value = serde_json::from_str(&host.handle(
        &json!({
            "protocol_version": 1,
            "request_id": "brain-scope-mismatch",
            "command": "brain.status",
            "character_id": "kira",
            "payload": {"character_id": "ren"}
        }).to_string(),
    )).unwrap();
    assert_eq!(mismatch["ok"], json!(false));
    assert_eq!(mismatch["error"]["code"], json!("invalid_request"));

    host.close();
    runtime.shutdown();
}

#[test]
fn host_brain_reads_reflection_mode_from_the_rust_settings_owner() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(
        dir.path().join("settings.json"),
        json!({"settings_version":11,"brain_reflection":"off"}).to_string(),
    )
    .unwrap();
    let legacy_brain_path = dir.path().join("kira_brain_state.json");
    let legacy_brain_bytes = br#"{"turn":0,"hint":null,"sigs":[],"reflect":{"last":0,"hour":[]},"writer":{"last_run":0,"next_try":0}}"#;
    std::fs::write(&legacy_brain_path, legacy_brain_bytes).unwrap();

    let mut config = headless_host_config(dir.path().to_path_buf());
    let (fake, vault) = fake_gemini();
    config.gemini_url = fake.url.clone();
    config.credential_vault = Some(vault);
    let (host, mut runtime) = Host::start(config).unwrap();
    let session = call(&host, "session.create", json!({"character_id":"kira"}))
        ["payload"]["session_id"]
        .as_str()
        .unwrap()
        .to_owned();
    let conversation = call(
        &host,
        "chat.create_conversation",
        json!({"character_id":"kira"}),
    )["payload"]["conversation_id"]
        .as_str()
        .unwrap()
        .to_owned();
    let activated = call(
        &host,
        "session.activate",
        json!({
            "session_id":session,
            "character_id":"kira",
            "conversation_id":conversation
        }),
    );
    assert_eq!(activated["ok"], json!(true), "{activated}");

    let submitted = call(
        &host,
        "chat.submit_message",
        json!({"session_id":session,"character_id":"kira","text":"سلام"}),
    );
    assert_eq!(submitted["ok"], json!(true), "{submitted}");

    let events = wait_for_events(&host, Duration::from_secs(10), |events| {
        events.iter().any(|event| event["event_type"] == "request_completed")
    });
    assert!(
        events.iter().any(|event| event["event_type"] == "request_completed"),
        "Chat turn should complete through the Host"
    );

    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|duration| duration.as_secs_f64())
        .unwrap_or(0.0);
    let shadow_repository = kira_app::brain_state_store::BrainStateRepository::new_shadow(dir.path());
    let state = shadow_repository
        .load(kira_core::CharacterId::new("kira").unwrap(), now)
        .unwrap()
        .state;
    assert_eq!(
        std::fs::read(&legacy_brain_path).unwrap(),
        legacy_brain_bytes,
        "the active Python-owned canonical Brain file must remain byte-for-byte unchanged"
    );
    assert!(
        shadow_repository
            .storage_path_for(&kira_core::CharacterId::new("kira").unwrap())
            .is_file(),
        "Rust Host state must be persisted only in its separate shadow file"
    );
    assert_eq!(state.turn, 1, "Reflection=off still advances completed-turn state");
    assert!(state.hint.is_none(), "Reflection=off must not create a prompt hint");

    host.close();
    runtime.shutdown();
}

#[test]
fn cloud_route_is_not_used_under_local_only() {
    let dir = tempfile::tempdir().unwrap();
    let mut cfg = headless_host_config(dir.path().to_path_buf());
    cfg.network_policy = Some("local_only".into());
    cfg.ollama_url = "http://127.0.0.1:1".into();
    cfg.gemini_url = "http://127.0.0.1:1".into();
    let (h, mut rt) = Host::start(cfg).unwrap();
    let sid = call(&h, "session.create", json!({"character_id": "kira"}))["payload"]["session_id"]
        .as_str()
        .unwrap()
        .to_string();
    let conv = call(
        &h,
        "chat.create_conversation",
        json!({"character_id": "kira"}),
    )["payload"]["conversation_id"]
        .as_str()
        .unwrap()
        .to_string();
    call(
        &h,
        "session.activate",
        json!({"session_id": sid, "character_id": "kira", "conversation_id": conv}),
    );
    call(
        &h,
        "chat.submit_message",
        json!({"session_id": sid, "character_id": "kira", "text": "x"}),
    );
    let events = wait_for_events(&h, Duration::from_secs(10), |events| {
        events.iter().any(|e| e["event_type"] == "request_failed")
    });
    // The production planner offers only the Google route. local_only excludes that route,
    // so the request fails before any provider (especially Gemini) is contacted.
    let failed = events
        .iter()
        .find(|e| e["event_type"] == "request_failed")
        .expect("failed");
    assert_eq!(failed["payload"]["code"], json!("no_route"));
    rt.shutdown();
}

#[test]
fn stdio_daemon_answers_requests_and_rejects_garbage() {
    let dir = tempfile::tempdir().unwrap();
    let mut child = Command::new(env!("CARGO_BIN_EXE_kira-hostd"))
        .arg(dir.path())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let mut stdin = child.stdin.take().unwrap();
    writeln!(
        stdin,
        "{}",
        json!({"protocol_version":1,"request_id":"a","command":"character.list","payload":{}})
    )
    .unwrap();
    writeln!(stdin, "garbage").unwrap();
    drop(stdin);
    let lines: Vec<Value> = BufReader::new(child.stdout.take().unwrap())
        .lines()
        .map_while(Result::ok)
        .map(|l| serde_json::from_str(&l).unwrap())
        .collect();
    assert!(child.wait().unwrap().success());
    assert_eq!(lines[0]["payload"]["characters"][0]["id"], json!("kira"));
    assert_eq!(lines[1]["error"]["code"], json!("invalid_request"));

    let crash_records: Vec<Value> = BufReader::new(child.stderr.take().unwrap())
        .lines()
        .map_while(Result::ok)
        .filter_map(|line| serde_json::from_str(&line).ok())
        .collect();
    let event_worker_exit = crash_records
        .iter()
        .find(|record| {
            record["kind"] == "native_worker_exit" && record["worker_name"] == "host_event_drainer"
        })
        .expect("event-drain worker exit evidence");
    assert_eq!(event_worker_exit["exit_code"], json!(0));
    assert_eq!(event_worker_exit["payload_kind"], json!("none"));
}

#[test]
fn host_startup_health_handshake_follows_runtime_lifecycle() {
    use kira_host::startup_health::StartupHealthPhase;

    let directory = tempfile::tempdir().expect("temporary host data directory");
    let (host, mut runtime) =
        Host::start(headless_host_config(directory.path().to_path_buf())).expect("Host start");
    let health = host.startup_health_handle();

    assert_eq!(
        health.phase().expect("startup health phase"),
        StartupHealthPhase::Ready
    );
    assert!(!health
        .mark_healthy()
        .expect("healthy acknowledgement without launcher guard"));
    assert_eq!(
        health.phase().expect("healthy phase"),
        StartupHealthPhase::Healthy
    );
    assert!(
        health.mark_healthy().is_err(),
        "healthy acknowledgement must be one-shot"
    );

    host.close();
    runtime.shutdown();

    assert_eq!(
        health.phase().expect("runtime-stopped phase"),
        StartupHealthPhase::HealthyRuntimeStopped
    );
    assert!(!health
        .mark_clean_shutdown()
        .expect("clean shutdown without launcher guard"));
    assert_eq!(
        health.phase().expect("closed phase"),
        StartupHealthPhase::Closed
    );
    assert!(
        health.mark_clean_shutdown().is_err(),
        "clean shutdown acknowledgement must be one-shot"
    );
}

#[test]
fn host_wires_a_bounded_jsonl_crash_evidence_file_sink() {
    let directory = tempfile::tempdir().expect("temporary host data directory");
    let evidence_path = directory.path().join("crash-evidence.jsonl");
    let file = std::fs::OpenOptions::new()
        .create_new(true)
        .read(true)
        .append(true)
        .open(&evidence_path)
        .expect("create test evidence file");
    let sink = std::sync::Arc::new(
        kira_host::crash_evidence_file::JsonlCrashEvidenceFileSink::new(file, 1024 * 1024)
            .expect("bounded JSONL sink"),
    );
    let (host, mut runtime) =
        Host::start_with_crash_evidence_sink(headless_host_config(directory.path().to_path_buf()), sink)
            .expect("Host start with file sink");

    assert_eq!(
        host.crash_evidence_handle()
            .try_record_worker_exit("test_native_worker", Some(0))
            .expect("record worker exit"),
        true
    );
    host.close();
    runtime.shutdown();

    let contents = std::fs::read_to_string(&evidence_path).expect("read evidence");
    let record: Value = serde_json::from_str(contents.lines().next().expect("one record"))
        .expect("valid JSONL record");
    assert_eq!(record["kind"], "native_worker_exit");
    assert_eq!(record["worker_name"], "test_native_worker");
    assert_eq!(record["exit_code"], 0);
    assert_eq!(record["payload_kind"], "none");
}

#[test]
fn turn_attachments_are_kept_per_turn_and_scoped_to_the_session() {
    let dir = tempfile::tempdir().unwrap();
    let mut cfg = headless_host_config(dir.path().to_path_buf());
    let (fake, vault) = fake_gemini();
    cfg.gemini_url = fake.url.clone();
    cfg.credential_vault = Some(vault);
    let (h, mut rt) = Host::start(cfg).unwrap();
    let sid = call(&h, "session.create", json!({"character_id": "kira"}))["payload"]["session_id"]
        .as_str()
        .unwrap()
        .to_string();
    let conv = call(
        &h,
        "chat.create_conversation",
        json!({"character_id": "kira"}),
    )["payload"]["conversation_id"]
        .as_str()
        .unwrap()
        .to_string();
    call(
        &h,
        "session.activate",
        json!({"session_id": sid, "character_id": "kira", "conversation_id": conv}),
    );
    let sub = call(
        &h,
        "chat.submit_message",
        json!({"session_id": sid, "character_id": "kira", "text": "look",
               "attachments": [{"kind": "text", "name": "a.txt", "text": "hello"}]}),
    );
    let turn = sub["payload"]["request_id"].as_str().unwrap().to_string();
    // Attachment persistence happens when the worker durably saves the user turn.
    // Wait for that lifecycle event instead of racing the asynchronous worker.
    let events = wait_for_events(&h, Duration::from_secs(2), |events| {
        events.iter().any(|event| {
            event["event_type"] == "message_saved" && event["payload"]["request_id"] == turn
        })
    });
    assert!(
        events.iter().any(|event| {
            event["event_type"] == "message_saved" && event["payload"]["request_id"] == turn
        }),
        "submitted turn should be durably saved before reading attachments"
    );
    let got = call(
        &h,
        "chat.get_turn_attachments",
        json!({"session_id": sid, "character_id": "kira", "conversation_id": conv, "turn_id": turn}),
    );
    assert_eq!(got["payload"]["attachments"][0]["name"], "a.txt", "{got}");
    let other = call(
        &h,
        "chat.get_turn_attachments",
        json!({"session_id": sid, "character_id": "kira", "conversation_id": conv, "turn_id": "nope"}),
    );
    assert_eq!(other["payload"]["attachments"], json!([]));
    h.close();
    rt.shutdown();
}

#[test]
fn a_user_added_local_route_is_registered_but_not_admitted_by_chat_planner() {
    let dir = tempfile::tempdir().unwrap();
    let mut cfg = headless_host_config(dir.path().to_path_buf());
    cfg.ollama_url = "http://127.0.0.1:1".into(); // built-in local route is unreachable
    cfg.network_policy = Some("local_only".into());
    cfg.credential_vault = Some(kira_host::credential_vault::VaultHandle(std::sync::Arc::new(
        kira_host::credential_vault::MemoryCredentialVault::new(),
    )));
    let (h, mut rt) = Host::start(cfg).unwrap();

    let added = call(
        &h,
        "providers.add_provider",
        json!({
            "label": "Mine",
            "base_url": "http://127.0.0.1:2",
            "local": true,
            "first_model": "m1"
        }),
    );
    assert_eq!(added["ok"], json!(true), "{added}");
    let provider_id = added["payload"]["provider_id"]
        .as_str()
        .unwrap()
        .to_owned();
    let route_id = format!("{provider_id}/m1");

    let set = call(
        &h,
        "providers.set_manual_route",
        json!({"route_id": route_id}),
    );
    assert_eq!(set["ok"], json!(true), "{set}");

    let routes = call(&h, "providers.get_routes", json!({}));
    assert_eq!(routes["ok"], json!(true), "{routes}");
    assert_eq!(routes["payload"]["manual_route_id"], json!(route_id));
    assert!(
        routes["payload"]["routes"]
            .as_array()
            .is_some_and(|items| items.iter().any(|item| {
                item["route_id"] == route_id && item["built_in"] == json!(false)
            })),
        "the user-added route should remain registered and visible: {routes}"
    );

    let sid = call(&h, "session.create", json!({"character_id": "kira"}))["payload"]
        ["session_id"]
        .as_str()
        .unwrap()
        .to_owned();
    let conv = call(
        &h,
        "chat.create_conversation",
        json!({"character_id": "kira"}),
    )["payload"]["conversation_id"]
        .as_str()
        .unwrap()
        .to_owned();
    let activated = call(
        &h,
        "session.activate",
        json!({"session_id": sid, "character_id": "kira", "conversation_id": conv}),
    );
    assert_eq!(activated["ok"], json!(true), "{activated}");

    let submitted = call(
        &h,
        "chat.submit_message",
        json!({"session_id": sid, "character_id": "kira", "text": "salam"}),
    );
    assert_eq!(submitted["ok"], json!(true), "{submitted}");
    let request_id = submitted["payload"]["request_id"]
        .as_str()
        .unwrap()
        .to_owned();

    // The current Host planner admits only the built-in Google route. A manually selected
    // custom route remains visible in Settings but cannot widen that authorization boundary.
    let events = wait_for_events(&h, Duration::from_secs(5), |events| {
        events.iter().any(|event| {
            event["event_type"] == "request_failed"
                && event["payload"]["request_id"] == request_id
        })
    });
    assert!(
        events.iter().any(|event| {
            event["event_type"] == "request_failed"
                && event["payload"]["request_id"] == request_id
                && event["payload"]["code"] == "no_route"
        }),
        "custom route must not bypass the Host planner allowlist: {events:?}"
    );

    // A terminal event is published only after the request registry and session ownership
    // are cleaned up. Host::close then joins the tracked worker before Runtime teardown.
    let activity = call(&h, "chat.activity_snapshot", json!({}));
    assert_eq!(activity["payload"]["active"], json!([]), "{activity}");

    h.close();
    rt.shutdown();
    // Drop Host-owned handles before the Runtime releases its service owners.
    drop(h);
    drop(rt);
}
#[test]
fn coding_stop_is_scoped_to_a_real_session() {
    let dir = tempfile::tempdir().unwrap();
    let (h, mut rt) = Host::start(headless_host_config(dir.path().to_path_buf())).unwrap();
    let bad = call(
        &h,
        "coding.stop",
        json!({"session_id": "nope", "character_id": "kira"}),
    );
    assert_eq!(bad["ok"], json!(false), "{bad}");
    let sid = call(&h, "session.create", json!({"character_id": "kira"}))["payload"]["session_id"]
        .as_str()
        .unwrap()
        .to_string();
    let ok = call(
        &h,
        "coding.stop",
        json!({"session_id": sid, "character_id": "kira"}),
    );
    assert_eq!(ok["payload"]["stopped"], json!(0), "{ok}");
    assert_eq!(ok["payload"]["result"], json!(false), "{ok}");
    h.close();
    rt.shutdown();
}

#[test]
fn activity_snapshot_lists_only_live_requests() {
    let dir = tempfile::tempdir().unwrap();
    let (h, mut rt) = Host::start(headless_host_config(dir.path().to_path_buf())).unwrap();
    let idle = call(&h, "chat.activity_snapshot", json!({}));
    assert_eq!(idle["payload"]["active"], json!([]), "{idle}");
    h.close();
    rt.shutdown();
}

#[test]
fn turn_attachments_survive_a_restart() {
    let dir = tempfile::tempdir().unwrap();
    let (fake, vault) = fake_gemini();
    let start = || {
        let mut cfg = headless_host_config(dir.path().to_path_buf());
        cfg.gemini_url = fake.url.clone();
        cfg.credential_vault = Some(vault.clone());
        Host::start(cfg).unwrap()
    };
    let (h1, mut rt1) = start();
    let sid = call(&h1, "session.create", json!({"character_id": "kira"}))["payload"]["session_id"]
        .as_str().unwrap().to_string();
    let conv = call(&h1, "chat.create_conversation", json!({"character_id": "kira"}))["payload"]["conversation_id"]
        .as_str().unwrap().to_string();
    call(&h1, "session.activate", json!({"session_id": sid, "character_id": "kira", "conversation_id": conv}));
    let sub = call(&h1, "chat.submit_message", json!({"session_id": sid, "character_id": "kira", "text": "look",
        "attachments": [{"kind": "text", "name": "a.txt", "text": "hello"}]}));
    let turn = sub["payload"]["request_id"].as_str().unwrap().to_string();
    let saved = wait_for_events(&h1, Duration::from_secs(5), |events| {
        events.iter().any(|event| {
            event["event_type"] == "message_saved"
                && event["payload"]["request_id"] == turn
        })
    });
    assert!(
        saved.iter().any(|event| {
            event["event_type"] == "message_saved"
                && event["payload"]["request_id"] == turn
        }),
        "user turn was not durably saved before restart: {saved:?}"
    );
    h1.close();
    rt1.shutdown();
    drop(h1);
    // shutdown() stops services but the Runtime still owns them and their durable stores.
    // Drop the Runtime itself before opening the same database directory again.
    drop(rt1);

    let (h2, mut rt2) = start();
    let sid = call(&h2, "session.create", json!({"character_id": "kira"}))["payload"]["session_id"]
        .as_str().unwrap().to_string();
    let got = call(&h2, "chat.get_turn_attachments",
        json!({"session_id": sid, "character_id": "kira", "conversation_id": conv, "turn_id": turn}));
    assert_eq!(got["payload"]["attachments"][0]["name"], "a.txt", "{got}");
    let other = call(&h2, "chat.get_turn_attachments",
        json!({"session_id": sid, "character_id": "ren", "conversation_id": conv, "turn_id": turn}));
    assert_eq!(other["payload"]["attachments"], json!([]));
    h2.close();
    rt2.shutdown();
}

#[test]
fn host_installs_bounded_jsonl_telemetry_and_crash_sinks_together() {
    use std::fs::OpenOptions;
    use std::time::Duration;

    let directory = tempfile::tempdir().expect("temporary host data directory");
    let crash_path = directory.path().join("crash-evidence.jsonl");
    let telemetry_path = directory.path().join("telemetry.jsonl");
    let startup_error_path = directory.path().join("startup-error.log");
    let open_sink = |path: &std::path::Path| {
        OpenOptions::new()
            .create_new(true)
            .read(true)
            .append(true)
            .open(path)
            .expect("create exclusive diagnostics sink")
    };
    let (host, mut runtime) = Host::start_with_file_sinks(
        headless_host_config(directory.path().to_path_buf()),
        open_sink(&crash_path),
        open_sink(&telemetry_path),
        Some(open_sink(&startup_error_path)),
        1024 * 1024,
    )
    .expect("start Host with both durable sinks");

    kira_app::telemetry_runtime::record(kira_core::telemetry::RuntimeEvent {
        component: "host_test".to_owned(),
        operation: "startup".to_owned(),
        status: "ok".to_owned(),
        duration_ms: Some(1.0),
        trace_id: None,
        details: vec![("api_key".to_owned(), "must-not-persist-this-secret".to_owned())],
    });
    assert!(
        kira_app::telemetry_runtime::flush(Duration::from_secs(2)),
        "telemetry worker should persist the queued event before timeout"
    );
    assert_eq!(
        host.crash_evidence_handle()
            .try_record_worker_exit("host_test_worker", Some(0))
            .expect("queue deterministic crash evidence"),
        true
    );

    host.close();
    runtime.shutdown();

    let telemetry = std::fs::read_to_string(&telemetry_path).expect("read telemetry JSONL");
    let records = telemetry
        .lines()
        .map(|line| serde_json::from_str::<Value>(line).expect("valid telemetry record"))
        .collect::<Vec<_>>();
    assert!(
        records.iter().any(|record| {
            record["component"] == "host_test" && record["operation"] == "startup"
        }),
        "the host test event must be durably persisted"
    );
    assert!(!telemetry.contains("must-not-persist-this-secret"));
    assert!(telemetry.contains("[REDACTED]"));
    let crash = std::fs::read_to_string(&crash_path).expect("read Crash Evidence JSONL");
    let crash_records = crash
        .lines()
        .map(|line| serde_json::from_str::<Value>(line).expect("valid Crash Evidence record"))
        .collect::<Vec<_>>();
    assert!(crash_records.iter().any(|record| {
        record["kind"] == "native_worker_exit"
            && record["worker_name"] == "host_test_worker"
            && record["exit_code"] == 0
    }), "the deterministic host test worker exit should be durably recorded");
}


#[test]
fn host_registers_every_command_in_the_canonical_ipc_schema() {
    let dir = tempfile::tempdir().expect("temporary host data directory");
    let (host, mut runtime) =
        Host::start(headless_host_config(dir.path().to_path_buf())).expect("Host start");

    let missing = host.unimplemented();
    assert!(missing.is_empty(), "commands without Host handlers: {missing:?}");

    host.close();
    runtime.shutdown();
}

#[test]
fn project_commands_are_scoped_to_the_kira_character() {
    let dir = tempfile::tempdir().expect("temporary host data directory");
    let (host, mut runtime) =
        Host::start(headless_host_config(dir.path().to_path_buf())).expect("Host start");

    let allowed: Value = serde_json::from_str(&host.handle(
        &json!({
            "protocol_version": 1,
            "request_id": "project-kira",
            "command": "project.list",
            "character_id": "kira",
            "payload": {}
        }).to_string(),
    )).expect("project list response");
    assert_eq!(allowed["ok"], json!(true), "{allowed}");

    let denied: Value = serde_json::from_str(&host.handle(
        &json!({
            "protocol_version": 1,
            "request_id": "project-mika",
            "command": "project.list",
            "character_id": "mika",
            "payload": {}
        }).to_string(),
    )).expect("project scope response");
    assert_eq!(denied["ok"], json!(false), "{denied}");
    assert_eq!(denied["error"]["code"], json!("unauthorized"));

    host.close();
    runtime.shutdown();
}
