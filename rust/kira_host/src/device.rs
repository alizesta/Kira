//! Commands that depend on OS adapters (audio, capture), network clients (news) or models not
//! yet ported. Each is bound to a Rust handler that reports its real state and fails closed:
//! reads return an empty/"unavailable" view, actions return a typed `adapter_unavailable`.
//! Settings-backed vision configuration is real and goes through the Settings owner.
use kira_app::settings::{SettingsAuthorizer, SettingsHandle};
use kira_core::boundary::IntoEnvelope;
use kira_ipc::dispatch::Dispatcher;
use kira_ipc::envelope::{CommandRequest, IpcError};
use kira_app::voice::{VoiceHandle, VoicePhase, VoiceSpeakRequest};
use kira_app::device_inventory::DeviceInventoryHandle;
use kira_voice_runtime::VoiceRoute;
use serde_json::{json, Value};

fn unavailable(what: &str) -> IpcError {
    IpcError::new(
        "adapter_unavailable",
        &format!("{what} is not available in this build"),
        false,
    )
}

fn invalid(m: &str) -> IpcError {
    IpcError::new("invalid_payload", m, false)
}

fn keyed(d: &mut Dispatcher, name: &str, what: &'static str) -> Result<(), String> {
    d.register(name, Box::new(move |_| Err(unavailable(what))))
}

fn fixed(d: &mut Dispatcher, name: &str, v: Value) -> Result<(), String> {
    d.register(name, Box::new(move |_| Ok(v.clone())))
}

const VISION_KEYS: [&str; 8] = [
    "desktop_vision_enabled",
    "eye_mode_profile",
    "eye_live_min_interval_seconds",
    "eye_live_max_frames_per_minute",
    "desktop_vision_monitor_id",
    "desktop_vision_allowlist",
    "desktop_vision_ocr_enabled",
    "vision_ocr_in_game_mode",
];

fn p<'a>(r: &'a CommandRequest, k: &str) -> Option<&'a Value> {
    r.payload.get(k)
}

/// Bounded in-memory console of Host command failures (code + command only, never payloads).
#[derive(Default)]
pub struct ConsoleLog {
    entries: std::sync::Mutex<std::collections::VecDeque<Value>>,
}

const CONSOLE_CAP: usize = 1000;

impl ConsoleLog {
    pub fn record(&self, level: &str, message: &str) {
        if let Ok(mut g) = self.entries.lock() {
            if g.len() >= CONSOLE_CAP {
                g.pop_front();
            }
            let ts = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |d| d.as_millis() as u64);
            g.push_back(json!({"ts_ms": ts, "level": level, "message": message}));
        }
    }

    /// Record a failed command response; successful ones are ignored.
    pub fn observe(&self, command: &str, response: &str) {
        let Ok(v) = serde_json::from_str::<Value>(response) else {
            return;
        };
        if v["ok"] == true {
            return;
        }
        let code = v["error"]["code"].as_str().unwrap_or("unknown");
        let level = if matches!(code, "internal_error" | "bridge_closed") {
            "error"
        } else {
            "warning"
        };
        self.record(level, &format!("{command} failed: {code}"));
    }

    fn snapshot(&self, limit: usize, query: &str, level: &str) -> Vec<Value> {
        let rank = |l: &str| {
            ["debug", "info", "warning", "error", "critical", "fatal"]
                .iter()
                .position(|x| *x == l)
                .unwrap_or(0)
        };
        let q = query.to_lowercase();
        let g = match self.entries.lock() {
            Ok(g) => g,
            Err(_) => return vec![],
        };
        let mut out: Vec<Value> = g
            .iter()
            .filter(|e| level == "all" || rank(e["level"].as_str().unwrap_or("")) >= rank(level))
            .filter(|e| {
                q.is_empty()
                    || e["message"]
                        .as_str()
                        .is_some_and(|m| m.to_lowercase().contains(&q))
            })
            .cloned()
            .collect();
        let skip = out.len().saturating_sub(limit);
        out.drain(..skip);
        out
    }

    fn clear(&self) {
        if let Ok(mut g) = self.entries.lock() {
            g.clear();
        }
    }
}

