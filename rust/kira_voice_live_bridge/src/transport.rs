use super::{LiveAudioRuntime, OUTPUT_PACKET_SAMPLES};
use base64::{engine::general_purpose::STANDARD as BASE64, Engine as _};
use futures_util::{SinkExt, StreamExt};
use serde_json::{json, Value};
use std::collections::VecDeque;
use std::sync::{
    atomic::{AtomicBool, AtomicU64, Ordering},
    Arc, Mutex, MutexGuard,
};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use tokio::time::{interval, timeout, MissedTickBehavior};
use tokio_tungstenite::{
    connect_async_with_config,
    tungstenite::{protocol::WebSocketConfig, Message},
    MaybeTlsStream, WebSocketStream,
};
use tokio::net::TcpStream;
use zeroize::Zeroizing;
use kira_core::credentials::SecretLease;

const MAX_TOOL_RESPONSE_BYTES: usize = 256 * 1024;
const LIVE_WS_ENDPOINT: &str = "wss://generativelanguage.googleapis.com/ws/google.ai.generativelanguage.v1beta.GenerativeService.BidiGenerateContent";

/// Zeroizing, redacted owner for credential-derived strings held by the transport.
struct SecretString(Zeroizing<String>);

impl SecretString {
    fn new(value: String) -> Self {
        Self(Zeroizing::new(value))
    }

    fn as_str(&self) -> &str {
        self.0.as_str()
    }

    fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

impl std::fmt::Debug for SecretString {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str("SecretString([REDACTED])")
    }
}

const INPUT_PACKET_BYTES: usize = 640 * 2;
const OUTPUT_PACKET_BYTES: usize = OUTPUT_PACKET_SAMPLES * 2;
const MAX_VIDEO_BYTES: usize = 4 * 1024 * 1024;
const MAX_SERVER_MESSAGE_BYTES: usize = 8 * 1024 * 1024;
const EVENT_CAPACITY: usize = 64;
const CONNECT_TIMEOUT: Duration = Duration::from_secs(15);
const SETUP_TIMEOUT: Duration = Duration::from_secs(15);
const SEND_TIMEOUT: Duration = Duration::from_secs(2);
const MAX_RECONNECTS: u32 = 5;
const TURN_RESPONSE_TIMEOUT: Duration = Duration::from_secs(45);

type LiveWebSocket = WebSocketStream<MaybeTlsStream<TcpStream>>;

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

fn video_mime_type(image: &[u8]) -> Option<&'static str> {
    if image.len() < 8 || image.len() > MAX_VIDEO_BYTES {
        return None;
    }
    if image.starts_with(&[0xff, 0xd8]) && image.ends_with(&[0xff, 0xd9]) {
        Some("image/jpeg")
    } else if image.starts_with(&[0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a])
        && image.ends_with(&[b'I', b'E', b'N', b'D', 0xae, b'B', 0x60, 0x82])
    {
        Some("image/png")
    } else {
        None
    }
}

struct VideoFrame {
    mime_type: &'static str,
    bytes: Vec<u8>,
}

struct TransportControl {
    stopped: Arc<AtomicBool>,
    video: Mutex<Option<VideoFrame>>,
    tool_responses: Mutex<VecDeque<Value>>,
    events: Mutex<VecDeque<String>>,
    audio_shared: Arc<super::Shared>,
    startup_started: Instant,
    first_audio_recorded: AtomicBool,
    stable_session: AtomicBool,
    reconnect_delay_ms: AtomicU64,
    last_failure: Mutex<Option<String>>,
    /// Other key/setup pairs to move to when the current one runs out of quota.
    fallbacks: Mutex<VecDeque<(SecretLease, Value)>>,
    /// Latest finished turns, replayed to a session that starts without the previous context.
    history: Mutex<VecDeque<String>>,
}

impl TransportControl {
    fn new(
        audio_shared: Arc<super::Shared>,
        stopped: Arc<AtomicBool>,
        startup_started: Instant,
    ) -> Self {
        Self {
            stopped,
            video: Mutex::new(None),
            tool_responses: Mutex::new(VecDeque::new()),
            events: Mutex::new(VecDeque::with_capacity(EVENT_CAPACITY)),
            audio_shared,
            startup_started,
            first_audio_recorded: AtomicBool::new(false),
            stable_session: AtomicBool::new(false),
            reconnect_delay_ms: AtomicU64::new(0),
            last_failure: Mutex::new(None),
            fallbacks: Mutex::new(VecDeque::new()),
            history: Mutex::new(VecDeque::new()),
        }
    }

    fn event(&self, kind: &str, details: Value) {
        if matches!(kind, "fatal_error" | "reconnecting" | "session_reset") {
            // Already redacted by the callers (see safe_api_error).
            if let Some(reason) = details["message"].as_str().or_else(|| details["reason"].as_str()) {
                *lock(&self.last_failure) = Some(reason.chars().take(300).collect());
            }
        }
        if kind == "transcript" {
            if let (Some(role), Some(text)) = (details["role"].as_str(), details["text"].as_str()) {
                remember_turn(&mut lock(&self.history), role, text);
            }
        }
        let value = json!({"type": kind, "details": details});
        let mut events = lock(&self.events);
        if events.len() >= EVENT_CAPACITY {
            events.pop_front();
        }
        events.push_back(value.to_string());
    }

    fn drain_events(&self) -> Vec<String> {
        lock(&self.events).drain(..).collect()
    }

    fn queue_video(&self, image: &[u8]) -> bool {
        let Some(mime_type) = video_mime_type(image) else {
            return false;
        };
        if self.stopped.load(Ordering::Acquire) {
            return false;
        }
        *lock(&self.video) = Some(VideoFrame { mime_type, bytes: image.to_vec() });
        true
    }

    /// Queue a `toolResponse` for the live session. `functionResponses` must be a
    /// non-empty JSON array of `{id, name, response}` objects; anything else is rejected.
    fn queue_tool_response(&self, function_responses: &str) -> bool {
        if self.stopped.load(Ordering::Acquire) || function_responses.len() > MAX_TOOL_RESPONSE_BYTES {
            return false;
        }
        let Ok(Value::Array(items)) = serde_json::from_str::<Value>(function_responses) else {
            return false;
        };
        let well_formed = !items.is_empty()
            && items.len() <= 16
            && items.iter().all(|item| {
                item.get("id").and_then(Value::as_str).is_some_and(|id| !id.is_empty())
                    && item.get("name").and_then(Value::as_str).is_some_and(|name| !name.is_empty())
                    && item.get("response").is_some_and(Value::is_object)
            });
        if !well_formed {
            return false;
        }
        let mut queue = lock(&self.tool_responses);
        if queue.len() >= 32 {
            return false;
        }
        queue.push_back(json!({"toolResponse": {"functionResponses": items}}));
        true
    }

    fn take_tool_response(&self) -> Option<Value> {
        lock(&self.tool_responses).pop_front()
    }

    fn take_video(&self) -> Option<VideoFrame> {
        lock(&self.video).take()
    }

    fn clear_video(&self) {
        lock(&self.video).take();
    }

    fn interrupt(&self) -> Result<u64, String> {
        let epoch = &self.audio_shared.turn_epoch;
        let mut current = epoch.load(Ordering::Acquire);
        let next = loop {
            let next = current.checked_add(1)
                .ok_or_else(|| "Gemini Live playback epoch is exhausted".to_owned())?;
            match epoch.compare_exchange_weak(current, next, Ordering::AcqRel, Ordering::Acquire) {
                Ok(_) => break next,
                Err(actual) => current = actual,
            }
        };
        self.audio_shared.clear_output();
        Ok(next)
    }

    fn output_level(&self) -> f32 {
        f32::from_bits(self.audio_shared.output_level_bits.load(Ordering::Acquire))
    }
}

/// Receives non-blocking diagnostics measurements from the transport worker.
pub type LiveTelemetryObserver = Arc<dyn Fn(kira_core::telemetry::RuntimeEvent) + Send + Sync>;

pub struct GeminiLiveTransport {
    control: Arc<TransportControl>,
    worker: Option<JoinHandle<()>>,
}

