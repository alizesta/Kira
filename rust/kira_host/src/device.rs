//! Commands that depend on OS adapters (audio, capture), network clients (news) or models not
//! yet ported. Each is bound to a Rust handler that reports its real state and fails closed:
//! reads return an empty/"unavailable" view, actions return a typed `adapter_unavailable`.
//! Settings-backed vision configuration is real and goes through the Settings owner.
use kira_app::settings::{SettingsAuthorizer, SettingsHandle};
use kira_core::boundary::IntoEnvelope;
use kira_ipc::dispatch::Dispatcher;
use kira_ipc::envelope::{CommandRequest, IpcError};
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

pub fn register<A>(d: &mut Dispatcher, h: SettingsHandle<A>) -> Result<(), String>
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
    let (hh, s) = (h.clone(), set.clone());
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
    let (hh, s) = (h.clone(), set.clone());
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
    let (hh, s) = (h.clone(), set.clone());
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
    let (hh, s) = (h.clone(), set.clone());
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
        ("voice.command", "the audio engine"),
        ("voice.speak", "speech output"),
        ("voice.install_model", "voice model installation"),
        ("voice.cancel_model_install", "voice model installation"),
        ("voice.transcribe_file", "speech recognition"),
        ("news.refresh", "the news client"),
        ("chat.delete_turn_messages", "turn deletion"),
        ("emotion.set_traits", "trait editing"),
        ("coding.stop", "the coding session"),
    ] {
        keyed(d, n, w)?;
    }
    // ---- reads that report an honest empty/unavailable state
    fixed(
        d,
        "voice.status",
        json!({"available": false, "phase": "unavailable", "active_route": null}),
    )?;
    fixed(
        d,
        "voice.devices",
        json!({"available": false, "devices": []}),
    )?;
    fixed(
        d,
        "voice.levels",
        json!({"available": false, "input": 0.0, "output": 0.0}),
    )?;
    fixed(d, "voice.events", json!({"available": false, "events": []}))?;
    fixed(
        d,
        "voice.model_catalog",
        json!({"available": false, "models": []}),
    )?;
    fixed(d, "news.list", json!({"posts": []}))?;
    fixed(d, "console.snapshot", json!({"entries": []}))?;
    fixed(d, "console.clear", json!({"cleared": true}))?;
    fixed(d, "chat.activity_snapshot", json!({"active": []}))?;
    fixed(d, "chat.get_turn_attachments", json!({"attachments": []}))?;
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
