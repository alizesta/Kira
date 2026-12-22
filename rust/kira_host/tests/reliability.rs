use kira_host::bootstrap::{Host, HostConfig};
use serde_json::{json, Value};
use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpListener;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

static NEXT_REQUEST: AtomicU64 = AtomicU64::new(1);

fn call(host: &Host, command: &str, payload: Value) -> Value {
    let request = json!({
        "protocol_version": 1,
        "request_id": format!("krp029-{}-{}", command, NEXT_REQUEST.fetch_add(1, Ordering::Relaxed)),
        "command": command,
        "payload": payload
    });
    serde_json::from_str(&host.handle(&request.to_string()))
        .expect("Host returns a JSON response")
}

struct FakeGeminiServer {
    url: String,
    accepted: Arc<(Mutex<bool>, Condvar)>,
    stop: Arc<AtomicBool>,
    worker: Option<std::thread::JoinHandle<()>>,
    credential_vault: kira_host::credential_vault::VaultHandle,
}

impl FakeGeminiServer {
    fn wait_accepted(&self, timeout: Duration) -> bool {
        let (lock, ready) = &*self.accepted;
        let guard = lock.lock().unwrap_or_else(|p| p.into_inner());
        let (guard, _) = ready
            .wait_timeout_while(guard, timeout, |accepted| !*accepted)
            .unwrap_or_else(|p| p.into_inner());
        *guard
    }