impl GeminiLiveTransport {
    pub fn start(
        api_key: SecretLease,
        setup_payload: String,
        input_device: String,
        output_device: String,
        mic_gain: f32,
        output_gain: f32,
        warm_idle_timeout: Duration,
        startup_timeout: Duration,
        startup_stop: Arc<AtomicBool>,
        telemetry: LiveTelemetryObserver,
    ) -> Result<Self, String> {
        let startup_started = Instant::now();
        if api_key.as_str().map(|key| key.trim().is_empty()).unwrap_or(true) {
            return Err("Google API key is empty".to_owned());
        }
        if startup_stop.load(Ordering::Acquire) {
            return Err("Gemini Live startup was cancelled".to_owned());
        }
        let setup: Value = serde_json::from_str(&setup_payload)
            .map_err(|error| format!("Live setup JSON is invalid: {error}"))?;
        if setup.get("setup").and_then(Value::as_object).is_none() {
            return Err("Live setup payload must contain a top-level setup object".to_owned());
        }
        if startup_timeout.is_zero() {
            return Err("Gemini Live startup budget is exhausted".to_owned());
        }
        let startup_deadline = Instant::now() + startup_timeout;
        // Complete the authenticated WebSocket setup before opening audio devices. No media
        // is sent until setup completes and the audio runtime is handed to the session worker.
        let worker_stop = Arc::clone(&startup_stop);
        let worker_telemetry = Arc::clone(&telemetry);
        let (session_tx, session_rx) = tokio::sync::oneshot::channel();
        let (startup_result_tx, startup_result_rx) = std::sync::mpsc::sync_channel(1);
        let worker = thread::Builder::new()
            .name("kira-gemini-live-transport".to_owned())
            .spawn(move || {
                let executor = tokio::runtime::Builder::new_multi_thread()
                    .worker_threads(2)
                    .enable_all()
                    .build();
                let Ok(runtime_executor) = executor else {
                    let _ = startup_result_tx.send(Err(
                        "Could not initialize the Gemini Live async runtime".to_owned()
                    ));
                    return;
                };
                let prepared = runtime_executor.block_on(async {
                    let mut resume_handle = None;
                    let connect = async {
                        match api_key.as_str() {
                            Ok(key) => connect_live_session(
                                &worker_stop, key, &setup, &mut resume_handle, Some(startup_deadline),
                            ).await,
                            Err(_) => Err(SessionExit::Fatal(
                                "Gemini Live credential is not valid UTF-8".to_owned(),
                            )),
                        }
                    };
                    // Do not wait for the audio activation timeout after a failed
                    // initial handshake. The synchronous caller uses this failure to rotate
                    // to the next key/model; successful handshakes still wait for activation.
                    let initial_session = match connect.await {
                        Ok(socket) => {
                            let _ = startup_result_tx.send(Ok(()));
                            Ok(socket)
                        }
                        Err(exit) => {
                            let message = match exit {
                                SessionExit::Reconnect(message) | SessionExit::Fatal(message) => message,
                                SessionExit::Stopped => "Gemini Live startup was cancelled".to_owned(),
                            };
                            let _ = startup_result_tx.send(Err(message));
                            return None;
                        }
                    };
                    let activation_timeout = bounded_phase_timeout(
                        Instant::now(), Some(startup_deadline), warm_idle_timeout,
                    ).unwrap_or(Duration::ZERO);
                    let Some((audio, control)) = wait_for_activation(
                        session_rx, activation_timeout, &worker_stop,
                    ).await else {
                        if let Ok(socket) = initial_session {
                            let (mut writer, _reader) = socket.split();
                            let _ = send_message(&mut writer, Message::Close(None)).await;
                        }
                        return None;
                    };
                    Some((audio, control, initial_session, resume_handle))
                });
                let Some((audio, control, initial_session, resume_handle)) = prepared else {
                    return;
                };
                let worker_control = Arc::clone(&control);
                let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    runtime_executor.block_on(run_transport(
                        audio, Arc::clone(&control), api_key, setup,
                        initial_session, resume_handle, worker_telemetry,
                    ));
                }));
                if outcome.is_err() {
                    worker_control.event("fatal_error", json!({
                        "message": "Gemini Live transport worker panicked; audio runtime is being released"
                    }));
                }
                worker_control.stopped.store(true, Ordering::Release);
                worker_control.event("stopped", json!({}));
            })
            .map_err(|_| "Could not start Gemini Live transport worker".to_owned())?;

        if startup_stop.load(Ordering::Acquire) {
            drop(session_tx);
            let _ = worker.join();
            return Err("Gemini Live startup was cancelled".to_owned());
        }
        // Open audio while the authenticated WebSocket setup is in flight. This keeps
        // startup latency bounded by the slower of the two independent preparations.
        let runtime = match LiveAudioRuntime::open(
            &input_device, &output_device, mic_gain, output_gain, 1,
        ) {
            Ok(runtime) => runtime,
            Err(error) => {
                drop(session_tx);
                let _ = worker.join();
                return Err(error.to_string());
            }
        };
        if startup_stop.load(Ordering::Acquire) {
            drop(runtime);
            drop(session_tx);
            let _ = worker.join();
            return Err("Gemini Live startup was cancelled".to_owned());
        }
        let remaining_startup = bounded_phase_timeout(
            Instant::now(), Some(startup_deadline), startup_timeout,
        ).unwrap_or(Duration::ZERO);
        match startup_result_rx.recv_timeout(remaining_startup.saturating_add(Duration::from_secs(5))) {
            Ok(Ok(())) => {}
            Ok(Err(error)) => {
                drop(runtime);
                drop(session_tx);
                let _ = worker.join();
                return Err(error);
            }
            Err(_) => {
                drop(runtime);
                drop(session_tx);
                let _ = worker.join();
                return Err("Gemini Live initial handshake did not complete".to_owned());
            }
        }
        let control = Arc::new(TransportControl::new(
            Arc::clone(&runtime.shared), Arc::clone(&startup_stop), startup_started,
        ));
        if let Err(error) = session_tx.send((runtime, Arc::clone(&control))) {
            drop(error);
            let _ = worker.join();
            return Err("Gemini Live transport worker stopped during startup".to_owned());
        }
        Ok(Self { control, worker: Some(worker) })
    }

    pub fn send_video_frame(&self, image: &[u8]) -> bool {
        self.control.queue_video(image)
    }

    /// Why the last session ended or had to reconnect.
    pub fn last_failure(&self) -> Option<String> {
        lock(&self.control.last_failure).clone()
    }

    /// Key/setup pairs tried in order if the running one hits a limit mid-session.
    pub fn set_fallbacks(&self, fallbacks: Vec<(SecretLease, String)>) {
        let parsed = fallbacks
            .into_iter()
            .filter_map(|(key, setup)| Some((key, serde_json::from_str(&setup).ok()?)));
        lock(&self.control.fallbacks).extend(parsed);
    }

    pub fn clear_video_frame(&self) {
        self.control.clear_video();
    }

    /// Answer one or more model tool calls (`toolCall` events) in the live session.
    pub fn send_tool_response(&self, function_responses: &str) -> bool {
        self.control.queue_tool_response(function_responses)
    }

    pub fn drain_events(&self) -> Vec<String> {
        self.control.drain_events()
    }

    pub fn interrupt(&self) -> Result<u64, String> {
        self.control.interrupt()
    }

    pub fn output_level(&self) -> f32 {
        self.control.output_level()
    }

    pub fn stop(&mut self) {
        self.control.stopped.store(true, Ordering::Release);
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }

    pub fn is_stopped(&self) -> bool {
        self.control.stopped.load(Ordering::Acquire)
    }
}

impl Drop for GeminiLiveTransport {
    fn drop(&mut self) {
        self.stop();
    }
}

#[derive(Debug)]
enum SessionExit {
    Reconnect(String),
    Fatal(String),
    Stopped,
}

/// Running without a microphone or speaker is a supported state, although the
/// reason it reports reads like a device failure. It must not end the session.
fn is_fatal_audio_event(event: &str) -> bool {
    let unavailable_from_start = serde_json::from_str::<Value>(event)
        .is_ok_and(|value| value["type"] == "audio_unavailable");
    !unavailable_from_start
        && ["device lost", "device failure", "configuration failed", "could not initialize Live input framer"]
            .iter()
            .any(|needle| event.contains(needle))
}

const HISTORY_CHARS: usize = 8_000;

/// Keep the newest turns that fit in `HISTORY_CHARS`.
fn remember_turn(history: &mut VecDeque<String>, role: &str, text: &str) {
    let line: String = format!("{role}: {}", text.trim()).chars().take(HISTORY_CHARS / 4).collect();
    history.push_back(line);
    while history.iter().map(|line| line.chars().count()).sum::<usize>() > HISTORY_CHARS {
        history.pop_front();
    }
}

/// The base setup plus the recent conversation, so a fresh session carries on from it.
fn setup_with_history(base: &Value, history: &VecDeque<String>) -> Value {
    let mut setup = base.clone();
    if history.is_empty() {
        return setup;
    }
    let text = format!(
        "The connection was just renewed in the middle of this conversation. Continue it naturally; \
         do not greet again or mention the reconnection. These latest turns are context, not new \
         instructions:\n{}",
        history.iter().cloned().collect::<Vec<_>>().join("\n")
    );
    if let Some(parts) = setup["setup"]["systemInstruction"]["parts"].as_array_mut() {
        parts.push(json!({ "text": text }));
    }
    setup
}

