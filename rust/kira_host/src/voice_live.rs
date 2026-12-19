//! Host adapter for the application-owned live Voice transport port.
use kira_app::voice::{
    GeminiLiveConfig, LiveVoiceTransport, LiveVoiceTransportFactory, VoiceError,
};
use kira_voice_live_bridge::GeminiLiveTransport;
use serde_json::{json, Value};
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Weak};
use std::time::Duration;

pub struct HostGeminiLiveTransportFactory;

// Bound the preconnected socket's wait for the user-consented audio runtime.
// App-start prewarming remains disabled; this timeout applies only after voice.command start.
const LIVE_WARM_IDLE_TIMEOUT: Duration = Duration::from_secs(30);

/// Executes a tool the live model called (OPT-081). It may block, for example while the
/// owner is asked to approve; authorization stays inside the implementation, so a live
/// tool call is gated exactly like the same tool called from chat.
pub trait LiveToolExecutor: Send + Sync {
    fn call(&self, id: &str, name: &str, args: &Value) -> Value;
    /// The model cancelled these call ids; matching `call`s should stop promptly.
    fn cancel(&self, ids: &[String]);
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
}

impl LiveToolRelay {
    pub fn new(executor: Arc<dyn LiveToolExecutor>, sink: Arc<dyn LiveToolSink>) -> Self {
        Self { executor, sink, in_flight: Arc::new(AtomicUsize::new(0)) }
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
                    let spawned = std::thread::Builder::new()
                        .name("kira-live-tool".to_owned())
                        .spawn(move || {
                            let response = catch_unwind(AssertUnwindSafe(|| {
                                executor.call(&worker_id, &worker_name, &args)
                            }))
                            .unwrap_or_else(|_| json!({"error": "tool failed unexpectedly"}));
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
}

fn start_transport(
    config: GeminiLiveConfig,
    executor: Option<Arc<dyn LiveToolExecutor>>,
    cancel: Arc<AtomicBool>,
) -> Result<Box<dyn LiveVoiceTransport>, VoiceError> {
    // Transfer the move-only vault lease directly to the bridge; no plaintext String copy.
    let GeminiLiveConfig {
        api_key,
        setup_payload,
        input_device,
        output_device,
        mic_gain,
        output_gain,
    } = config;
    let transport = Arc::new(
        GeminiLiveTransport::start(
            api_key,
            setup_payload,
            input_device,
            output_device,
            mic_gain,
            output_gain,
            LIVE_WARM_IDLE_TIMEOUT,
            cancel,
        )
        .map_err(|_| VoiceError::LiveInitializationFailed)?,
    );
    let relay = executor.map(|executor| {
        LiveToolRelay::new(executor, Arc::new(WeakTransportSink(Arc::downgrade(&transport))))
    });
    Ok(Box::new(HostGeminiLiveTransport { transport, relay }))
}

impl LiveVoiceTransport for HostGeminiLiveTransport {
    fn send_video_frame(&self, jpeg: &[u8]) -> bool {
        self.transport.send_video_frame(jpeg)
    }

    fn clear_video_frame(&self) {
        self.transport.clear_video_frame();
    }

    fn drain_events(&self) -> Vec<String> {
        let events = self.transport.drain_events();
        if let Some(relay) = &self.relay {
            for event in &events {
                relay.handle_event(event);
            }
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
        start_transport(config, None, cancel)
    }
}

impl LiveVoiceTransportFactory for HostGeminiLiveToolFactory {
    fn start(
        &self,
        config: GeminiLiveConfig,
        cancel: Arc<AtomicBool>,
    ) -> Result<Box<dyn LiveVoiceTransport>, VoiceError> {
        start_transport(config, Some(Arc::clone(&self.executor)), cancel)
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
    fn bridge_initialization_failure_is_mapped_to_the_safe_voice_error() {
        let result = HostGeminiLiveTransportFactory.start(GeminiLiveConfig {
            api_key: kira_app::credentials::SecretLease::new(b"test-key".to_vec()).unwrap(),
            setup_payload: r#"{"setup":{}}"#.into(),
            input_device: String::new(),
            output_device: String::new(),
            mic_gain: 1.0,
            output_gain: 1.0,
        }, Arc::new(AtomicBool::new(false)));
        assert!(matches!(result, Err(VoiceError::LiveInitializationFailed)));
    }
}
