//! Host adapter for the application-owned live Voice transport port.
use kira_app::credentials::SecretLease;
use kira_app::voice::{
    GeminiLiveConfig, LiveVoiceTransport, LiveVoiceTransportFactory, VoiceError,
};
use kira_voice_live_bridge::GeminiLiveTransport;
use serde_json::{json, Value};
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, OnceLock, Weak};
use std::time::{Duration, Instant};

pub struct HostGeminiLiveTransportFactory;

/// Executes a tool the live model called (OPT-081). It may block, for example while the
/// owner is asked to approve; authorization stays inside the implementation, so a live
/// tool call is gated exactly like the same tool called from chat.
pub trait LiveToolExecutor: Send + Sync {
    fn call(&self, id: &str, name: &str, args: &Value) -> Value;
    /// The model cancelled these call ids; matching `call`s should stop promptly.
    fn cancel(&self, ids: &[String]);
    /// Gemini function declarations for the session being started (empty = no tools).
    fn declarations(&self) -> Vec<Value> {
        Vec::new()
    }
    /// Extra system-instruction text for a session that has tools.
    fn guidance(&self) -> Option<String> {
        None
    }
    /// A finished spoken turn (`user` or `assistant`), so voice is remembered like text.
    fn record_turn(&self, _role: &str, _text: &str) {}
}

/// Executor installed after the Host has built its tool factories (the voice service is
/// created earlier). Until [`DeferredLiveTools::install`] runs it exposes and runs nothing.
#[derive(Default)]
pub struct DeferredLiveTools(OnceLock<Arc<dyn LiveToolExecutor>>);

impl DeferredLiveTools {
    pub fn install(&self, executor: Arc<dyn LiveToolExecutor>) -> bool {
        self.0.set(executor).is_ok()
    }
}

impl LiveToolExecutor for DeferredLiveTools {
    fn call(&self, id: &str, name: &str, args: &Value) -> Value {
        match self.0.get() {
            Some(executor) => executor.call(id, name, args),
            None => json!({"error": "tools are not ready yet"}),
        }
    }
    fn cancel(&self, ids: &[String]) {
        if let Some(executor) = self.0.get() {
            executor.cancel(ids);
        }
    }
    fn declarations(&self) -> Vec<Value> {
        self.0.get().map(|executor| executor.declarations()).unwrap_or_default()
    }
    fn guidance(&self) -> Option<String> {
        self.0.get().and_then(|executor| executor.guidance())
    }
    fn record_turn(&self, role: &str, text: &str) {
        if let Some(executor) = self.0.get() {
            executor.record_turn(role, text);
        }
    }
}

/// Add the tool declarations (and guidance) to a Live setup payload. With no declarations the
/// payload is returned unchanged, so a character without tools keeps a plain voice session.
fn setup_with_tools(payload: &str, declarations: Vec<Value>, guidance: Option<String>) -> Result<String, ()> {
    if declarations.is_empty() {
        return Ok(payload.to_owned());
    }
    let mut setup: Value = serde_json::from_str(payload).map_err(|_| ())?;
    let object = setup.get_mut("setup").and_then(Value::as_object_mut).ok_or(())?;
    let tools = object.entry("tools").or_insert_with(|| json!([]));
    tools.as_array_mut().ok_or(())?.push(json!({"functionDeclarations": declarations}));
    if let Some(text) = guidance.filter(|text| !text.trim().is_empty()) {
        let instruction = object.entry("systemInstruction").or_insert_with(|| json!({"parts": []}));
        let parts = instruction.get_mut("parts").and_then(Value::as_array_mut).ok_or(())?;
        parts.push(json!({"text": text}));
    }
    Ok(setup.to_string())
}

/// Without compression Google ends an audio+video session after about 2 minutes (audio only:
/// about 15). The window slides: at the trigger, old turns are dropped down to the target while the
/// system instruction stays. Kept small because every reply is billed for the whole window against
/// the free 65K tokens-per-minute limit.
const COMPRESSION_TRIGGER_TOKENS: u32 = 16_000;
const COMPRESSION_TARGET_TOKENS: u32 = 8_000;

/// Add context-window compression to a Live setup payload; an explicit setting is kept.
fn setup_with_compression(payload: &str) -> Result<String, ()> {
    let mut setup: Value = serde_json::from_str(payload).map_err(|_| ())?;
    let object = setup.get_mut("setup").and_then(Value::as_object_mut).ok_or(())?;
    object.entry("contextWindowCompression").or_insert_with(|| {
        json!({
            "triggerTokens": COMPRESSION_TRIGGER_TOKENS,
            "slidingWindow": {"targetTokens": COMPRESSION_TARGET_TOKENS}
        })
    });
    Ok(setup.to_string())
}

/// Where tool results go back to the live session.
pub trait LiveToolSink: Send + Sync {
    fn send(&self, function_responses: &str) -> bool;
}