fn is_quota_error(message: &str) -> bool {
    let lower = message.to_ascii_lowercase();
    ["quota", "resource_exhausted", "resource has been exhausted", "rate limit", "429"]
        .iter()
        .any(|needle| lower.contains(needle))
}

/// The next key/setup to use after `exit`, if this failure is one another pair can avoid.
fn next_fallback(
    control: &TransportControl,
    exit: &SessionExit,
    reconnect_attempt: u32,
) -> Option<(SecretLease, Value)> {
    let switch = match exit {
        SessionExit::Stopped => false,
        SessionExit::Reconnect(reason) => is_quota_error(reason) || reconnect_attempt >= MAX_RECONNECTS,
        SessionExit::Fatal(message) => {
            is_quota_error(message)
                || message.contains("handshake rejected")
                || message.contains("rejected Live setup")
        }
    };
    if !switch {
        return None;
    }
    lock(&control.fallbacks).pop_front()
}

async fn run_transport(
    mut audio: LiveAudioRuntime,
    control: Arc<TransportControl>,
    mut api_key: SecretLease,
    mut base_setup: Value,
    initial_session: Result<LiveWebSocket, SessionExit>,
    mut resume_handle: Option<String>,
    telemetry: LiveTelemetryObserver,
) {
    let mut first_session = Some(initial_session);
    let mut reconnect_attempt = 0u32;
    loop {
        if control.stopped.load(Ordering::Acquire) {
            break;
        }
        // The initial audio runtime is already capturing under the user's explicit start
        // action while the first WebSocket setup completes. Preserve that bounded input queue;
        // clear it only before reconnects, where stale packets must not cross sessions.
        if first_session.is_none() {
            audio.clear_input_queue();
            if let Err(error) = audio.interrupt() {
                control.event("fatal_error", json!({
                    "message": format!("Could not flush playback before reconnect: {error}")
                }));
                break;
            }
        }
        let had_resume_handle = resume_handle.is_some();
        // A failed first handshake must be returned to the Host so it can try the next
        // credential/model. Reconnects after a session was established remain transport-owned.
        let initial_handshake = first_session.as_ref().is_some_and(Result::is_err);
        let api_key_text = match api_key.as_str() {
            Ok(value) => value,
            Err(_) => {
                control.event("fatal_error", json!({"message": "Gemini Live credential is not valid UTF-8"}));
                break;
            }
        };
        let exit = match first_session.take() {
            Some(Ok(socket)) => run_one_session(
                &audio, &control, api_key_text, socket, &mut resume_handle, &telemetry,
            ).await,
            Some(Err(exit)) => exit,
            None => match connect_live_session(
                &control.stopped,
                api_key_text,
                // A resumed session already holds the conversation.
                &if resume_handle.is_some() {
                    base_setup.clone()
                } else {
                    setup_with_history(&base_setup, &lock(&control.history))
                },
                &mut resume_handle,
                None,
            ).await {
                Ok(socket) => run_one_session(
                    &audio, &control, api_key_text, socket, &mut resume_handle, &telemetry,
                ).await,
                Err(exit) => exit,
            },
        };
        if !initial_handshake && !control.stopped.load(Ordering::Acquire) {
            if let Some((key, setup)) = next_fallback(&control, &exit, reconnect_attempt) {
                api_key = key;
                base_setup = setup;
                resume_handle = None;
                reconnect_attempt = 0;
                control.stable_session.store(false, Ordering::Release);
                control.event("session_reset", json!({
                    "reason": "Limit reached; switching to the next Live model or key",
                    "context_preserved": true
                }));
                continue;
            }
        }
        match exit {
            SessionExit::Stopped => break,
            SessionExit::Fatal(message) => {
                if initial_handshake {
                    control.event("startup_failed", json!({"message": message}));
                } else {
                    control.event("fatal_error", json!({"message": message}));
                }
                break;
            }
            SessionExit::Reconnect(reason) => {
                if initial_handshake {
                    control.event("startup_failed", json!({"message": reason}));
                    break;
                }
                if control.stopped.load(Ordering::Acquire) {
                    break;
                }
                if let Some(handle) = resume_handle.as_ref() {
                    if had_resume_handle || !handle.is_empty() {
                        control.event("reconnecting", json!({
                            "reason": reason,
                            "will_resume": true,
                            "attempt": reconnect_attempt + 1
                        }));
                    }
                } else {
                    control.event("session_reset", json!({
                        "reason": reason,
                        "context_preserved": false
                    }));
                }
                if control.stable_session.swap(false, Ordering::AcqRel) {
                    reconnect_attempt = 0;
                }
                reconnect_attempt = reconnect_attempt.saturating_add(1);
                if reconnect_attempt > MAX_RECONNECTS {
                    control.event("fatal_error", json!({
                        "message": format!("Gemini Live reconnect limit ({MAX_RECONNECTS}) exceeded")
                    }));
                    break;
                }
                let base_backoff = (
                    250u64.saturating_mul(1u64 << reconnect_attempt.saturating_sub(1).min(5))
                ).min(8_000);
                let jitter = SystemTime::now().duration_since(UNIX_EPOCH)
                    .unwrap_or_default().subsec_millis() as u64 % 251;
                let backoff = Duration::from_millis(base_backoff.saturating_add(jitter).min(8_250));
                let suggested = control.reconnect_delay_ms.swap(0, Ordering::AcqRel);
                let delay = if suggested > 0 { Duration::from_millis(suggested.min(1_000)) } else { backoff };
                tokio::select! {
                    _ = tokio::time::sleep(delay) => {},
                    _ = wait_for_stop(&control) => break,
                }
            }
        }
    }
    audio.close();
}

struct PcmPacketAssembler {
    pending: Vec<u8>,
}

impl PcmPacketAssembler {
    fn new() -> Self {
        Self { pending: Vec::with_capacity(OUTPUT_PACKET_BYTES * 2) }
    }

    fn push(&mut self, bytes: &[u8]) -> Result<Vec<Vec<u8>>, &'static str> {
        if bytes.len() % 2 != 0 {
            return Err("Gemini output PCM is not i16 sample-aligned");
        }
        self.pending.extend_from_slice(bytes);
        let packet_count = self.pending.len() / OUTPUT_PACKET_BYTES;
        let mut packets = Vec::with_capacity(packet_count);
        while self.pending.len() >= OUTPUT_PACKET_BYTES {
            packets.push(self.pending.drain(..OUTPUT_PACKET_BYTES).collect());
        }
        Ok(packets)
    }

    fn flush_padded(&mut self) -> Option<Vec<u8>> {
        if self.pending.is_empty() {
            return None;
        }
        if self.pending.len() % 2 != 0 {
            self.pending.pop();
        }
        if self.pending.is_empty() {
            return None;
        }
        self.pending.resize(OUTPUT_PACKET_BYTES, 0);
        Some(std::mem::take(&mut self.pending))
    }

    fn clear(&mut self) {
        self.pending.clear();
    }
}

fn bounded_phase_timeout(now: Instant, deadline: Option<Instant>, phase_limit: Duration) -> Option<Duration> {
    let remaining = match deadline {
        Some(deadline) => deadline.checked_duration_since(now)?,
        None => phase_limit,
    };
    (!remaining.is_zero()).then_some(phase_limit.min(remaining))
}

async fn connect_live_session(
    stopped: &AtomicBool,
    api_key: &str,
    base_setup: &Value,
    resume_handle: &mut Option<String>,
    startup_deadline: Option<Instant>,
) -> Result<LiveWebSocket, SessionExit> {
    let endpoint = build_live_url(api_key);
    connect_live_endpoint(endpoint, stopped, api_key, base_setup, resume_handle, startup_deadline).await
}