pub fn register<A>(
    d: &mut Dispatcher,
    h: SettingsHandle<A>,
    console: std::sync::Arc<ConsoleLog>,
    voice: VoiceHandle,
    device_inventory: DeviceInventoryHandle,
) -> Result<(), String>
where
    A: SettingsAuthorizer + 'static,
{
    // ---- vision configuration (real, via Settings; protected keys need a one-shot grant)
    let set = move |h: &SettingsHandle<A>, key: &str, v: Value| -> Result<(), IpcError> {
        h.with(|st| st.set(key, v, None))
            .map(|_| ())
            .map_err(|e| IpcError::new(e.code(), e.safe_message(), false))
    };
    let hh = h.clone();
    d.register(
        "vision.get_state",
        Box::new(move |_| {
            let keys: Vec<String> = VISION_KEYS.iter().map(|k| (*k).to_owned()).collect();
            let values = hh.with(|st| st.get_many(&keys, None)).map_err(|_| {
                IpcError::new("internal_error", "vision settings unavailable", true)
            })?;
            Ok(json!({"settings": values, "capture_available": false}))
        }),
    )?;
    let (hh, s) = (h.clone(), set);
    d.register(
        "vision.set_eye_enabled",
        Box::new(move |r| {
            s(
                &hh,
                "desktop_vision_enabled",
                p(r, "enabled").cloned().unwrap_or(json!(false)),
            )?;
            Ok(json!({"enabled": p(r, "enabled")}))
        }),
    )?;
    let (hh, s) = (h.clone(), set);
    d.register(
        "vision.set_profile",
        Box::new(move |r| {
            s(
                &hh,
                "eye_mode_profile",
                p(r, "profile").cloned().unwrap_or(Value::Null),
            )?;
            Ok(json!({"profile": p(r, "profile")}))
        }),
    )?;
    let (hh, s) = (h.clone(), set);
    d.register(
        "vision.set_monitor",
        Box::new(move |r| {
            s(
                &hh,
                "desktop_vision_monitor_id",
                p(r, "monitor_id").cloned().unwrap_or(json!("")),
            )?;
            Ok(json!({"monitor_id": p(r, "monitor_id")}))
        }),
    )?;
    let (hh, s) = (h.clone(), set);
    d.register(
        "vision.set_budget",
        Box::new(move |r| {
            let secs = p(r, "interval_seconds")
                .and_then(Value::as_f64)
                .unwrap_or(1.0)
                .ceil() as i64;
            s(&hh, "eye_live_min_interval_seconds", json!(secs))?;
            s(
                &hh,
                "eye_live_max_frames_per_minute",
                p(r, "frames_per_minute").cloned().unwrap_or(json!(1)),
            )?;
            Ok(json!({"interval_seconds": secs, "frames_per_minute": p(r, "frames_per_minute")}))
        }),
    )?;
    let hh = h.clone();
    d.register(
        "vision.allow_window",
        Box::new(move |r| {
            let kind = p(r, "kind").and_then(Value::as_str).unwrap_or_default();
            let value = p(r, "value")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .trim();
            if value.is_empty() || !["exe", "title", "path"].contains(&kind) {
                return Err(invalid("invalid window rule"));
            }
            let entry = format!("{kind}:{value}");
            let mut list: Vec<Value> = hh
                .with(|st| st.get("desktop_vision_allowlist", None))
                .ok()
                .and_then(|v| v.as_array().cloned())
                .unwrap_or_default();
            if !list.iter().any(|x| x.as_str() == Some(entry.as_str())) {
                list.push(json!(entry));
            }
            set(&hh, "desktop_vision_allowlist", Value::Array(list))?;
            Ok(json!({"allowed": entry}))
        }),
    )?;
    for (n, w) in [
        ("vision.snapshot", "screen capture"),
        ("vision.set_mode", "the vision mode"),
        ("vision.cancel_session", "screen capture"),
        ("vision.capture_attachment", "screen capture"),
        ("voice.install_model", "voice model installation"),
        ("voice.cancel_model_install", "voice model installation"),
        ("voice.transcribe_file", "speech recognition"),
        ("news.refresh", "the news client"),
    ] {
        keyed(d, n, w)?;
    }
    let command_voice = voice.clone();
    d.register(
        "voice.command",
        Box::new(move |r| {
            let operation = p(r, "operation").and_then(Value::as_str).unwrap_or_default();
            match operation {
                "stop" | "stop_primary" | "stop_capture" | "release_output_for_live_route" => {
                    command_voice.close_active().map_err(|error| {
                        IpcError::new(error.code(), error.safe_message(), false)
                    })?;
                    Ok(json!({"operation": operation, "stopped": true}))
                }
                "interrupt" => {
                    let epoch = command_voice.interrupt().map_err(|error| {
                        IpcError::new(error.code(), error.safe_message(), false)
                    })?;
                    Ok(json!({"operation": operation, "turn_epoch": epoch}))
                }
                _ => Err(unavailable("voice start, route selection or microphone test")),
            }
        }),
    )?;
    let speak_voice = voice.clone();
    d.register(
        "voice.speak",
        Box::new(move |r| {
            let text = p(r, "text").and_then(Value::as_str).unwrap_or_default();
            let character_id = p(r, "character_id").and_then(Value::as_str).unwrap_or_default();
            let request = VoiceSpeakRequest::new(text, character_id);
            let request_id = speak_voice.speak(request).map_err(|error| {
                IpcError::new(error.code(), error.safe_message(), false)
            })?;
            Ok(json!({"request_id": request_id}))
        }),
    )?;
    // ---- reads that report an honest empty/unavailable state
    let status_voice = voice.clone();
    d.register(
        "voice.status",
        Box::new(move |_| {
            let status = status_voice.status().map_err(|_| {
                IpcError::new("internal_error", "voice status is unavailable", true)
            })?;
            let phase = match status.phase {
                VoicePhase::Built => "built",
                VoicePhase::Recovered => "recovered",
                VoicePhase::Ready => "ready",
                VoicePhase::Stopping => "stopping",
                VoicePhase::Stopped => "stopped",
            };
            let route = status.active_route.map(VoiceRoute::as_str);
            Ok(json!({
                "available": status.phase == VoicePhase::Ready,
                "phase": phase,
                "opening": status.opening,
                "active_route": route,
                "device_open": route.is_some()
            }))
        }),
    )?;
    d.register(
        "voice.devices",
        Box::new(move |r| {
            let direction = p(r, "direction").and_then(Value::as_str).unwrap_or("");
            if !direction.is_empty() && !["input", "output"].contains(&direction) {
                return Err(invalid("unsupported audio device direction"));
            }
            let snapshot = device_inventory.snapshot();
            let devices = snapshot.devices.into_iter()
                .filter(|device| match direction {
                    "input" => device.supports_input,
                    "output" => device.supports_output,
                    _ => device.supports_input || device.supports_output,
                })
                .map(|device| json!({
                    "id": device.id.stable_key(),
                    "host_api": device.id.host_api,
                    "name": device.id.name,
                    "index": device.id.index,
                    "is_default_input": device.is_default_input,
                    "is_default_output": device.is_default_output,
                    "supports_input": device.supports_input,
                    "supports_output": device.supports_output
                }))
                .collect::<Vec<_>>();
            Ok(json!({
                "available": snapshot.available,
                "stale": snapshot.stale,
                "generation": snapshot.generation,
                "last_error": snapshot.last_error,
                "devices": devices
            }))
        }),
    )?;
    let levels_voice = voice.clone();
    d.register(
        "voice.levels",
        Box::new(move |_| {
            let status = levels_voice.status().map_err(|_| {
                IpcError::new("internal_error", "voice levels are unavailable", true)
            })?;
            let (available, input, output) = match status.active_route {
                Some(VoiceRoute::Local) => {
                    let metrics = levels_voice.local_metrics().map_err(|_| {
                        IpcError::new("internal_error", "local audio levels are unavailable", true)
                    })?;
                    (true, metrics.input_level, metrics.output_level)
                }
                Some(VoiceRoute::GeminiLive) => {
                    let output = levels_voice.live_output_level().map_err(|_| {
                        IpcError::new("internal_error", "live audio levels are unavailable", true)
                    })?;
                    (true, 0.0, output)
                }
                None => (status.phase == VoicePhase::Ready, 0.0, 0.0),
            };
            Ok(json!({"available": available, "input": input, "output": output}))
        }),
    )?;
    let events_voice = voice.clone();
    d.register(
        "voice.events",
        Box::new(move |r| {
            let limit = p(r, "limit").and_then(Value::as_u64).unwrap_or(64).clamp(1, 128) as usize;
            let status = events_voice.status().map_err(|_| {
                IpcError::new("internal_error", "voice events are unavailable", true)
            })?;
            let mut events = match status.active_route {
                Some(VoiceRoute::Local) => events_voice.poll_local()
                    .map_err(|_| IpcError::new("internal_error", "local voice events are unavailable", true))?
                    .into_iter()
                    .map(|event| json!({
                        "kind": event.kind,
                        "turn_epoch": event.turn_epoch,
                        "request_id": event.request_id,
                        "text": event.text,
                        "code": event.code,
                        "message": event.message
                    }))
                    .collect::<Vec<_>>(),
                Some(VoiceRoute::GeminiLive) => events_voice.drain_live_events()
                    .map_err(|_| IpcError::new("internal_error", "live voice events are unavailable", true))?
                    .into_iter()
                    .map(|message| json!({"kind": "live", "message": message}))
                    .collect::<Vec<_>>(),
                None => Vec::new(),
            };
            if events.len() > limit {
                events.drain(..events.len() - limit);
            }
            Ok(json!({"available": status.phase == VoicePhase::Ready, "events": events}))
        }),
    )?;
    fixed(
        d,
        "voice.model_catalog",
        json!({"available": false, "models": []}),
    )?;
    let c = console.clone();
    d.register(
        "console.snapshot",
        Box::new(move |r| {
            let limit = p(r, "limit").and_then(Value::as_u64).unwrap_or(200) as usize;
            let query = p(r, "query").and_then(Value::as_str).unwrap_or("");
            let level = p(r, "level").and_then(Value::as_str).unwrap_or("all");
            Ok(json!({"entries": c.snapshot(limit, query, level)}))
        }),
    )?;
    d.register(
        "console.clear",
        Box::new(move |_| {
            console.clear();
            Ok(json!({"cleared": true}))
        }),
    )?;
    // fail closed: nothing is permitted until a Game Mode owner exists
    fixed(
        d,
        "game_mode.permissions",
        json!({"allowed": false, "capture": false, "ocr": false, "commentary": false}),
    )?;
    let hh = h;
    d.register(
        "mcp.list",
        Box::new(move |_| {
            let mode = hh
                .with(|st| st.get("mcp_mode", None))
                .ok()
                .unwrap_or(Value::Null);
            Ok(json!({"mode": mode, "servers": []}))
        }),
    )
}