struct WeakTransportSink(Weak<GeminiLiveTransport>);

impl LiveToolSink for WeakTransportSink {
    fn send(&self, function_responses: &str) -> bool {
        self.0.upgrade().is_some_and(|transport| transport.send_tool_response(function_responses))
    }
}

const MAX_LIVE_TOOL_CALLS_IN_FLIGHT: usize = 4;

/// Runs `tool_call` events from one live session through the executor. Events of any other
/// kind are ignored; without an executor nothing runs and the model is not answered.
pub struct LiveToolRelay {
    executor: Arc<dyn LiveToolExecutor>,
    sink: Arc<dyn LiveToolSink>,
    in_flight: Arc<AtomicUsize>,
    running: Arc<Mutex<Vec<String>>>,
    /// Marks the host resolved to screen positions, waiting to reach the island as events.
    marks: Arc<Mutex<Vec<String>>>,
    sources: Mutex<Vec<String>>,
}

/// A session that ends must not leave its tool calls driving the computer.
impl Drop for LiveToolRelay {
    fn drop(&mut self) {
        let ids = self.running.lock().unwrap_or_else(|p| p.into_inner()).clone();
        if !ids.is_empty() {
            self.executor.cancel(&ids);
        }
    }
}

impl LiveToolRelay {
    pub fn new(executor: Arc<dyn LiveToolExecutor>, sink: Arc<dyn LiveToolSink>) -> Self {
        Self { executor, sink, in_flight: Arc::new(AtomicUsize::new(0)), running: Arc::default(), marks: Arc::default(), sources: Mutex::default() }
    }

    pub fn take_marks(&self) -> Vec<String> {
        std::mem::take(&mut *self.marks.lock().unwrap_or_else(|p| p.into_inner()))
    }

    pub fn in_flight(&self) -> usize {
        self.in_flight.load(Ordering::Acquire)
    }

    fn reply(sink: &Arc<dyn LiveToolSink>, id: &str, name: &str, response: Value) {
        let response = if response.is_object() { response } else { json!({"output": response}) };
        let _ = sink.send(&json!([{"id": id, "name": name, "response": response}]).to_string());
    }