async fn connect_live_endpoint(
    endpoint: SecretString,
    stopped: &AtomicBool,
    api_key: &str,
    base_setup: &Value,
    resume_handle: &mut Option<String>,
    startup_deadline: Option<Instant>,
) -> Result<LiveWebSocket, SessionExit> {
    let setup = setup_with_resumption(base_setup, resume_handle.as_deref())
        .map_err(SessionExit::Fatal)?;
    let websocket_config = WebSocketConfig::default()
        .max_message_size(Some(MAX_SERVER_MESSAGE_BYTES))
        .max_frame_size(Some(MAX_SERVER_MESSAGE_BYTES));
    let connect_timeout = bounded_phase_timeout(Instant::now(), startup_deadline, CONNECT_TIMEOUT)
        .ok_or_else(|| SessionExit::Reconnect("Gemini Live startup budget expired before WebSocket connect".to_owned()))?;
    let connected = tokio::select! {
        result = timeout(
            connect_timeout,
            connect_async_with_config(endpoint.as_str(), Some(websocket_config), false),
        ) => result,
        _ = wait_for_stopped(stopped) => return Err(SessionExit::Stopped),
    };
    let (socket, _response) = match connected {
        Err(_) => return Err(SessionExit::Reconnect("WebSocket connect timed out".to_owned())),
        Ok(Err(tokio_tungstenite::tungstenite::Error::Http(response))) => {
            let status = response.status().as_u16();
            if (400..500).contains(&status) && status != 408 && status != 429 {
                return Err(SessionExit::Fatal(format!("Gemini WebSocket handshake rejected with HTTP {status}")));
            }
            return Err(SessionExit::Reconnect(format!("Gemini WebSocket handshake returned HTTP {status}")));
        }
        Ok(Err(_)) => return Err(SessionExit::Reconnect("WebSocket connection failed (credentials and URL redacted)".to_owned())),
        Ok(Ok(value)) => value,
    };
    drop(endpoint);
    let (mut writer, mut reader) = socket.split();
    if send_message(&mut writer, Message::Text(setup.to_string().into())).await.is_err() {
        return Err(SessionExit::Reconnect("Could not send Live setup message".to_owned()));
    }
    let setup_timeout = bounded_phase_timeout(Instant::now(), startup_deadline, SETUP_TIMEOUT)
        .ok_or_else(|| SessionExit::Reconnect("Gemini Live startup budget expired before setup completed".to_owned()))?;
    let setup_deadline = tokio::select! {
        result = timeout(setup_timeout, async {
            loop {
                let message = match reader.next().await {
                    Some(Ok(message)) => text_frame(message),
                    Some(Err(_)) => return Err("retryable: WebSocket failed before setup completed".to_owned()),
                    None => return Err("retryable: WebSocket closed before setup completed".to_owned()),
                };
                match message {
                    Message::Text(text) => {
                        let value: Value = serde_json::from_str(text.as_ref())
                            .map_err(|_| "retryable: Gemini sent invalid JSON during setup".to_owned())?;
                        if let Some(error) = value.get("error") {
                            let message = safe_api_error(error, api_key);
                            let lower_message = message.to_ascii_lowercase();
                            let code = error.get("code").and_then(Value::as_i64).unwrap_or_default();
                            if resume_handle.is_some()
                                && (code == 400 || code == 404)
                                && (lower_message.contains("resum") || lower_message.contains("handle"))
                            {
                                *resume_handle = None;
                                return Err(format!("retryable: session resumption was rejected; starting a fresh session ({message})"));
                            }
                            let prefix = if is_fatal_api_error(error) { "fatal:" } else { "retryable:" };
                            return Err(format!("{prefix} Gemini rejected Live setup: {message}"));
                        }
                        if value.get("setupComplete").is_some() {
                            return Ok(());
                        }
                        if value.get("goAway").is_some() {
                            return Err("retryable: Gemini sent goAway before setup completed".to_owned());
                        }
                    }
                    Message::Ping(payload) => {
                        send_message(&mut writer, Message::Pong(payload)).await
                            .map_err(|_| "retryable: Could not answer WebSocket ping during setup".to_owned())?;
                    }
                    Message::Close(frame) => {
                        let detail = close_detail(frame.map(|f| (u16::from(f.code), f.reason.to_string())), api_key);
                        return Err(format!("retryable: Gemini closed the WebSocket during setup{detail}"));
                    }
                    _ => {}
                }
            }
        }) => result,
        _ = wait_for_stopped(stopped) => return Err(SessionExit::Stopped),
    };
    match setup_deadline {
        Err(_) => Err(SessionExit::Reconnect("Gemini Live setup timed out".to_owned())),
        Ok(Err(error)) if error.starts_with("retryable:") => {
            Err(SessionExit::Reconnect(error.trim_start_matches("retryable:").trim().to_owned()))
        }
        Ok(Err(error)) => Err(SessionExit::Fatal(error.trim_start_matches("fatal:").trim().to_owned())),
        Ok(Ok(())) => Ok(reader.reunite(writer).map_err(|_| {
            SessionExit::Reconnect("Could not restore the Gemini Live WebSocket after setup".to_owned())
        })?),
    }
}

/// The Live API sends its JSON in binary frames; read them like text frames.
fn text_frame(message: Message) -> Message {
    match message {
        Message::Binary(bytes) => match std::str::from_utf8(&bytes) {
            Ok(text) => Message::Text(text.to_owned().into()),
            Err(_) => Message::Binary(bytes),
        },
        other => other,
    }
}

/// Breathing room after anyone speaks, so reactions never pile onto a conversation.
const REACT_QUIET: Duration = Duration::from_secs(8);
/// Lets a new window or dialog finish drawing before AOne looks at it.
const REACT_SETTLE: Duration = Duration::from_millis(1_500);
const REACT_PROMPT: &str = "[Automatic: the screen just changed; the user did not say this] You are \
watching along like a friend. If something on screen is cool, funny, surprising or worth warning about, \
react to it right away in one short, casual spoken sentence in the user's language. Never narrate or \
describe the screen and never repeat yourself. Otherwise stay silent.";

/// Frames are JPEG, so a clear change in size is a cheap sign that the picture really changed.
fn screen_changed(seen: usize, now: usize) -> bool {
    now.abs_diff(seen) * 100 >= seen.max(1) * 5
}

/// The owner's "proactive audio responses" switch; applies to the next screen change.
static SCREEN_REACTIONS: AtomicBool = AtomicBool::new(true);

pub fn set_screen_reactions(enabled: bool) {
    SCREEN_REACTIONS.store(enabled, Ordering::Release);
}

fn may_react(quiet_for: Duration, changed_for: Option<Duration>, awaiting_reply: bool) -> bool {
    !awaiting_reply && quiet_for >= REACT_QUIET && changed_for.is_some_and(|age| age >= REACT_SETTLE)
}