    fn start(responses: Vec<&'static str>, delay: Duration) -> Self {
        assert!(!responses.is_empty(), "fake Gemini needs at least one response");
        let listener = TcpListener::bind("127.0.0.1:0").expect("fake Gemini listener");
        listener
            .set_nonblocking(true)
            .expect("nonblocking fake listener");
        let url = format!("http://{}", listener.local_addr().expect("listener address"));
        let accepted = Arc::new((Mutex::new(false), Condvar::new()));
        let server_accepted = Arc::clone(&accepted);
        let stop = Arc::new(AtomicBool::new(false));
        let server_stop = Arc::clone(&stop);
        let worker = std::thread::spawn(move || {
            let mut request_index = 0usize;
            while !server_stop.load(Ordering::Acquire) {
                match listener.accept() {
                    Ok((connection, _)) => {
                        let _ = connection.set_read_timeout(Some(Duration::from_secs(2)));
                        let _ = connection.set_write_timeout(Some(Duration::from_secs(2)));
                        let mut reader = BufReader::new(connection);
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
                        if content_length > 1_048_576 {
                            continue;
                        }
                        let mut request_body = vec![0u8; content_length];
                        if !request_body.is_empty()
                            && reader.read_exact(&mut request_body).is_err()
                        {
                            continue;
                        }
                        *server_accepted.0.lock().unwrap_or_else(|p| p.into_inner()) = true;
                        server_accepted.1.notify_all();
                        if !delay.is_zero() {
                            std::thread::sleep(delay);
                        }
                        let body = responses[request_index.min(responses.len() - 1)];
                        request_index = request_index.saturating_add(1);
                        let response = format!(
                            "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                            body.len(),
                            body
                        );
                        let _ = reader.get_mut().write_all(response.as_bytes());
                        let _ = reader.get_mut().flush();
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
            .expect("Google key slot 1");
        kira_app::credentials::CredentialVault::store(
            &vault,
            &marker,
            kira_app::credentials::SecretBytes::new(b"KIRA_GOOGLE_KEYSET_V1".to_vec())
                .expect("Google keyset marker"),
        )
        .expect("store Google keyset marker");
        kira_app::credentials::CredentialVault::store(
            &vault,
            &slot,
            kira_app::credentials::SecretBytes::new(b"fake-google-key".to_vec())
                .expect("fake Google key"),
        )
        .expect("store fake Google key");
        Self {
            url,
            accepted,
            stop,
            worker: Some(worker),
            credential_vault: kira_host::credential_vault::VaultHandle(Arc::new(vault)),
        }
    }
}

impl Drop for FakeGeminiServer {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

fn fake_gemini(body: &'static str, delay: Duration) -> FakeGeminiServer {
    FakeGeminiServer::start(vec![body], delay)
}

fn fail_once_then_succeed_gemini() -> FakeGeminiServer {
    FakeGeminiServer::start(
        vec![
            "data: {\"error\":{\"code\":503,\"message\":\"temporary provider failure\"}}\n\n",
            "data: {\"error\":{\"code\":503,\"message\":\"temporary provider failure\"}}\n\n",
            "data: {\"candidates\":[{\"content\":{\"parts\":[{\"text\":\"recovered\"}]},\"finishReason\":\"STOP\"}]}\n\n",
        ],
        Duration::from_millis(400),
    )
}

fn create_active_session(host: &Host, character: &str) -> (String, String) {
    let session = call(host, "session.create", json!({"character_id": character}));
    assert_eq!(session["ok"], true, "{session}");
    let session_id = session["payload"]["session_id"]
        .as_str()
        .expect("session id")
        .to_owned();
    let conversation = call(
        host,
        "chat.create_conversation",
        json!({"character_id": character, "title": format!("{character} KRP-029 soak")}),
    );
    assert_eq!(conversation["ok"], true, "{conversation}");
    let conversation_id = conversation["payload"]["conversation_id"]
        .as_str()
        .expect("conversation id")
        .to_owned();
    let activated = call(
        host,
        "session.activate",
        json!({
            "character_id": character,
            "session_id": session_id,
            "conversation_id": conversation_id
        }),
    );
    assert_eq!(activated["ok"], true, "{activated}");
    (session_id, conversation_id)
}

#[derive(Debug)]
struct ProcessMemorySample {
    resident_bytes: u64,
    peak_resident_bytes: u64,
    private_bytes: u64,
}

#[cfg(target_os = "linux")]
fn process_memory_sample() -> Option<ProcessMemorySample> {
    let status = std::fs::read_to_string("/proc/self/status").ok()?;
    let kib = |key: &str| -> Option<u64> {
        status
            .lines()
            .find(|line| line.starts_with(key))?
            .split_whitespace()
            .nth(1)?
            .parse::<u64>()
            .ok()
            .map(|value| value.saturating_mul(1024))
    };
    Some(ProcessMemorySample {
        resident_bytes: kib("VmRSS:")?,
        peak_resident_bytes: kib("VmHWM:")?,
        private_bytes: kib("RssAnon:")?,
    })
}

#[cfg(windows)]
fn process_memory_sample() -> Option<ProcessMemorySample> {
    let script = format!(
        "$p=Get-Process -Id {}; [pscustomobject]@{{resident_bytes=$p.WorkingSet64; peak_resident_bytes=$p.PeakWorkingSet64; private_bytes=$p.PrivateMemorySize64}} | ConvertTo-Json -Compress",
        std::process::id()
    );
    let mut child = std::process::Command::new("powershell.exe")
        .args(["-NoProfile", "-NonInteractive", "-Command", &script])
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::null())
        .spawn()
        .ok()?;
    let deadline = Instant::now() + Duration::from_secs(10);
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) if Instant::now() < deadline => {
                // Std has no timed child wait; bounded poll of the external sampler process.
                std::thread::sleep(Duration::from_millis(10));
            }
            Ok(None) | Err(_) => {
                let _ = child.kill();
                let _ = child.wait();
                return None;
            }
        }
    };
    if !status.success() {
        return None;
    }
    let mut stdout = Vec::new();
    child.stdout.take()?.read_to_end(&mut stdout).ok()?;
    let value: Value = serde_json::from_slice(&stdout).ok()?;
    Some(ProcessMemorySample {
        resident_bytes: value["resident_bytes"].as_u64()?,
        peak_resident_bytes: value["peak_resident_bytes"].as_u64()?,
        private_bytes: value["private_bytes"].as_u64()?,
    })
}

#[cfg(not(any(target_os = "linux", windows)))]
fn process_memory_sample() -> Option<ProcessMemorySample> {
    None
}

fn percentile(mut samples: Vec<Duration>, percentile: usize) -> Duration {
    samples.sort_unstable();
    let index = ((samples.len() - 1) * percentile.min(100)) / 100;
    samples[index]
}

#[test]
fn host_streaming_latency_and_long_session_soak_stay_bounded() {
    const TURNS: usize = 50;
    let directory = tempfile::tempdir().expect("temporary host data directory");
    let body = concat!(
        "data: {\"candidates\":[{\"content\":{\"parts\":[{\"text\":\"stream-\"}]}}]}\n\n",
        "data: {\"candidates\":[{\"content\":{\"parts\":[{\"text\":\"ok\"}]},\"finishReason\":\"STOP\"}]}\n\n"
    );
    let fake_server = fake_gemini(body, Duration::ZERO);
    let mut config = HostConfig::new(directory.path().to_path_buf());
    config.gemini_url = fake_server.url.clone();
    config.credential_vault = Some(fake_server.credential_vault.clone());
    config.network_policy = Some("cloud_permitted".into());
    config.news_offline = true;
    let startup_started = Instant::now();
    let (host, mut runtime) = Host::start(config).expect("Host starts");
    let startup = startup_started.elapsed();
    let (session_id, conversation_id) = create_active_session(&host, "kira");
    let mut command_samples = Vec::with_capacity(200);
    for _ in 0..200 {
        let command_started = Instant::now();
        let response = call(&host, "session.list", json!({}));
        assert_eq!(response["ok"], true, "{response}");
        command_samples.push(command_started.elapsed());
    }
    let memory_before = process_memory_sample();

    let mut first_chunk_samples = Vec::with_capacity(TURNS);
    let mut total_samples = Vec::with_capacity(TURNS);
    for turn in 0..TURNS {
        let marker = format!("KRP029-SOAK-{turn:03}");
        let started = Instant::now();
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
        assert_eq!(submitted["ok"], true, "{submitted}");
        let request_id = submitted["payload"]["request_id"]
            .as_str()
            .expect("request id")
            .to_owned();

        let mut first_chunk = None;
        let mut completed = false;
        let deadline = Instant::now() + Duration::from_secs(8);
        while Instant::now() < deadline && !completed {
            let remaining = deadline.saturating_duration_since(Instant::now());
            for line in host.drain_events_wait("krp029-stream-soak", remaining.min(Duration::from_millis(250))) {
                if let Ok(event) = serde_json::from_str::<Value>(&line) {
                    if event["payload"]["request_id"] == request_id
                        && event["event_type"] == "stream_chunk_received"
                        && first_chunk.is_none()
                    {
                        first_chunk = Some(started.elapsed());
                    }
                    if event["payload"]["request_id"] == request_id
                        && event["event_type"] == "request_completed"
                    {
                        assert_eq!(event["payload"]["content"], "stream-ok");
                        completed = true;
                    }
                    assert_ne!(
                        event["event_type"],
                        "request_failed",
                        "unexpected Chat failure: {event}"
                    );
                }
            }
        }
        assert!(completed, "turn {turn} did not complete");
        first_chunk_samples.push(first_chunk.expect("at least one streamed chunk"));
        total_samples.push(started.elapsed());
    }

    let history = call(
        &host,
        "chat.get_messages",
        json!({"character_id": "kira", "conversation_id": conversation_id, "limit": 200}),
    );
    assert_eq!(history["ok"], true, "{history}");
    let messages = history["payload"]["messages"]
        .as_array()
        .expect("soak transcript");
    assert_eq!(messages.len(), TURNS * 2, "each turn persists user and assistant messages");

    let command_p95 = percentile(command_samples, 95);
    let first_p95 = percentile(first_chunk_samples, 95);
    let total_p95 = percentile(total_samples, 95);
    let memory_after = process_memory_sample();
    #[cfg(any(target_os = "linux", windows))]
    {
        let before = memory_before.as_ref().expect("platform memory sampler returns a baseline");
        let after = memory_after.as_ref().expect("platform memory sampler returns a final sample");
        assert!(before.resident_bytes > 0 && after.resident_bytes > 0, "resident memory samples must be non-zero");
        assert!(before.peak_resident_bytes >= before.resident_bytes);
        assert!(after.peak_resident_bytes >= after.resident_bytes);
        assert!(before.private_bytes > 0 && after.private_bytes > 0, "private/anonymous memory samples must be non-zero");
    }

    assert!(startup < Duration::from_secs(5), "Host startup: {startup:?}");
    assert!(command_p95 < Duration::from_millis(50), "session.list p95: {command_p95:?}");
    assert!(first_p95 < Duration::from_secs(3), "first-chunk p95: {first_p95:?}");
    assert!(total_p95 < Duration::from_secs(5), "turn p95: {total_p95:?}");

    host.close();
    runtime.shutdown();
}

#[test]
fn host_provider_fault_releases_the_session_queue_for_the_next_request() {
    let directory = tempfile::tempdir().expect("temporary host data directory");
    let fake_server = fail_once_then_succeed_gemini();
    let mut config = HostConfig::new(directory.path().to_path_buf());
    config.gemini_url = fake_server.url.clone();
    config.credential_vault = Some(fake_server.credential_vault.clone());
    config.network_policy = Some("cloud_permitted".into());
    config.news_offline = true;
    config.max_pending = 1;
    let (host, mut runtime) = Host::start(config).expect("Host starts");
    let (session_id, conversation_id) = create_active_session(&host, "mika");

    let submit = |text: &str| {
        call(
            &host,
            "chat.submit_message",
            json!({
                "character_id": "mika",
                "session_id": session_id,
                "conversation_id": conversation_id,
                "text": text
            }),
        )
    };
    let first = submit("fault-injected-active");
    assert_eq!(first["ok"], true, "{first}");
    let first_id = first["payload"]["request_id"].as_str().expect("first request id").to_owned();

    assert!(
        fake_server.wait_accepted(Duration::from_secs(3)),
        "first request reached fault-injection provider"
    );

    let second = submit("request-after-provider-fault");
    assert_eq!(second["ok"], true, "{second}");
    assert_eq!(second["payload"]["status"], "queued");
    let second_id = second["payload"]["request_id"].as_str().expect("second request id").to_owned();

    let mut first_ended = false;
    let mut recovered = false;
    let mut started_next = false;
    let deadline = Instant::now() + Duration::from_secs(8);
    while Instant::now() < deadline && !recovered {
        let remaining = deadline.saturating_duration_since(Instant::now());
        for line in host.drain_events_wait("krp029-provider-fault", remaining.min(Duration::from_millis(250))) {
            if let Ok(event) = serde_json::from_str::<Value>(&line) {
                // a 503 may now be absorbed by a fallback model, so either terminal event is fine
                if event["payload"]["request_id"] == first_id
                    && matches!(event["event_type"].as_str(), Some("request_completed" | "request_failed"))
                {
                    first_ended = true;
                }
                // The failed route is cooling down, so the queued request may fail closed with
                // `no_route` instead of completing; either way it must start and end terminally.
                if event["payload"]["request_id"] == second_id && event["event_type"] == "request_started" {
                    started_next = true;
                }
                if event["payload"]["request_id"] == second_id
                    && matches!(event["event_type"].as_str(), Some("request_completed" | "request_failed"))
                {
                    recovered = true;
                }
            }
        }
    }
    assert!(first_ended, "the faulted first request must end terminally");
    assert!(started_next, "the queued request must start after the failed active request");
    assert!(recovered, "the queued request must reach a terminal state");

    host.close();
    runtime.shutdown();
}

#[test]
fn host_chat_queue_admission_is_bounded_per_session() {
    let directory = tempfile::tempdir().expect("temporary host data directory");
    let body = "data: {\"candidates\":[{\"content\":{\"parts\":[{\"text\":\"queued\"}]},\"finishReason\":\"STOP\"}]}\n\n";
    let fake_server = fake_gemini(body, Duration::from_millis(700));
    let mut config = HostConfig::new(directory.path().to_path_buf());
    config.gemini_url = fake_server.url.clone();
    config.credential_vault = Some(fake_server.credential_vault.clone());
    config.network_policy = Some("cloud_permitted".into());
    config.news_offline = true;
    config.max_pending = 2;
    let (host, mut runtime) = Host::start(config).expect("Host starts");
    let (session_id, conversation_id) = create_active_session(&host, "ren");

    let submit = |text: &str| {
        call(
            &host,
            "chat.submit_message",
            json!({
                "character_id": "ren",
                "session_id": session_id,
                "conversation_id": conversation_id,
                "text": text
            }),
        )
    };
    let first = submit("queue-active");
    assert_eq!(first["ok"], true, "{first}");
    let first_id = first["payload"]["request_id"].as_str().expect("first request id").to_owned();

    assert!(
        fake_server.wait_accepted(Duration::from_secs(3)),
        "first request reached fake provider"
    );

    let second = submit("queue-pending-1");
    let third = submit("queue-pending-2");
    let overflow = submit("queue-overflow");
    assert_eq!(second["ok"], true, "{second}");
    assert_eq!(second["payload"]["status"], "queued");
    assert_eq!(third["ok"], true, "{third}");
    assert_eq!(third["payload"]["status"], "queued");
    assert_eq!(overflow["ok"], false, "{overflow}");
    assert_eq!(overflow["error"]["code"], "rate_limited");

    let expected_ids = [
        first_id,
        second["payload"]["request_id"].as_str().expect("second request id").to_owned(),
        third["payload"]["request_id"].as_str().expect("third request id").to_owned(),
    ];
    let mut completed = Vec::new();
    let deadline = Instant::now() + Duration::from_secs(8);
    while Instant::now() < deadline && completed.len() < expected_ids.len() {
        let remaining = deadline.saturating_duration_since(Instant::now());
        for line in host.drain_events_wait("krp029-queue-bound", remaining.min(Duration::from_millis(250))) {
            if let Ok(event) = serde_json::from_str::<Value>(&line) {
                if event["event_type"] == "request_completed"
                    && expected_ids.iter().any(|id| event["payload"]["request_id"] == *id)
                {
                    completed.push(event["payload"]["request_id"].as_str().unwrap_or_default().to_owned());
                }
            }
        }
    }
    assert_eq!(completed.len(), expected_ids.len(), "all admitted requests drain in FIFO order");
    assert_eq!(completed, expected_ids.to_vec(), "per-session queue preserves FIFO order");

    host.close();
    runtime.shutdown();
}