    pub fn handle_event(&self, message: &str) {
        let Ok(event) = serde_json::from_str::<Value>(message) else {
            return;
        };
        match event.get("type").and_then(Value::as_str) {
            Some("tool_call_cancellation") => {
                let ids: Vec<String> = event["details"]["ids"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(|id| id.as_str().map(str::to_owned))
                    .collect();
                if !ids.is_empty() {
                    self.executor.cancel(&ids);
                }
            }
            Some("transcript") => {
                let details = &event["details"];
                if let (Some(role), Some(text)) = (details["role"].as_str(), details["text"].as_str()) {
                    let sources = if role == "assistant" {
                        std::mem::take(&mut *self.sources.lock().unwrap_or_else(|p| p.into_inner()))
                    } else {
                        Vec::new()
                    };
                    if sources.is_empty() {
                        self.executor.record_turn(role, text);
                    } else {
                        self.executor.record_turn(role, &format!("{text}\n\n{}", sources.join("\n")));
                    }
                }
            }
            Some("sources") => {
                let mut sources = self.sources.lock().unwrap_or_else(|p| p.into_inner());
                for item in event["details"]["items"].as_array().into_iter().flatten() {
                    let line = format!("- {} {}", item["title"].as_str().unwrap_or(""), item["url"].as_str().unwrap_or(""));
                    if sources.len() < 5 && !sources.contains(&line) {
                        sources.push(line);
                    }
                }
            }
            Some("tool_call") => {
                for call in event["details"]["functionCalls"].as_array().into_iter().flatten() {
                    let (Some(id), Some(name)) = (
                        call.get("id").and_then(Value::as_str),
                        call.get("name").and_then(Value::as_str),
                    ) else {
                        continue;
                    };
                    let (id, name) = (id.to_owned(), name.to_owned());
                    let args = call.get("args").cloned().unwrap_or_else(|| json!({}));
                    if self.in_flight.fetch_add(1, Ordering::AcqRel) >= MAX_LIVE_TOOL_CALLS_IN_FLIGHT {
                        self.in_flight.fetch_sub(1, Ordering::AcqRel);
                        Self::reply(&self.sink, &id, &name,
                            json!({"error": "too many tool calls are running; try again"}));
                        continue;
                    }
                    let (executor, sink, in_flight) =
                        (Arc::clone(&self.executor), Arc::clone(&self.sink), Arc::clone(&self.in_flight));
                    let (worker_id, worker_name) = (id.clone(), name.clone());
                    let running = Arc::clone(&self.running);
                    let marks = Arc::clone(&self.marks);
                    running.lock().unwrap_or_else(|p| p.into_inner()).push(id.clone());
                    let spawned = std::thread::Builder::new()
                        .name("kira-live-tool".to_owned())
                        .spawn(move || {
                            let response = catch_unwind(AssertUnwindSafe(|| {
                                executor.call(&worker_id, &worker_name, &args)
                            }))
                            .unwrap_or_else(|_| json!({"error": "tool failed unexpectedly"}));
                            running.lock().unwrap_or_else(|p| p.into_inner()).retain(|id| id != &worker_id);
                            if let Some(mark) = response.get("mark").and_then(Value::as_str) {
                                let event = json!({"type": "mark", "details": {"mark": mark, "label": response["label"]}});
                                marks.lock().unwrap_or_else(|p| p.into_inner()).push(event.to_string());
                            }
                            Self::reply(&sink, &worker_id, &worker_name, response);
                            in_flight.fetch_sub(1, Ordering::AcqRel);
                        });
                    if spawned.is_err() {
                        self.in_flight.fetch_sub(1, Ordering::AcqRel);
                        Self::reply(&self.sink, &id, &name, json!({"error": "tool could not start"}));
                    }
                }
            }
            _ => {}
        }
    }
}

/// Factory for sessions whose model may call host tools. The plain
/// [`HostGeminiLiveTransportFactory`] keeps tool calls unanswered and unexecuted.
pub struct HostGeminiLiveToolFactory {
    executor: Arc<dyn LiveToolExecutor>,
}

impl HostGeminiLiveToolFactory {
    pub fn new(executor: Arc<dyn LiveToolExecutor>) -> Self {
        Self { executor }
    }
}

struct HostGeminiLiveTransport {
    transport: Arc<GeminiLiveTransport>,
    relay: Option<LiveToolRelay>,
    pending_events: Mutex<Vec<String>>,
}

fn setup_payload_for_model(payload: &str, model: &str) -> Result<String, VoiceError> {
    let mut setup: Value = serde_json::from_str(payload)
        .map_err(|_| VoiceError::LiveInitializationFailed)?;
    let object = setup.get_mut("setup").and_then(Value::as_object_mut)
        .ok_or(VoiceError::LiveInitializationFailed)?;
    object.insert(
        "model".to_owned(),
        json!(format!("models/{}", model.trim_start_matches("models/"))),
    );
    Ok(setup.to_string())
}

const PRIMARY_GEMINI_LIVE_MODEL: &str = "gemini-4-live";
/// 4 Live leads: its free quota is far larger (Live 1 allows 20 sessions a day). After it: tried only when the one before it cannot connect.
const LIVE_FALLBACK_MODELS: [&str; 2] = ["gemini-live-1", "gemini-3.8-live"];
/// Total wall-clock budget for the entire startup chain, not per key/model attempt.
const LIVE_STARTUP_BUDGET: Duration = Duration::from_secs(75);

fn remaining_live_startup_budget_at(now: Instant, deadline: Instant) -> Option<Duration> {
    let remaining = deadline.checked_duration_since(now)?;
    (!remaining.is_zero()).then_some(remaining)
}

fn remaining_live_startup_budget(deadline: Instant) -> Option<Duration> {
    remaining_live_startup_budget_at(Instant::now(), deadline)
}

/// Resolve the model chain once, before opening a session. The active WebSocket and
/// its automatic reconnects retain the same setup/model; model fallback is startup-only.
/// A model or key that refuses search must not take voice down: after every attempt with it,
/// the same attempts follow without it.
fn with_search_fallback(mut payloads: Vec<String>) -> Vec<String> {
    let plain: Vec<String> = payloads
        .iter()
        .filter_map(|payload| {
            let mut setup: Value = serde_json::from_str(payload).ok()?;
            let tools = setup.pointer_mut("/setup/tools")?.as_array_mut()?;
            let before = tools.len();
            tools.retain(|tool| tool.get("googleSearch").is_none());
            (tools.len() < before).then(|| setup.to_string())
        })
        .collect();
    payloads.extend(plain);
    payloads
}

fn setup_payloads_for_live_models(
    payload: &str,
    configured_fallback: Option<&str>,
) -> Result<Vec<String>, VoiceError> {
    let mut setup: Value = serde_json::from_str(payload)
        .map_err(|_| VoiceError::LiveInitializationFailed)?;
    let object = setup.get_mut("setup").and_then(Value::as_object_mut)
        .ok_or(VoiceError::LiveInitializationFailed)?;
    let requested_primary = object.get("model").and_then(Value::as_str)
        .map(|model| model.trim().trim_start_matches("models/"))
        .filter(|model| !model.is_empty())
        .unwrap_or(PRIMARY_GEMINI_LIVE_MODEL);
    let primary = if ["gemini-live-1", "gemini-3.8-live"]
        .iter()
        .any(|legacy| requested_primary.eq_ignore_ascii_case(legacy))
    {
        PRIMARY_GEMINI_LIVE_MODEL.to_owned()
    } else {
        requested_primary.to_owned()
    };
    object.insert("model".to_owned(), json!(format!("models/{primary}")));
    let primary_payload = setup.to_string();

    // Startup-only chain: 4 Live, then Live 1, then 3.8 Live, each tried with every key. An
    // explicitly chosen other model (e.g. duplex) is used alone.
    let mut payloads = vec![primary_payload.clone()];
    if primary == PRIMARY_GEMINI_LIVE_MODEL {
        for model in LIVE_FALLBACK_MODELS {
            payloads.push(setup_payload_for_model(&primary_payload, model)?);
        }
    }
    if let Some(fallback) = configured_fallback
        .map(str::trim)
        .filter(|model| !model.is_empty())
    {
        let fallback = fallback.trim_start_matches("models/");
        let listed = fallback == primary
            || (primary == PRIMARY_GEMINI_LIVE_MODEL && LIVE_FALLBACK_MODELS.contains(&fallback));
        if !listed {
            payloads.push(setup_payload_for_model(&primary_payload, fallback)?);
        }
    }
    Ok(payloads)
}

/// Wait until the first model handshake succeeds or fails. A failed initial handshake is
/// returned to the key/model planner; established sessions keep their own reconnect policy.
fn wait_for_live_ready(
    transport: &GeminiLiveTransport,
    cancel: &AtomicBool,
    deadline: Instant,
) -> Result<Vec<String>, String> {
    let mut pending = Vec::new();
    loop {
        if cancel.load(Ordering::Acquire) {
            return Err("Gemini Live startup was cancelled".to_owned());
        }
        let mut connected = false;
        for event in transport.drain_events() {
            let parsed = serde_json::from_str::<Value>(&event).ok();
            match parsed.as_ref().and_then(|value| value.get("type")).and_then(Value::as_str) {
                Some("connected") => connected = true,
                Some("startup_failed") | Some("fatal_error") => {
                    let message = parsed.as_ref()
                        .and_then(|value| value.get("details"))
                        .and_then(|details| details.get("message"))
                        .and_then(Value::as_str)
                        .or_else(|| parsed.as_ref()
                            .and_then(|value| value.get("message"))
                            .and_then(Value::as_str))
                        .unwrap_or("Gemini Live rejected the initial connection");
                    return Err(message.to_owned());
                }
                _ => {}
            }
            // Preserve every event in the drained batch, including tool calls that may
            // arrive immediately after the connected event.
            pending.push(event);
        }
        if connected {
            return Ok(pending);
        }
        if transport.is_stopped() {
            return Err("Gemini Live stopped before connecting".to_owned());
        }
        if Instant::now() >= deadline {
            return Err("Gemini Live startup budget expired before the connection became ready".to_owned());
        }
        std::thread::sleep(Duration::from_millis(10));
    }
}

fn live_model_label(payload: &str) -> String {
    serde_json::from_str::<Value>(payload)
        .ok()
        .and_then(|value| value.get("setup")?.get("model")?.as_str().map(str::to_owned))
        .map(|model| model.trim_start_matches("models/").chars().take(80).collect())
        .filter(|model: &String| !model.is_empty())
        .unwrap_or_else(|| "configured Live model".to_owned())
}

fn safe_live_startup_detail(detail: &str, key: &SecretLease) -> String {
    let mut safe = detail.to_owned();
    if let Ok(secret) = key.as_str() {
        if !secret.is_empty() {
            safe = safe.replace(secret, "[REDACTED]");
        }
    }
    let bounded: String = safe.chars()
        .filter(|character| !character.is_control())
        .take(512)
        .collect();
    if bounded.trim().is_empty() {
        "Gemini Live did not provide diagnostic details.".to_owned()
    } else {
        bounded
    }
}

fn start_transport(
    config: GeminiLiveConfig,
    cancel: Arc<AtomicBool>,
    executor: Option<Arc<dyn LiveToolExecutor>>,
) -> Result<Box<dyn LiveVoiceTransport>, VoiceError> {
    let GeminiLiveConfig {
        api_key,
        fallback_api_keys,
        fallback_model,
        setup_payload,
        input_device,
        output_device,
        mic_gain,
        output_gain,
    } = config;
    let setup_payload = match &executor {
        Some(executor) => setup_with_tools(&setup_payload, executor.declarations(), executor.guidance())
            .map_err(|_| VoiceError::LiveInitializationFailedWithDetail(
                "Could not prepare the desktop tool declarations for Gemini Live.".to_owned()
            ))?,
        None => setup_payload,
    };

    let setup_payload =
        setup_with_compression(&setup_payload).map_err(|_| VoiceError::LiveInitializationFailed)?;

    // Keep the zeroizing leases alive until both model passes are complete. Each attempt
    // receives its own short-lived lease because the transport takes ownership of its key.
    let mut keys = Vec::with_capacity(1 + fallback_api_keys.len());
    keys.push(api_key);
    keys.extend(fallback_api_keys);
    let setup_payloads = with_search_fallback(setup_payloads_for_live_models(&setup_payload, fallback_model.as_deref())?);
    let startup_deadline = Instant::now() + LIVE_STARTUP_BUDGET;

    // Every model/key pair in preference order, so a running session can move on from a limit.
    let pairs: Vec<(usize, String)> = setup_payloads
        .iter()
        .flat_map(|payload| (0..keys.len()).map(move |key| (key, payload.clone())))
        .collect();

    let mut last_error = String::new();
    'models: for (model_index, model_payload) in setup_payloads.iter().cloned().enumerate() {
        let model_label = live_model_label(&model_payload);
        for (key_index, key) in keys.iter().enumerate() {
            if cancel.load(Ordering::Acquire) {
                return Err(VoiceError::NotReady);
            }
            let Some(remaining_budget) = remaining_live_startup_budget(startup_deadline) else {
                break 'models;
            };
            let attempt_key = SecretLease::new(key.as_bytes().to_vec())
                .map_err(|_| VoiceError::LiveInitializationFailedWithDetail(
                    "Could not create a short-lived Google API key lease.".to_owned()
                ))?;
            let transport = match GeminiLiveTransport::start(
                attempt_key,
                model_payload.clone(),
                input_device.clone(),
                output_device.clone(),
                mic_gain,
                output_gain,
                Duration::from_secs(15),
                remaining_budget,
                Arc::clone(&cancel),
                Arc::new(|event| kira_app::telemetry_runtime::record(event)),
            ) {
                Ok(transport) => Arc::new(transport),
                Err(error) => {
                    last_error = format!(
                        "{model_label} · Google key slot {}: {}",
                        key_index + 1,
                        safe_live_startup_detail(&error, key),
                    );
                    continue;
                }
            };
            let pending_events = match wait_for_live_ready(&transport, &cancel, startup_deadline) {
                Ok(events) => events,
                Err(error) => {
                    last_error = format!(
                        "{model_label} · Google key slot {}: {}",
                        key_index + 1,
                        safe_live_startup_detail(&error, key),
                    );
                    drop(transport);
                    continue;
                }
            };
            let current = model_index * keys.len() + key_index;
            let fallbacks = pairs[current + 1..]
                .iter()
                .chain(&pairs[..current])
                .filter_map(|(slot, payload)| {
                    let lease = SecretLease::new(keys[*slot].as_bytes().to_vec()).ok()?;
                    Some((lease, payload.clone()))
                })
                .collect();
            transport.set_fallbacks(fallbacks);
            let relay = executor.as_ref().map(|executor| {
                LiveToolRelay::new(
                    Arc::clone(executor),
                    Arc::new(WeakTransportSink(Arc::downgrade(&transport))),
                )
            });
            return Ok(Box::new(HostGeminiLiveTransport {
                transport,
                relay,
                pending_events: Mutex::new(pending_events),
            }));
        }
    }