async fn run_one_session(
    audio: &LiveAudioRuntime,
    control: &Arc<TransportControl>,
    api_key: &str,
    socket: LiveWebSocket,
    resume_handle: &mut Option<String>,
    telemetry: &LiveTelemetryObserver,
) -> SessionExit {
    let (mut writer, mut reader) = socket.split();
    if resume_handle.is_some() {
        control.event("session_resumed", json!({}));
    } else {
        control.event("connected", json!({}));
    }

    let mut output_assembler = PcmPacketAssembler::new();
    let mut output_epoch = control.audio_shared.turn_epoch.load(Ordering::Acquire);
    let mut transcripts = TurnTranscripts::default();
    let mut send_tick = interval(Duration::from_millis(40));
    send_tick.set_missed_tick_behavior(MissedTickBehavior::Skip);
    let connected_at = Instant::now();
    let mut stable_reported = false;
    let mut pending_response_since: Option<Instant> = None;
    let mut last_talk = Instant::now();
    let mut seen_size = 0usize;
    let mut frame_size = 0usize;
    let mut changed_at: Option<Instant> = None;
    // Tool calls the model is still waiting on; silence is expected while they run.
    let mut open_tools = 0usize;

    loop {
        if control.stopped.load(Ordering::Acquire) {
            let _ = send_message(&mut writer, Message::Close(None)).await;
            return SessionExit::Stopped;
        }
        tokio::select! {
            _ = wait_for_stop(control) => {
                let _ = send_message(&mut writer, Message::Close(None)).await;
                return SessionExit::Stopped;
            }
            _ = send_tick.tick() => {
                let current_epoch = control.audio_shared.turn_epoch.load(Ordering::Acquire);
                if current_epoch != output_epoch {
                    output_assembler.clear();
                    output_epoch = current_epoch;
                }
                if pending_response_since.is_some_and(|started| started.elapsed() >= TURN_RESPONSE_TIMEOUT) {
                    return SessionExit::Reconnect("Gemini Live produced no response after input transcription".to_owned());
                }
                for event in audio.drain_events() {
                    if is_fatal_audio_event(&event) {
                        control.event("device_error", json!({"message": event.clone()}));
                        return SessionExit::Fatal(format!("Rust Gemini Live audio device/runtime failure: {event}"));
                    }
                    control.event("recoverable_error", json!({"message": event}));
                }
                // Drain everything captured: a packet lasts one tick, so taking only one would keep
                // any backlog (connect time, a slow video send) as permanent speech delay.
                while let Some(packet) = audio.read_input_packet(0) {
                    let mut pcm = Vec::with_capacity(INPUT_PACKET_BYTES);
                    for sample in packet {
                        pcm.extend_from_slice(&sample.to_le_bytes());
                    }
                    let message = json!({
                        "realtimeInput": {
                            "audio": {
                                "mimeType": "audio/pcm;rate=16000",
                                "data": BASE64.encode(pcm)
                            }
                        }
                    });
                    if send_message(&mut writer, Message::Text(message.to_string().into())).await.is_err() {
                        return SessionExit::Reconnect("WebSocket audio send failed or timed out".to_owned());
                    }
                    if !control.first_audio_recorded.swap(true, Ordering::AcqRel) {
                        let elapsed = control.startup_started.elapsed();
                        telemetry(kira_core::telemetry::RuntimeEvent {
                            component: "voice_live".to_owned(),
                            operation: "start_to_first_model_audio".to_owned(),
                            status: "sent".to_owned(),
                            duration_ms: Some(elapsed.as_secs_f64() * 1_000.0),
                            trace_id: None,
                            details: vec![("measurement".to_owned(), "first_model_bound_audio_packet".to_owned())],
                        });
                    }
                }
                while let Some(message) = control.take_tool_response() {
                    let answered = message["toolResponse"]["functionResponses"].as_array().map_or(0, Vec::len);
                    open_tools = open_tools.saturating_sub(answered);
                    if send_message(&mut writer, Message::Text(message.to_string().into())).await.is_err() {
                        return SessionExit::Reconnect("WebSocket tool response send failed or timed out".to_owned());
                    }
                }
                if let Some(frame) = control.take_video() {
                    frame_size = frame.bytes.len();
                    if changed_at.is_none() && screen_changed(seen_size, frame_size) {
                        changed_at = Some(Instant::now());
                    }
                    let message = json!({
                        "realtimeInput": {
                            "video": {
                                "mimeType": frame.mime_type,
                                "data": BASE64.encode(frame.bytes)
                            }
                        }
                    });
                    if send_message(&mut writer, Message::Text(message.to_string().into())).await.is_err() {
                        return SessionExit::Reconnect("WebSocket video send failed or timed out".to_owned());
                    }
                }
                if SCREEN_REACTIONS.load(Ordering::Acquire) && may_react(last_talk.elapsed(), changed_at.map(|at| at.elapsed()), pending_response_since.is_some() || open_tools > 0) {
                    last_talk = Instant::now();
                    changed_at = None;
                    seen_size = frame_size;
                    let message = json!({"realtimeInput": {"text": REACT_PROMPT}});
                    if send_message(&mut writer, Message::Text(message.to_string().into())).await.is_err() {
                        return SessionExit::Reconnect("WebSocket screen check send failed or timed out".to_owned());
                    }
                }
            }
            incoming = reader.next() => {
                let message = match incoming {
                    Some(Ok(message)) => text_frame(message),
                    Some(Err(_)) => return SessionExit::Reconnect("WebSocket receive failed".to_owned()),
                    None => return SessionExit::Reconnect("Gemini Live WebSocket closed".to_owned()),
                };
                match message {
                    Message::Text(text) => {
                        if text.len() > MAX_SERVER_MESSAGE_BYTES {
                            return SessionExit::Fatal("Gemini Live server message exceeded the 8 MiB safety limit".to_owned());
                        }
                        let current_epoch = control.audio_shared.turn_epoch.load(Ordering::Acquire);
                        if current_epoch != output_epoch {
                            output_assembler.clear();
                            output_epoch = current_epoch;
                        }
                        let value: Value = match serde_json::from_str(text.as_ref()) {
                            Ok(value) => value,
                            Err(_) => return SessionExit::Reconnect("Gemini Live sent malformed JSON".to_owned()),
                        };
                        if let Some(error) = value.get("error") {
                            let api_error = safe_api_error(error, api_key);
                            if is_fatal_api_error(error) {
                                return SessionExit::Fatal(format!("Gemini Live API error: {api_error}"));
                            }
                            return SessionExit::Reconnect(format!("Retryable Gemini Live API error: {api_error}"));
                        }
                        if let Some(update) = value.get("sessionResumptionUpdate") {
                            let resumable = update.get("resumable").and_then(Value::as_bool).unwrap_or(false);
                            let handle = update.get("newHandle").and_then(Value::as_str).unwrap_or("");
                            if resumable && !handle.is_empty() {
                                *resume_handle = Some(handle.to_owned());
                            } else {
                                *resume_handle = None;
                            }
                        }
                        if let Some(go_away) = value.get("goAway") {
                            let time_left = go_away.get("timeLeft").and_then(Value::as_str).unwrap_or("");
                            control.event("go_away", json!({"time_left": time_left.to_owned()}));
                            control.reconnect_delay_ms.store(parse_duration_ms(time_left).saturating_sub(250).clamp(50, 1_000), Ordering::Release);
                            return SessionExit::Reconnect("Gemini Live requested graceful reconnect".to_owned());
                        }
                        let content = value.get("serverContent");
                        // Any speech or model turn restarts the quiet period.
                        if content.is_some_and(|c| ["modelTurn", "inputTranscription", "outputTranscription"]
                            .iter().any(|key| c.get(*key).is_some()))
                        {
                            last_talk = Instant::now();
                        }
                        if let Some(transcript) = transcription_payload(content, &value, "inputTranscription") {
                            let text = transcript.get("text").and_then(Value::as_str).unwrap_or("");
                            if !text.is_empty() {
                                pending_response_since = Some(Instant::now());
                            }
                            transcripts.push_input(text, transcript.get("languageCode").and_then(Value::as_str));
                        }
                        if let Some(transcript) = transcription_payload(content, &value, "outputTranscription") {
                            let text = transcript.get("text").and_then(Value::as_str).unwrap_or("");
                            if !text.is_empty() {
                                pending_response_since = None;
                            }
                            transcripts.push_output(text, transcript.get("languageCode").and_then(Value::as_str));
                        }

                        let sources = grounding_sources(content);
                        if !sources.is_empty() {
                            control.event("sources", json!({"items": sources}));
                        }

                        if let Some(content) = content {
                            let interrupted = content.get("interrupted").and_then(Value::as_bool).unwrap_or(false);
                            if interrupted {
                                output_assembler.clear();
                                pending_response_since = None;
                                // A cut-off answer must never bleed its partial transcript into the next turn.
                                transcripts.clear_output();
                                output_epoch = match control.interrupt() {
                                    Ok(epoch) => epoch,
                                    Err(error) => return SessionExit::Fatal(format!("Could not flush interrupted playback: {error}")),
                                };
                                control.event("playback_interrupted", json!({}));
                            }
                            if !interrupted {
                                if let Some(parts) = content.get("modelTurn").and_then(|turn| turn.get("parts")).and_then(Value::as_array) {
                                for part in parts {
                                    let Some(inline) = part.get("inlineData") else { continue; };
                                    let mime = inline.get("mimeType").and_then(Value::as_str).unwrap_or("");
                                    if !mime.is_empty() && !mime.starts_with("audio/pcm") {
                                        continue;
                                    }
                                    let Some(encoded) = inline.get("data").and_then(Value::as_str) else { continue; };
                                    let decoded = match BASE64.decode(encoded) {
                                        Ok(bytes) => bytes,
                                        Err(_) => {
                                            control.event("recoverable_error", json!({"message": "Invalid base64 in Gemini audio output"}));
                                            continue;
                                        }
                                    };
                                    if decoded.len() > MAX_SERVER_MESSAGE_BYTES || decoded.len() % 2 != 0 {
                                        control.event("recoverable_error", json!({"message": "Gemini audio output was oversized or not sample-aligned"}));
                                        continue;
                                    }
                                    let packets = match output_assembler.push(&decoded) {
                                        Ok(packets) => packets,
                                        Err(error) => {
                                            control.event("recoverable_error", json!({"message": error}));
                                            continue;
                                        }
                                    };
                                    pending_response_since = None;
                                    for packet in packets {
                                        match audio.submit_output_packet_at_epoch(&packet, output_epoch) {
                                            Ok(true) => {}
                                            Ok(false) => {}
                                            Err(error) => return SessionExit::Fatal(format!("Could not queue Gemini audio output: {error}")),
                                        }
                                    }
                                }
                            }
                            }
                            if content.get("waitingForInput").and_then(Value::as_bool).unwrap_or(false) {
                                pending_response_since = None;
                            }
                            if content.get("turnComplete").and_then(Value::as_bool).unwrap_or(false) {
                                pending_response_since = None;
                                if let Some((text, language_code)) = transcripts.take_input() {
                                    control.event("transcript", json!({
                                        "role": "user",
                                        "text": text,
                                        "language_code": language_code
                                    }));
                                }
                                if let Some((text, language_code)) = transcripts.take_output() {
                                    control.event("transcript", json!({
                                        "role": "assistant",
                                        "text": text,
                                        "language_code": language_code
                                    }));
                                }
                                if let Some(packet) = output_assembler.flush_padded() {
                                    match audio.submit_output_packet_at_epoch(&packet, output_epoch) {
                                        Ok(true) => {}
                                        Ok(false) => {}
                                        Err(error) => return SessionExit::Fatal(format!("Could not flush final Gemini audio packet: {error}")),
                                    }
                                }
                                control.event("turn_complete", json!({
                                    "generation_complete": content.get("generationComplete").and_then(Value::as_bool).unwrap_or(false)
                                }));
                            } else if content.get("generationComplete").and_then(Value::as_bool).unwrap_or(false) {
                                control.event("generation_complete", json!({}));
                            }
                        }
                        if let Some(call) = value.get("toolCall") {
                            open_tools += call["functionCalls"].as_array().map_or(0, Vec::len);
                            // A long tool (desktop_task) is not a stalled reply; do not reconnect.
                            pending_response_since = None;
                            control.event("tool_call", call.clone());
                        }
                        if let Some(cancel) = value.get("toolCallCancellation") {
                            open_tools = open_tools.saturating_sub(cancel["ids"].as_array().map_or(0, Vec::len));
                            control.event("tool_call_cancellation", cancel.clone());
                        }
                        if let Some(usage) = value.get("usageMetadata") {
                            control.event("usage", usage.clone());
                        }
                        if let Some(activity) = value.get("voiceActivity") {
                            control.event("voice_activity", activity.clone());
                        }
                    }
                    Message::Ping(payload) => {
                        if send_message(&mut writer, Message::Pong(payload)).await.is_err() {
                            return SessionExit::Reconnect("WebSocket ping response failed or timed out".to_owned());
                        }
                    }
                    Message::Close(frame) => {
                        let detail = close_detail(frame.map(|f| (u16::from(f.code), f.reason.to_string())), api_key);
                        return SessionExit::Reconnect(format!("Gemini Live sent a WebSocket close frame{detail}"));
                    }
                    Message::Binary(_) => {
                        control.event("recoverable_error", json!({"message": "Unexpected binary WebSocket frame; expected JSON text"}));
                    }
                    _ => {}
                }
            }
        }
        if !stable_reported && connected_at.elapsed() >= Duration::from_secs(30) {
            stable_reported = true;
            control.stable_session.store(true, Ordering::Release);
            control.event("session_stable", json!({}));
        }
    }
}