    let budget_exhausted = remaining_live_startup_budget(startup_deadline).is_none();
    let detail = if last_error.is_empty() {
        "No Gemini Live startup attempt returned a diagnostic result.".to_owned()
    } else {
        last_error
    };
    let detail = if budget_exhausted {
        format!("{detail} · the 75-second startup budget expired; remaining configured model/key attempts were skipped")
    } else {
        detail
    };
    Err(VoiceError::LiveInitializationFailedWithDetail(detail))
}

impl LiveVoiceTransport for HostGeminiLiveTransport {
    fn failure_reason(&self) -> Option<String> {
        self.transport.last_failure()
    }

    fn send_video_frame(&self, jpeg: &[u8]) -> bool {
        self.transport.send_video_frame(jpeg)
    }

    fn clear_video_frame(&self) {
        self.transport.clear_video_frame();
    }

    fn drain_events(&self) -> Vec<String> {
        let mut events = match self.pending_events.lock() {
            Ok(mut pending) => std::mem::take(&mut *pending),
            Err(poisoned) => std::mem::take(&mut *poisoned.into_inner()),
        };
        events.extend(self.transport.drain_events());
        if let Some(relay) = &self.relay {
            for event in &events {
                relay.handle_event(event);
            }
            events.extend(relay.take_marks());
        }
        events
    }