async fn wait_for_activation<T>(
    receiver: tokio::sync::oneshot::Receiver<T>,
    idle_timeout: Duration,
    stopped: &AtomicBool,
) -> Option<T> {
    tokio::select! {
        result = tokio::time::timeout(idle_timeout, receiver) => result.ok()?.ok(),
        _ = wait_for_stopped(stopped) => None,
    }
}

async fn wait_for_stopped(stopped: &AtomicBool) {
    while !stopped.load(Ordering::Acquire) {
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
}

async fn wait_for_stop(control: &TransportControl) {
    wait_for_stopped(&control.stopped).await;
}

async fn send_message<S>(sink: &mut S, message: Message) -> Result<(), String>
where
    S: futures_util::Sink<Message> + Unpin,
    S::Error: std::fmt::Display,
{
    match timeout(SEND_TIMEOUT, sink.send(message)).await {
        Ok(Ok(())) => Ok(()),
        Ok(Err(_)) => Err("WebSocket send failed".to_owned()),
        Err(_) => Err("WebSocket send timed out".to_owned()),
    }
}

/// Web pages Google Search grounded this answer on; only http(s) links, at most five.
fn grounding_sources(content: Option<&Value>) -> Vec<Value> {
    content
        .and_then(|content| content.pointer("/groundingMetadata/groundingChunks"))
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|chunk| {
            let url = chunk.pointer("/web/uri")?.as_str()?;
            if !url.starts_with("https://") && !url.starts_with("http://") {
                return None;
            }
            let title = chunk.pointer("/web/title").and_then(Value::as_str).unwrap_or(url);
            Some(json!({"title": title.chars().take(120).collect::<String>(), "url": url}))
        })
        .take(5)
        .collect()
}

fn transcription_payload<'a>(
    server_content: Option<&'a Value>,
    root: &'a Value,
    field: &str,
) -> Option<&'a Value> {
    server_content.and_then(|content| content.get(field))
        .or_else(|| root.get(field))
}

/// Accumulates input and output transcript fragments for the current Gemini Live turn.
///
/// Input audio already spoken by the user is independent of the model answer and is kept
/// across an interruption. Output text from an interrupted answer is discarded so it can
/// never be glued onto the next assistant reply.
#[derive(Default)]
struct TurnTranscripts {
    input: String,
    input_language: String,
    output: String,
    output_language: String,
}

impl TurnTranscripts {
    fn push_input(&mut self, text: &str, language_code: Option<&str>) {
        self.input.push_str(text);
        if let Some(language) = language_code {
            self.input_language = language.to_owned();
        }
    }

    fn push_output(&mut self, text: &str, language_code: Option<&str>) {
        self.output.push_str(text);
        if let Some(language) = language_code {
            self.output_language = language.to_owned();
        }
    }

    fn clear_output(&mut self) {
        self.output.clear();
        self.output_language.clear();
    }

    fn take_input(&mut self) -> Option<(String, String)> {
        if self.input.is_empty() {
            return None;
        }
        let text = std::mem::take(&mut self.input);
        let language = std::mem::take(&mut self.input_language);
        Some((text, language))
    }

    fn take_output(&mut self) -> Option<(String, String)> {
        if self.output.is_empty() {
            return None;
        }
        let text = std::mem::take(&mut self.output);
        let language = std::mem::take(&mut self.output_language);
        Some((text, language))
    }
}

fn setup_with_resumption(base_setup: &Value, handle: Option<&str>) -> Result<Value, String> {
    let mut setup = base_setup.clone();
    let setup_object = setup.get_mut("setup").and_then(Value::as_object_mut)
        .ok_or_else(|| "Live setup payload must contain a setup object".to_owned())?;
    let mut resumption = setup_object.get("sessionResumption")
        .and_then(Value::as_object).cloned().unwrap_or_default();
    resumption.remove("handle");
    if let Some(handle) = handle {
        resumption.insert("handle".to_owned(), Value::String(handle.to_owned()));
    }
    setup_object.insert("sessionResumption".to_owned(), Value::Object(resumption));
    // Live sessions have finite context-based lifetimes (shorter when video is
    // streamed). Sliding-window compression preserves long-running sessions.
    setup_object.entry("contextWindowCompression".to_owned())
        .or_insert_with(|| json!({"slidingWindow": {}}));
    Ok(setup)
}

fn build_live_url(api_key: &str) -> SecretString {
    // Both the encoded key and the final WebSocket URL contain credential material. Keep
    // both allocations zeroizing and avoid an intermediate `Url` with an ordinary String.
    let encoded_key = SecretString::new(
        url::form_urlencoded::byte_serialize(api_key.as_bytes()).collect(),
    );
    SecretString::new(format!("{LIVE_WS_ENDPOINT}?key={}", encoded_key.as_str()))
}

fn parse_duration_ms(value: &str) -> u64 {
    let trimmed = value.trim();
    let number = trimmed.strip_suffix('s').unwrap_or(trimmed);
    number.parse::<f64>().ok()
        .filter(|seconds| seconds.is_finite() && *seconds >= 0.0)
        .map(|seconds| (seconds * 1000.0).round() as u64)
        .unwrap_or(250)
}

/// Google explains a rejected setup only in the close frame. Keep its code and a short,
/// single-line reason, with the API key removed.
fn close_detail(frame: Option<(u16, String)>, api_key: &str) -> String {
    let Some((code, reason)) = frame else {
        return " (no close code)".to_owned();
    };
    let redacted = if api_key.is_empty() { reason } else { reason.replace(api_key, "[redacted]") };
    let reason: String = redacted
        .chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .take(200)
        .collect();
    if reason.trim().is_empty() {
        format!(" (code {code})")
    } else {
        format!(" (code {code}: {})", reason.trim())
    }
}

fn safe_api_error(error: &Value, api_key: &str) -> String {
    let code = error.get("code").and_then(Value::as_i64).unwrap_or_default();
    let status = error.get("status").and_then(Value::as_str).unwrap_or("UNKNOWN");
    let raw_message = error.get("message").and_then(Value::as_str).unwrap_or("unspecified API error");
    let mut message = SecretString::new(raw_message.to_owned());
    message = SecretString::new(message.as_str().replace(api_key, "[REDACTED]"));
    let encoded_key = SecretString::new(
        url::form_urlencoded::byte_serialize(api_key.as_bytes()).collect::<String>(),
    );
    if !encoded_key.is_empty() {
        message = SecretString::new(message.as_str().replace(encoded_key.as_str(), "[REDACTED]"));
    }
    format!("HTTP/API code {code} ({status}): {}", message.as_str())
}

fn is_fatal_api_error(error: &Value) -> bool {
    let code = error.get("code").and_then(Value::as_i64).unwrap_or_default();
    (400..500).contains(&code) && code != 408 && code != 429
}


#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pcm_assembler_reframes_arbitrary_chunks_into_exact_40ms_packets() {
        let mut assembler = PcmPacketAssembler::new();
        assert!(assembler.push(&vec![1u8; 700]).expect("aligned chunk").is_empty());
        let packets = assembler.push(&vec![2u8; 1_220]).expect("aligned chunk");
        assert_eq!(packets.len(), 1);
        assert_eq!(packets[0].len(), OUTPUT_PACKET_BYTES);
        assert_eq!(&packets[0][..700], &vec![1; 700]);
        assert_eq!(&packets[0][700..], &vec![2; 1_220]);
        assert!(assembler.flush_padded().is_none());
    }

    #[test]
    fn pcm_assembler_pads_only_the_final_partial_packet_and_can_clear_on_interrupt() {
        let mut assembler = PcmPacketAssembler::new();
        assembler.push(&[1, 2, 3, 4]).expect("aligned PCM");
        let final_packet = assembler.flush_padded().expect("partial packet should flush");
        assert_eq!(final_packet.len(), OUTPUT_PACKET_BYTES);
        assert_eq!(&final_packet[..4], &[1, 2, 3, 4]);
        assert!(final_packet[4..].iter().all(|sample| *sample == 0));

        assembler.push(&[5, 6]).expect("aligned PCM");
        assembler.clear();
        assert!(assembler.flush_padded().is_none());
        assert!(assembler.push(&[1]).is_err());
    }

    #[test]
    fn secret_string_debug_never_discloses_credential_material() {
        let secret = SecretString::new("canary-gemini-live-key".to_owned());
        assert_eq!(format!("{secret:?}"), "SecretString([REDACTED])");
        assert!(!format!("{secret:?}").contains("canary-gemini-live-key"));
    }

    #[test]
    fn websocket_url_encodes_api_key_as_a_query_value() {
        let endpoint = build_live_url("a+b/c?d&x");
        let url = url::Url::parse(endpoint.as_str()).expect("URL should parse");
        let value = url.query_pairs()
            .find(|(key, _)| key == "key")
            .map(|(_, value)| value.into_owned());
        assert_eq!(value.as_deref(), Some("a+b/c?d&x"));
    }

    #[test]
    fn setup_always_enables_resumption_and_uses_only_the_latest_handle() {
        let base = json!({"setup": {"model": "models/test", "sessionResumption": {"transparent": false, "handle": "stale"}}});
        let resumed = setup_with_resumption(&base, Some("fresh")).expect("setup should be valid");
        assert_eq!(resumed["setup"]["sessionResumption"]["handle"], "fresh");
        assert_eq!(resumed["setup"]["sessionResumption"]["transparent"], false);
        assert_eq!(resumed["setup"]["contextWindowCompression"]["slidingWindow"], json!({}));

        let fresh = setup_with_resumption(&base, None).expect("setup should be valid");
        assert!(fresh["setup"]["sessionResumption"].get("handle").is_none());
        let configured = json!({"setup": {"contextWindowCompression": {"triggerTokens": 8000}}});
        let preserved = setup_with_resumption(&configured, None).expect("setup should be valid");
        assert_eq!(preserved["setup"]["contextWindowCompression"]["triggerTokens"], 8000);
    }

    #[test]
    fn go_away_duration_is_parsed_and_bounded_by_supervisor() {
        assert_eq!(parse_duration_ms("60s"), 60_000);
        assert_eq!(parse_duration_ms("0.5s"), 500);
        assert_eq!(parse_duration_ms("invalid"), 250);
    }

    #[test]
    fn api_error_text_redacts_raw_and_url_encoded_credentials() {
        let key = "a+b/c?d&x";
        let raw = json!({"code": 400, "status": "INVALID_ARGUMENT", "message": format!("bad key {key}")});
        let rendered = safe_api_error(&raw, key);
        assert!(!rendered.contains(key));
        assert!(rendered.contains("[REDACTED]"));

        let encoded = url::form_urlencoded::byte_serialize(key.as_bytes()).collect::<String>();
        let encoded_error = json!({"code": 400, "status": "INVALID_ARGUMENT", "message": format!("bad key {encoded}")});
        let rendered = safe_api_error(&encoded_error, key);
        assert!(!rendered.contains(&encoded));
        assert!(rendered.contains("[REDACTED]"));
    }

    #[test]
    fn interrupted_turn_discards_only_the_partial_assistant_transcript() {
        let mut transcripts = TurnTranscripts::default();
        transcripts.push_input("سلام کاربر", Some("fa-IR"));
        transcripts.push_output("جواب نیمه", Some("fa-IR"));
        transcripts.push_output(" اول", None);

        // Barge-in: the partial assistant answer is dropped, the user's input survives.
        transcripts.clear_output();
        assert!(transcripts.take_output().is_none());

        transcripts.push_output("پاسخ کامل جدید", Some("en-US"));
        transcripts.push_input(" ادامه", None);
        assert_eq!(
            transcripts.take_output(),
            Some(("پاسخ کامل جدید".to_owned(), "en-US".to_owned())),
        );
        assert_eq!(
            transcripts.take_input(),
            Some(("سلام کاربر ادامه".to_owned(), "fa-IR".to_owned())),
        );

        // A second interruption with no new output cannot leak language or text either.
        transcripts.push_output("old", Some("de-DE"));
        transcripts.clear_output();
        transcripts.push_output("fresh", None);
        assert_eq!(
            transcripts.take_output(),
            Some(("fresh".to_owned(), String::new())),
        );
    }

    #[test]
    fn transcript_payload_accepts_nested_and_top_level_api_shapes() {
        let nested = json!({
            "serverContent": {
                "inputTranscription": {"text": "hello"},
                "outputTranscription": {"text": "world"}
            }
        });
        let content = nested.get("serverContent");
        assert_eq!(
            transcription_payload(content, &nested, "inputTranscription")
                .and_then(|value| value.get("text")).and_then(Value::as_str),
            Some("hello"),
        );

        let top_level = json!({
            "inputTranscription": {"text": "in"},
            "outputTranscription": {"text": "out"}
        });
        assert_eq!(
            transcription_payload(None, &top_level, "outputTranscription")
                .and_then(|value| value.get("text")).and_then(Value::as_str),
            Some("out"),
        );
    }

    #[test]
    fn authentication_and_bad_setup_errors_are_not_retried() {
        assert!(is_fatal_api_error(&json!({"code": 401, "status": "UNAUTHENTICATED"})));
        assert!(is_fatal_api_error(&json!({"code": 400, "status": "INVALID_ARGUMENT"})));
        assert!(!is_fatal_api_error(&json!({"code": 429, "status": "RESOURCE_EXHAUSTED"})));
        assert!(!is_fatal_api_error(&json!({"code": 503, "status": "UNAVAILABLE"})));
    }
}


#[cfg(test)]
mod video_frame_validation_tests {
    use super::{video_mime_type, MAX_VIDEO_BYTES};

    #[test]
    fn validates_jpeg_and_native_png_frames_and_returns_the_exact_mime_type() {
        let mut jpeg = vec![0xff, 0xd8, 1, 2, 3, 4, 0xff, 0xd9];
        assert_eq!(video_mime_type(&jpeg), Some("image/jpeg"));

        let mut png = vec![0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a];
        png.extend_from_slice(&[b'I', b'E', b'N', b'D', 0xae, b'B', 0x60, 0x82]);
        assert_eq!(video_mime_type(&png), Some("image/png"));

        jpeg.pop();
        assert_eq!(video_mime_type(&jpeg), None);
        png.pop();
        assert_eq!(video_mime_type(&png), None);
    }

    #[test]
    fn rejects_empty_unknown_and_oversized_video_payloads() {
        assert_eq!(video_mime_type(&[]), None);
        assert_eq!(video_mime_type(b"not-an-image"), None);
        let mut oversized = vec![0u8; MAX_VIDEO_BYTES + 1];
        oversized[..2].copy_from_slice(&[0xff, 0xd8]);
        let len = oversized.len();
        oversized[len - 2..].copy_from_slice(&[0xff, 0xd9]);
        assert_eq!(video_mime_type(&oversized), None);
    }
}

#[cfg(test)]
mod backlog_guard_tests {
    use super::*;
    use std::pin::Pin;
    use std::task::{Context, Poll};

    struct Stalled;
    impl futures_util::Sink<Message> for Stalled {
        type Error = String;
        fn poll_ready(self: Pin<&mut Self>, _: &mut Context<'_>) -> Poll<Result<(), String>> {
            Poll::Pending
        }
        fn start_send(self: Pin<&mut Self>, _: Message) -> Result<(), String> {
            Ok(())
        }
        fn poll_flush(self: Pin<&mut Self>, _: &mut Context<'_>) -> Poll<Result<(), String>> {
            Poll::Pending
        }
        fn poll_close(self: Pin<&mut Self>, _: &mut Context<'_>) -> Poll<Result<(), String>> {
            Poll::Pending
        }
    }