    fn interrupt(&self) -> Result<u64, VoiceError> {
        self.transport
            .interrupt()
            .map_err(|_| VoiceError::LiveOperationFailed)
    }

    fn output_level(&self) -> f32 {
        self.transport.output_level()
    }

    fn is_stopped(&self) -> bool {
        self.transport.is_stopped()
    }
}

impl LiveVoiceTransportFactory for HostGeminiLiveTransportFactory {
    fn start(
        &self,
        config: GeminiLiveConfig,
        cancel: Arc<AtomicBool>,
    ) -> Result<Box<dyn LiveVoiceTransport>, VoiceError> {
        start_transport(config, cancel, None)
    }
}

impl LiveVoiceTransportFactory for HostGeminiLiveToolFactory {
    fn start(
        &self,
        config: GeminiLiveConfig,
        cancel: Arc<AtomicBool>,
    ) -> Result<Box<dyn LiveVoiceTransport>, VoiceError> {
        start_transport(config, cancel, Some(Arc::clone(&self.executor)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use kira_app::voice::GeminiLiveConfig;
    use std::sync::Mutex;
    use std::time::Duration;

    struct Recorder(Mutex<Vec<String>>);

    impl LiveToolSink for Recorder {
        fn send(&self, function_responses: &str) -> bool {
            self.0.lock().unwrap().push(function_responses.to_owned());
            true
        }
    }

    struct Echo {
        cancelled: Mutex<Vec<String>>,
    }

    impl LiveToolExecutor for Echo {
        fn call(&self, id: &str, name: &str, args: &Value) -> Value {
            match name {
                "boom" => panic!("executor panic"),
                "plain" => json!("not an object"),
                _ => json!({"output": format!("{id}:{}", args["x"])}),
            }
        }
        fn cancel(&self, ids: &[String]) {
            self.cancelled.lock().unwrap().extend_from_slice(ids);
        }
    }

    fn call_event(calls: Value) -> String {
        json!({"type": "tool_call", "details": {"functionCalls": calls}}).to_string()
    }

    #[test]
    fn startup_diagnostics_redact_credentials_bound_length_and_keep_model_identity() {
        let key = SecretLease::new(b"private-google-key".to_vec()).expect("test key");
        let detail = safe_live_startup_detail(
            "Gemini rejected setup with private-google-key and HTTP 401",
            &key,
        );
        assert!(!detail.contains("private-google-key"));
        assert!(detail.contains("[REDACTED]"));
        assert!(detail.contains("HTTP 401"));

        let long = "x".repeat(700);
        assert_eq!(safe_live_startup_detail(&long, &key).len(), 512);
        assert_eq!(
            live_model_label(r#"{"setup":{"model":"models/gemini-live-1"}}"#),
            "gemini-live-1"
        );
    }

    #[test]
    fn fallback_setup_payload_replaces_only_the_live_model() {
        let payload = r#"{"setup":{"model":"models/gemini-live-1","responseModalities":["AUDIO"]}}"#;
        let fallback = setup_payload_for_model(payload, "gemini-3.1-flash-live-preview")
            .expect("valid setup payload");
        let value: Value = serde_json::from_str(&fallback).expect("valid JSON");
        assert_eq!(value["setup"]["model"], "models/gemini-3.1-flash-live-preview");
        assert_eq!(value["setup"]["responseModalities"][0], "AUDIO");
    }


    fn models(payloads: &[String]) -> Vec<String> {
        payloads
            .iter()
            .map(|p| {
                let value: Value = serde_json::from_str(p).expect("setup JSON");
                value["setup"]["model"].as_str().expect("model").to_owned()
            })
            .collect()
    }

    #[test]
    fn default_live_route_tries_4_then_1_then_38() {
        let payload = r#"{"setup":{"responseModalities":["AUDIO"]}}"#;
        let payloads = setup_payloads_for_live_models(payload, None).expect("valid model route");
        assert_eq!(
            models(&payloads),
            ["models/gemini-4-live", "models/gemini-live-1", "models/gemini-3.8-live"]
        );
    }

    #[test]
    fn stored_live_1_and_38_models_start_at_4_live() {
        for legacy in ["gemini-live-1", "gemini-3.8-live"] {
            let payload = format!(r#"{{"setup":{{"model":"models/{legacy}"}}}}"#);
            let payloads = setup_payloads_for_live_models(&payload, Some("gemini-4-live"))
                .expect("legacy setup payload should normalize");
            assert_eq!(
                models(&payloads),
                ["models/gemini-4-live", "models/gemini-live-1", "models/gemini-3.8-live"]
            );
        }
    }

    #[test]
    fn configured_live_fallback_is_respected_without_changing_primary() {
        let payload = r#"{"setup":{"model":"models/gemini-live-1"}}"#;
        let payloads = setup_payloads_for_live_models(payload, Some("gemini-live-custom"))
            .expect("valid model chain");
        let primary: Value = serde_json::from_str(&payloads[0]).expect("primary JSON");
        let fallback: Value = serde_json::from_str(payloads.last().unwrap()).expect("fallback JSON");
        assert_eq!(primary["setup"]["model"], "models/gemini-4-live");
        assert_eq!(fallback["setup"]["model"], "models/gemini-live-custom");
    }

    #[test]
    fn explicit_non_gemini_live_1_primary_is_preserved_without_implicit_fallback() {
        let payload = r#"{"setup":{"model":"models/gemini-live-duplex-1"}}"#;
        let payloads = setup_payloads_for_live_models(payload, None)
            .expect("valid model chain");
        assert_eq!(payloads.len(), 1);
        let primary: Value = serde_json::from_str(&payloads[0]).expect("primary JSON");
        assert_eq!(primary["setup"]["model"], "models/gemini-live-duplex-1");
    }

    fn wait_for(sink: &Recorder, count: usize) -> Vec<Value> {
        for _ in 0..300 {
            if sink.0.lock().unwrap().len() >= count {
                break;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        sink.0.lock().unwrap().iter().map(|m| serde_json::from_str(m).unwrap()).collect()
    }

    #[test]
    fn live_tool_calls_run_through_the_executor_and_answer_the_model() {
        let sink = Arc::new(Recorder(Mutex::new(Vec::new())));
        let executor = Arc::new(Echo { cancelled: Mutex::new(Vec::new()) });
        let relay = LiveToolRelay::new(executor.clone(), sink.clone());
        relay.handle_event(&call_event(json!([{"id": "c1", "name": "desktop_screen", "args": {"x": 5}}])));
        relay.handle_event(&call_event(json!([{"id": "c2", "name": "boom", "args": {}}])));
        relay.handle_event(&call_event(json!([{"id": "c3", "name": "plain", "args": {}}])));
        // Malformed calls and unrelated events are ignored.
        relay.handle_event(&call_event(json!([{"name": "no_id"}])));
        relay.handle_event(r#"{"type":"usage","details":{}}"#);
        relay.handle_event("not json");
        relay.handle_event(&json!({"type": "tool_call_cancellation", "details": {"ids": ["c9"]}}).to_string());

        let responses = wait_for(&sink, 3);
        assert_eq!(responses.len(), 3, "{responses:?}");
        let by_id = |id: &str| {
            responses.iter().find(|r| r[0]["id"] == id)
                .unwrap_or_else(|| panic!("{id}: {responses:?}"))[0].clone()
        };
        assert_eq!(by_id("c1")["name"], "desktop_screen");
        assert_eq!(by_id("c1")["response"]["output"], "c1:5");
        assert!(by_id("c2")["response"]["error"].as_str().unwrap().contains("unexpectedly"));
        assert_eq!(by_id("c3")["response"]["output"], "not an object");
        assert_eq!(*executor.cancelled.lock().unwrap(), vec!["c9".to_owned()]);
        for _ in 0..300 {
            if relay.in_flight() == 0 {
                break;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        assert_eq!(relay.in_flight(), 0);
    }

    struct Blocking(Mutex<bool>, std::sync::Condvar);

    impl LiveToolExecutor for Blocking {
        fn call(&self, _: &str, _: &str, _: &Value) -> Value {
            let mut released = self.0.lock().unwrap();
            while !*released {
                released = self.1.wait(released).unwrap();
            }
            json!({"output": "done"})
        }
        fn cancel(&self, _: &[String]) {}
    }

    #[test]
    fn a_fifth_concurrent_live_tool_call_is_refused_not_queued() {
        let sink = Arc::new(Recorder(Mutex::new(Vec::new())));
        let executor = Arc::new(Blocking(Mutex::new(false), std::sync::Condvar::new()));
        let relay = LiveToolRelay::new(executor.clone(), sink.clone());
        for n in 0..5 {
            relay.handle_event(&call_event(json!([{"id": format!("c{n}"), "name": "slow", "args": {}}])));
        }
        let busy = wait_for(&sink, 1);
        assert_eq!(busy.len(), 1);
        assert_eq!(busy[0][0]["id"], "c4");
        assert!(busy[0][0]["response"]["error"].as_str().unwrap().contains("too many"));
        *executor.0.lock().unwrap() = true;
        executor.1.notify_all();
        assert_eq!(wait_for(&sink, 5).len(), 5);
    }

    #[test]
    fn search_falls_back_to_the_same_session_without_it() {
        let with = r#"{"setup":{"tools":[{"googleSearch":{}},{"functionDeclarations":[]}]}}"#.to_owned();
        let out = with_search_fallback(vec![with.clone()]);
        assert_eq!(out, vec![with, r#"{"setup":{"tools":[{"functionDeclarations":[]}]}}"#.to_owned()]);
        assert_eq!(with_search_fallback(vec!["{}".to_owned()]).len(), 1);
    }

    #[test]
    fn tools_and_guidance_are_merged_into_the_live_setup_only_when_there_are_tools() {
        let base = r#"{"setup":{"model":"models/m","systemInstruction":{"parts":[{"text":"hi"}]}}}"#;
        assert_eq!(setup_with_tools(base, vec![], Some("g".into())).unwrap(), base);
        let merged: Value = serde_json::from_str(
            &setup_with_tools(base, vec![json!({"name": "desktop_screen"})], Some("see".into())).unwrap(),
        ).unwrap();
        assert_eq!(merged["setup"]["tools"][0]["functionDeclarations"][0]["name"], "desktop_screen");
        assert_eq!(merged["setup"]["systemInstruction"]["parts"][1]["text"], "see");
        assert_eq!(merged["setup"]["systemInstruction"]["parts"][0]["text"], "hi");
        let bare = setup_with_tools(r#"{"setup":{}}"#, vec![json!({"name": "a"})], Some("x".into())).unwrap();
        let bare: Value = serde_json::from_str(&bare).unwrap();
        assert_eq!(bare["setup"]["systemInstruction"]["parts"][0]["text"], "x");
        assert!(setup_with_tools("nope", vec![json!({})], None).is_err());
        assert!(setup_with_tools(r#"{"x":1}"#, vec![json!({})], None).is_err());
    }

    #[test]
    fn long_sessions_get_context_compression_unless_one_is_already_set() {
        let added: Value = serde_json::from_str(
            &setup_with_compression(r#"{"setup":{"model":"models/m"}}"#).unwrap(),
        )
        .unwrap();
        let compression = &added["setup"]["contextWindowCompression"];
        assert_eq!(compression["triggerTokens"], 16_000);
        assert_eq!(compression["slidingWindow"]["targetTokens"], 8_000);
        assert_eq!(added["setup"]["model"], "models/m");
        let kept: Value = serde_json::from_str(
            &setup_with_compression(r#"{"setup":{"contextWindowCompression":{"triggerTokens":9}}}"#)
                .unwrap(),
        )
        .unwrap();
        assert_eq!(kept["setup"]["contextWindowCompression"]["triggerTokens"], 9);
        assert!(setup_with_compression("nope").is_err());
        assert!(setup_with_compression(r#"{"x":1}"#).is_err());
    }

    #[test]
    fn deferred_tools_do_nothing_until_installed() {
        let deferred = DeferredLiveTools::default();
        assert!(deferred.declarations().is_empty() && deferred.guidance().is_none());
        assert!(deferred.call("1", "x", &json!({}))["error"].as_str().is_some());
        let executor = Arc::new(Echo { cancelled: Mutex::new(Vec::new()) });
        assert!(deferred.install(executor.clone()));
        assert!(!deferred.install(executor));
        assert_eq!(deferred.call("1", "t", &json!({"x": 2}))["output"], "1:2");
    }

    #[test]
    fn startup_cancellation_is_forwarded_to_the_live_bridge() {
        let result = HostGeminiLiveTransportFactory.start(
            GeminiLiveConfig {
                api_key: kira_app::credentials::SecretLease::new(b"test-key".to_vec())
                    .expect("test credential lease"),
                setup_payload: r#"{"setup":{}}"#.into(),
                input_device: "unused-input".into(),
                output_device: "unused-output".into(),
                mic_gain: 1.0,
                output_gain: 1.0,
                fallback_api_keys: Vec::new(),
                fallback_model: None,
            },
            Arc::new(AtomicBool::new(true)),
        );
        // a start cancelled before any attempt is reported as not ready, not as a failure
        assert!(matches!(result, Err(VoiceError::NotReady)));
    }

    #[test]
    fn bridge_initialization_failure_is_mapped_to_the_safe_voice_error() {
        let result = HostGeminiLiveTransportFactory.start(
            GeminiLiveConfig {
                api_key: kira_app::credentials::SecretLease::new(b"test-key".to_vec())
                    .expect("test credential lease"),
                setup_payload: String::new(),
                input_device: String::new(),
                output_device: String::new(),
                mic_gain: 1.0,
                output_gain: 1.0,
                fallback_api_keys: Vec::new(),
                fallback_model: None,
            },
            Arc::new(AtomicBool::new(false)),
        );
        assert!(matches!(result, Err(VoiceError::LiveInitializationFailed)));
    }
}

#[cfg(test)]
mod live_startup_budget_tests {
    use super::*;

    #[test]
    fn remaining_startup_budget_is_shared_and_expires_at_the_deadline() {
        let now = Instant::now();
        let deadline = now + Duration::from_secs(75);
        assert_eq!(
            remaining_live_startup_budget_at(now, deadline),
            Some(Duration::from_secs(75)),
        );
        assert_eq!(
            remaining_live_startup_budget_at(now + Duration::from_secs(30), deadline),
            Some(Duration::from_secs(45)),
        );
        assert_eq!(remaining_live_startup_budget_at(deadline, deadline), None);
        assert_eq!(
            remaining_live_startup_budget_at(deadline + Duration::from_millis(1), deadline),
            None,
        );
    }
}