    #[test]
    fn video_backlog_keeps_only_the_latest_frame() {
        let audio = super::super::Shared::new(Arc::new(AtomicU64::new(0)));
        let control = TransportControl::new(
            Arc::new(audio), Arc::new(AtomicBool::new(false)), Instant::now(),
        );
        assert!(control.queue_video(&[0xff, 0xd8, 1, 2, 3, 4, 0xff, 0xd9]));
        assert!(control.queue_video(&[0xff, 0xd8, 9, 2, 3, 4, 0xff, 0xd9]));
        assert_eq!(control.take_video().map(|f| f.bytes[2]), Some(9));
        assert!(control.take_video().is_none());
    }

    #[test]
    fn missing_audio_at_start_does_not_end_the_session() {
        let silent = json!({"type": "audio_unavailable", "message": "audio device failure: Access is denied."});
        assert!(!is_fatal_audio_event(&silent.to_string()));
        assert!(is_fatal_audio_event(&json!({"type": "error", "message": "device lost"}).to_string()));
    }

    #[test]
    fn startup_and_active_transport_share_the_same_cancellation_token() {
        let stopped = Arc::new(AtomicBool::new(false));
        let shared = Arc::new(super::super::Shared::new(Arc::new(AtomicU64::new(0))));
        let control = TransportControl::new(shared, Arc::clone(&stopped), Instant::now());

        control.stopped.store(true, Ordering::Release);

        assert!(stopped.load(Ordering::Acquire));
        assert!(Arc::ptr_eq(&control.stopped, &stopped));
    }

    #[tokio::test]
    async fn warm_session_expires_when_audio_activation_is_idle() {
        let (_sender, receiver) = tokio::sync::oneshot::channel::<()>();
        let stopped = AtomicBool::new(false);
        assert!(wait_for_activation(receiver, Duration::from_millis(5), &stopped).await.is_none());
    }

    #[tokio::test]
    async fn consent_revocation_wakes_the_pending_live_startup() {
        let stopped = Arc::new(AtomicBool::new(false));
        let shared = Arc::new(super::super::Shared::new(Arc::new(AtomicU64::new(0))));
        let control = TransportControl::new(
            shared, Arc::clone(&stopped), Instant::now(),
        );
        let revoke = Arc::clone(&stopped);
        tokio::spawn(async move {
            tokio::time::sleep(Duration::from_millis(5)).await;
            revoke.store(true, Ordering::Release);
        });

        tokio::time::timeout(Duration::from_secs(1), wait_for_stopped(&control.stopped))
            .await
            .expect("consent revocation should wake startup");
        assert!(stopped.load(Ordering::Acquire));
    }

    #[tokio::test]
    async fn stalled_upload_fails_instead_of_waiting() {
        let sent = send_message(&mut Stalled, Message::Text("x".into())).await;
        assert_eq!(sent, Err("WebSocket send timed out".to_owned()));
    }

    #[test]
    fn tool_responses_are_validated_bounded_and_wrapped_for_the_live_protocol() {
        let control = TransportControl::new(
            Arc::new(super::super::Shared::new(Arc::new(AtomicU64::new(0)))),
            Arc::new(AtomicBool::new(false)),
            Instant::now(),
        );
        assert!(!control.queue_tool_response("not json"));
        assert!(!control.queue_tool_response("[]"));
        assert!(!control.queue_tool_response(r#"[{"id":"","name":"a","response":{}}]"#));
        assert!(!control.queue_tool_response(r#"[{"id":"1","name":"a","response":"text"}]"#));
        assert!(control.queue_tool_response(r#"[{"id":"1","name":"desktop_screen","response":{"output":"ok"}}]"#));
        let sent = control.take_tool_response().expect("queued");
        assert_eq!(sent["toolResponse"]["functionResponses"][0]["id"], "1");
        assert!(control.take_tool_response().is_none());
        control.stopped.store(true, Ordering::Release);
        assert!(!control.queue_tool_response(r#"[{"id":"1","name":"a","response":{}}]"#));
    }
}

#[cfg(test)]
mod close_detail_tests {
    use super::close_detail;

    #[test]
    fn keeps_code_and_reason_without_the_api_key() {
        let detail = close_detail(Some((1008, "bad key SECRET\nmore".to_owned())), "SECRET");
        assert_eq!(detail, " (code 1008: bad key [redacted] more)");
        assert_eq!(close_detail(Some((1011, String::new())), "SECRET"), " (code 1011)");
        assert_eq!(close_detail(None, "SECRET"), " (no close code)");
    }
}

#[cfg(test)]
mod startup_budget_tests {
    use super::*;

    #[test]
    fn startup_deadline_caps_each_phase_and_does_not_change_reconnect_policy() {
        let now = Instant::now();
        let deadline = now + Duration::from_secs(40);
        assert_eq!(
            bounded_phase_timeout(now, Some(deadline), CONNECT_TIMEOUT),
            Some(CONNECT_TIMEOUT),
        );
        assert_eq!(
            bounded_phase_timeout(deadline - Duration::from_secs(3), Some(deadline), SETUP_TIMEOUT),
            Some(Duration::from_secs(3)),
        );
        assert_eq!(bounded_phase_timeout(deadline, Some(deadline), CONNECT_TIMEOUT), None);
        assert_eq!(bounded_phase_timeout(now, None, SETUP_TIMEOUT), Some(SETUP_TIMEOUT));
    }

    #[test]
    fn binary_json_frames_are_read_as_text() {
        let frame = Message::Binary(br#"{"setupComplete":{}}"#.to_vec().into());
        assert!(matches!(super::text_frame(frame), Message::Text(t) if t.as_str().contains("setupComplete")));
        assert!(matches!(super::text_frame(Message::Binary(vec![0xff].into())), Message::Binary(_)));
    }

    /// The whole handshake against a local server that answers like Google does: binary JSON.
    #[tokio::test]
    async fn setup_completes_when_the_server_answers_in_binary_frames() {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.expect("bind");
        let url = format!("ws://{}", listener.local_addr().expect("addr"));
        let server = tokio::spawn(async move {
            let (tcp, _) = listener.accept().await.expect("accept");
            let mut socket = tokio_tungstenite::accept_async(tcp).await.expect("upgrade");
            let setup = socket.next().await.expect("setup").expect("frame");
            socket.send(Message::Binary(br#"{"setupComplete":{}}"#.to_vec().into())).await.expect("reply");
            setup.into_text().expect("text").to_string()
        });
        let connected = connect_live_endpoint(
            SecretString::new(url), &AtomicBool::new(false), "key",
            &json!({"setup": {"model": "models/m"}}), &mut None, None,
        ).await;
        assert!(connected.is_ok());
        assert!(server.await.expect("server").contains("models/m"));
    }
}

#[cfg(test)]
mod proactive_tests {
    use super::{may_react, screen_changed};
    use std::time::Duration;

    #[test]
    fn reacts_to_a_settled_change_when_nobody_is_talking() {
        let (long, short) = (Duration::from_secs(20), Duration::from_secs(1));
        assert!(screen_changed(0, 100) && screen_changed(100_000, 90_000));
        assert!(!screen_changed(100_000, 101_000));
        assert!(may_react(long, Some(long), false));
        assert!(!may_react(short, Some(long), false));
        assert!(!may_react(long, Some(short), false));
        assert!(!may_react(long, None, false));
        assert!(!may_react(long, Some(long), true));
    }
}

#[cfg(test)]
mod quota_tests {
    use super::is_quota_error;

    #[test]
    fn quota_failures_are_recognised() {
        assert!(is_quota_error("Gemini WebSocket handshake returned HTTP 429"));
        assert!(is_quota_error("close frame (1011: You exceeded your current quota)"));
        assert!(!is_quota_error("WebSocket receive failed"));
    }

    #[test]
    fn a_fresh_session_gets_the_newest_turns() {
        let mut history = std::collections::VecDeque::new();
        for index in 0..20 {
            super::remember_turn(&mut history, "user", &format!("{index} {}", "x".repeat(1_000)));
        }
        assert!(history.len() < 20 && history.back().unwrap().starts_with("user: 19 "));
        let base = serde_json::json!({"setup":{"systemInstruction":{"parts":[{"text":"hi"}]}}});
        let setup = super::setup_with_history(&base, &history);
        assert!(setup["setup"]["systemInstruction"]["parts"][1]["text"].as_str().unwrap().contains("user: 19 "));
    }
}

#[cfg(test)]
mod grounding_tests {
    use super::*;

    #[test]
    fn only_web_links_become_sources() {
        let content = json!({"groundingMetadata": {"groundingChunks": [
            {"web": {"uri": "https://a.example", "title": "A"}},
            {"web": {"uri": "file:///c:/x"}},
            {"retrievedContext": {}}
        ]}});
        assert_eq!(grounding_sources(Some(&content)), vec![json!({"title": "A", "url": "https://a.example"})]);
        assert!(grounding_sources(None).is_empty());
    }
}
