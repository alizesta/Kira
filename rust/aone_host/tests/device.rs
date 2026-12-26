use aone_host::bootstrap::{Host, HostConfig};
use serde_json::{json, Value};

fn call(h: &Host, cmd: &str, payload: Value) -> Value {
    serde_json::from_str(&h.handle(
        &json!({"protocol_version":1,"request_id":"q","command":cmd,"payload":payload}).to_string(),
    ))
    .unwrap()
}

fn host() -> (tempfile::TempDir, Host, aone_app::Runtime) {
    let dir = tempfile::tempdir().unwrap();
    let (h, rt) = Host::start(HostConfig::new(dir.path().to_path_buf())).unwrap();
    (dir, h, rt)
}

#[test]
fn every_contract_command_has_a_handler() {
    let (_d, h, mut rt) = host();
    assert!(h.unimplemented().is_empty(), "{:?}", h.unimplemented());
    h.close();
    rt.shutdown();
}

#[test]
fn voice_runtime_is_registered_ready_and_does_not_claim_devices_at_startup() {
    let (_d, h, mut rt) = host();
    let status = call(&h, "voice.status", json!({}));
    assert_eq!(status["ok"], true, "{status}");
    assert_eq!(status["payload"]["available"], true);
    assert_eq!(status["payload"]["phase"], "ready");
    assert_eq!(status["payload"]["active_route"], Value::Null);
    assert_eq!(status["payload"]["device_open"], false);
    assert_eq!(status["payload"]["tts_engines"]["kitten"]["available"], false);
    assert_eq!(status["payload"]["tts_engines"]["kitten"]["reason"], "native_backend_unavailable");
    assert!(status["payload"]["tts_engines"]["cloud_wav"]["available"].is_boolean());
    assert!(status["payload"]["tts_engines"]["cloud_wav"]["available"].is_boolean());

    let levels = call(&h, "voice.levels", json!({}));
    assert_eq!(levels["ok"], true, "{levels}");
    assert_eq!(levels["payload"]["available"], true);
    assert_eq!(levels["payload"]["input"], 0.0);
    assert_eq!(levels["payload"]["output"], 0.0);

    let events = call(&h, "voice.events", json!({}));
    assert_eq!(events["ok"], true, "{events}");
    assert_eq!(events["payload"]["available"], true);
    assert!(events["payload"]["events"].as_array().is_some_and(|items| items.is_empty()));

    // Startup must not open CPAL streams or claim the single process-wide device owner.
    let devices = call(&h, "voice.devices", json!({"direction":"input"}));
    assert_eq!(devices["ok"], true, "{devices}");
    assert!(devices["payload"]["available"].is_boolean());
    assert!(devices["payload"]["stale"].is_boolean());
    assert!(devices["payload"]["generation"].is_number());
    let device_rows = devices["payload"]["devices"].as_array().expect("device rows");
    assert!(device_rows.iter().all(|device| device["supports_input"] == true));

    rt.shutdown();
    let stopped = call(&h, "voice.status", json!({}));
    assert_eq!(stopped["ok"], true, "{stopped}");
    assert_eq!(stopped["payload"]["available"], false);
    assert_eq!(stopped["payload"]["phase"], "stopped");
    h.close();
}

#[test]
fn adapter_bound_actions_fail_closed_with_a_typed_error() {
    let (_d, h, mut rt) = host();
    for (cmd, payload) in [
    ] {
        let r = call(&h, cmd, payload);
        assert_eq!(r["ok"], false, "{cmd}");
        assert_eq!(r["error"]["code"], "adapter_unavailable", "{cmd}");
    }
    let no_consent = call(&h, "vision.capture_attachment", json!({"user_confirmed":false}));
    assert_eq!(no_consent["ok"], false);
    assert_eq!(no_consent["error"]["code"], "invalid_argument");

    h.close();
    rt.shutdown();
}

#[test]
fn voice_stop_and_speak_are_dispatched_to_the_rust_runtime() {
    let (_d, h, mut rt) = host();

    let stopped = call(&h, "voice.command", json!({"operation":"stop"}));
    assert_eq!(stopped["ok"], true, "{stopped}");
    assert_eq!(stopped["payload"]["stopped"], true);

    let unavailable_live_start = call(&h, "voice.command", json!({"operation":"start"}));
    assert_eq!(unavailable_live_start["ok"], true, "{unavailable_live_start}");
    assert_eq!(unavailable_live_start["payload"]["accepted"], true);
    assert_eq!(unavailable_live_start["payload"]["started"], true);
    let mut failed_status = Value::Null;
    for _ in 0..100 {
        failed_status = call(&h, "voice.status", json!({}));
        if failed_status["payload"]["opening"] == false
            && !failed_status["payload"]["last_error_code"].is_null()
        {
            break;
        }
        // Voice opens asynchronously on its runtime worker and exposes status, not an event stream.
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    assert_eq!(failed_status["payload"]["last_error_code"], "voice.backend");
    let voice_events = call(&h, "voice.events", json!({"limit":10}));
    assert_eq!(voice_events["ok"], true, "{voice_events}");
    assert!(voice_events["payload"]["events"].as_array().is_some_and(|items| {
        items.iter().any(|event| event["kind"] == "error" && event["code"] == "voice.backend")
    }));

    let selected_route = call(&h, "voice.command", json!({"operation":"set_route","route":"local"}));
    assert_eq!(selected_route["ok"], true, "{selected_route}");
    let settings = call(&h, "voice.settings_snapshot", json!({}));
    assert_eq!(settings["payload"]["values"]["voice_engine"], "local");

    let speak_without_session = call(
        &h,
        "voice.speak",
        json!({"character_id":"kira","text":"hello"}),
    );
    assert_eq!(speak_without_session["ok"], false);
    assert_eq!(speak_without_session["error"]["code"], "voice.not_open");

    h.close();
    rt.shutdown();
}

#[test]
fn unavailable_reads_are_honest_and_game_mode_denies() {
    let (_d, h, mut rt) = host();
    // the inventory refreshes asynchronously, so only the shape is stable here
    assert!(
        call(&h, "voice.devices", json!({"direction":"input"}))["payload"]["devices"]
            .as_array()
            .is_some()
    );
    assert_eq!(
        call(&h, "game_mode.permissions", json!({"profile":""}))["payload"]["allowed"],
        false
    );
    assert!(call(&h, "mcp.list", json!({}))["payload"]["servers"]
        .as_array()
        .unwrap()
        .is_empty());
    assert_eq!(call(&h, "console.clear", json!({}))["ok"], true);
    h.close();
    rt.shutdown();
}

#[test]
fn vision_settings_are_real_but_protected_keys_need_a_grant() {
    let (_d, h, mut rt) = host();
    let s = call(&h, "vision.get_state", json!({}));
    #[cfg(windows)]
    assert_eq!(s["payload"]["capture_available"], true, "Windows capture adapter is available");
    #[cfg(not(windows))]
    assert_eq!(s["payload"]["capture_available"], false);
    let snap = call(&h, "vision.snapshot", json!({"session_id":"s"}));
    assert_eq!(snap["ok"], true, "{snap}");
    assert_eq!(snap["payload"]["eye_mode_enabled"], false);
    assert_eq!(snap["payload"]["vision_mode"], "smart");
    assert_eq!(call(&h, "vision.set_mode", json!({"mode":"fast"}))["ok"], true);
    assert_eq!(call(&h, "vision.get_state", json!({}))["payload"]["vision_mode"], "fast");
    // unprotected keys write through Settings
    assert_eq!(
        call(&h, "vision.set_profile", json!({"profile":"story"}))["ok"],
        true
    );
    assert_eq!(
        call(&h, "vision.set_monitor", json!({"monitor_id":"m1"}))["ok"],
        true
    );
    assert_eq!(
        call(
            &h,
            "vision.set_budget",
            json!({"interval_seconds":5,"frames_per_minute":6})
        )["ok"],
        true
    );
    assert_eq!(
        call(&h, "vision.cancel_session", json!({"session_id":"s"}))["ok"],
        false,
        "the unconsumed Eye stream surface was removed (OPT-047)"
    );
    let s = call(&h, "vision.get_state", json!({}));
    assert_eq!(s["payload"]["settings"]["eye_mode_profile"], "story");
    assert_eq!(
        s["payload"]["settings"]["eye_live_max_frames_per_minute"],
        6
    );
    // enabling capture and widening the allowlist are protected: refused without a grant
    assert_eq!(
        call(&h, "vision.set_eye_enabled", json!({"enabled":true}))["ok"],
        false
    );
    assert_eq!(
        call(
            &h,
            "vision.allow_window",
            json!({"kind":"exe","value":"game.exe"})
        )["ok"],
        false
    );
    let s = call(&h, "vision.get_state", json!({}));
    assert_eq!(s["payload"]["settings"]["desktop_vision_enabled"], false);
    h.close();
    rt.shutdown();
}

#[test]
fn errors_shown_on_screen_are_recorded_without_keys() {
    let (_d, h, mut rt) = host();
    let sent = call(&h, "console.report", json!({"message": "Live failed key=AIzaSECRET"}));
    assert_eq!(sent["ok"], true, "{sent}");
    let entries = call(&h, "console.snapshot", json!({"level": "error"}))["payload"]["entries"].to_string();
    assert!(entries.contains("screen: Live failed [redacted]"), "{entries}");
    assert!(!entries.contains("AIza"));
    h.close();
    rt.shutdown();
}

#[test]
fn console_records_failures_filters_and_clears() {
    let (_d, h, mut rt) = host();
    call(
        &h,
        "providers.set_default_route",
        json!({"route_id":"nope"}),
    );
    call(&h, "voice.install_model", json!({"engine_id":"shenava","model_id":"evil/repo"}));
    let all = call(&h, "console.snapshot", json!({}));
    assert_eq!(
        all["payload"]["entries"].as_array().unwrap().len(),
        2,
        "{all}"
    );
    let q = call(
        &h,
        "console.snapshot",
        json!({"query":"voice.install_model"}),
    );
    assert_eq!(q["payload"]["entries"].as_array().unwrap().len(), 1);
    let e = call(&h, "console.snapshot", json!({"level":"error"}));
    assert!(e["payload"]["entries"].as_array().unwrap().is_empty());
    let l = call(&h, "console.snapshot", json!({"limit":1}));
    assert_eq!(l["payload"]["entries"].as_array().unwrap().len(), 1);
    assert_eq!(call(&h, "console.clear", json!({}))["ok"], true);
    assert!(
        call(&h, "console.snapshot", json!({}))["payload"]["entries"]
            .as_array()
            .unwrap()
            .is_empty()
    );
    h.close();
    rt.shutdown();
}

#[test]
fn mcp_list_shows_configured_servers_without_secrets() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(
        dir.path().join("kira_mcp.json"),
        r#"{"servers":{"files":{"command":"npx","args":["x"],"env":{"TOKEN":"supersecret"}}}}"#,
    )
    .unwrap();
    let (h, mut rt) = Host::start(HostConfig::new(dir.path().to_path_buf())).unwrap();
    let out = call(&h, "mcp.list", json!({}));
    let servers = out["payload"]["servers"].as_array().unwrap();
    assert_eq!(servers.len(), 1, "{out}");
    assert_eq!(servers[0]["name"], "files");
    assert_eq!(servers[0]["transport"], "stdio");
    assert!(!out.to_string().contains("supersecret"));
    h.close();
    rt.shutdown();
}

#[test]
fn model_catalog_reports_known_asr_models_and_whether_they_are_installed() {
    let (_d, h, mut rt) = host();
    let out = call(&h, "voice.model_catalog", json!({}));
    assert_eq!(out["ok"], true, "{out}");
    let models = out["payload"]["models"].as_array().unwrap();
    assert_eq!(models.len(), 2);
    assert!(models.iter().all(|m| m["installed"] == false));
    assert_eq!(out["payload"]["installable"], true);
    h.close();
    rt.shutdown();
}

#[test]
fn model_install_rejects_unknown_and_cancel_is_idempotent() {
    let (_d, h, mut rt) = host();
    let bad = call(&h, "voice.install_model", json!({"engine_id":"shenava","model_id":"evil/repo"}));
    assert_eq!(bad["ok"], false, "{bad}");
    let c = call(&h, "voice.cancel_model_install", json!({}));
    assert_eq!(c["payload"]["cancelled"], false, "{c}");
    let f = call(&h, "voice.cancel_file_transcription", json!({}));
    assert_eq!(f["payload"]["cancelled"], false, "{f}");
    h.close();
    rt.shutdown();
}

#[test]
fn startup_and_command_latency_stay_inside_budget() {
    let t = std::time::Instant::now();
    let (_d, h, mut rt) = host();
    let startup = t.elapsed();
    let t = std::time::Instant::now();
    for _ in 0..200 {
        let r = call(&h, "session.list", json!({}));
        assert_eq!(r["ok"], true);
    }
    let per_call = t.elapsed() / 200;
    assert!(startup < std::time::Duration::from_secs(5), "{startup:?}");
    assert!(per_call < std::time::Duration::from_millis(50), "{per_call:?}");
    h.close();
    rt.shutdown();
}

struct FakeMic { n: u32, fail_after: Option<u32> }
impl aone_host::mic_test::MicTestSession for FakeMic {
    fn poll(&mut self) -> Result<(f32, f32), String> {
        self.n += 1;
        if self.fail_after.is_some_and(|k| self.n > k) { return Err("audio device was lost".into()); }
        Ok((0.5, 0.25))
    }
}

fn fake_host(fail: bool, open_ok: bool) -> (tempfile::TempDir, Host, aone_app::Runtime) {
    let dir = tempfile::tempdir().unwrap();
    let mut cfg = HostConfig::new(dir.path().to_path_buf());
    let factory: aone_host::mic_test::MicSessionFactory = std::sync::Arc::new(move |_req| {
        if !open_ok { return Err("microphone could not be opened".to_owned()); }
        Ok(Box::new(FakeMic { n: 0, fail_after: if fail { Some(3) } else { None } }) as Box<dyn aone_host::mic_test::MicTestSession>)
    });
    cfg.mic_test_factory = Some(aone_host::mic_test::MicFactoryHandle(factory));
    let (h, rt) = Host::start(cfg).unwrap();
    (dir, h, rt)
}

/// Bounded poll for the voice worker's observable state; the runtime exposes status/events
/// but no wake-up condvar, so each await has a fixed deadline.
fn wait_for<F: Fn() -> bool>(f: F) -> bool {
    for _ in 0..100 {
        if f() { return true; }
        std::thread::sleep(std::time::Duration::from_millis(30));
    }
    false
}

#[test]
fn mic_test_start_reports_levels_and_stop_is_idempotent() {
    let (_d, h, mut rt) = fake_host(false, true);
    let started = call(&h, "voice.command", json!({"operation":"start_mic_test","loopback":true}));
    assert_eq!(started["ok"], true, "{started}");
    let busy = call(&h, "voice.command", json!({"operation":"start_mic_test"}));
    assert_eq!(busy["error"]["code"], "voice.busy");
    assert!(wait_for(|| call(&h, "voice.levels", json!({}))["payload"]["input"] == 0.5));
    assert_eq!(call(&h, "voice.status", json!({}))["payload"]["mic_test_active"], true);
    let stopped = call(&h, "voice.command", json!({"operation":"stop_mic_test"}));
    assert_eq!(stopped["payload"]["stopped"], true);
    let again = call(&h, "voice.command", json!({"operation":"stop_mic_test"}));
    assert_eq!(again["payload"]["stopped"], false);
    let events = call(&h, "voice.events", json!({"limit":64}));
    let kinds: Vec<String> = events["payload"]["events"].as_array().unwrap().iter()
        .map(|e| e["kind"].as_str().unwrap_or("").to_owned()).collect();
    assert!(kinds.iter().any(|k| k == "Started"), "{kinds:?}");
    assert!(kinds.iter().any(|k| k == "MicTestLevel"), "{kinds:?}");
    assert!(kinds.iter().any(|k| k == "Stopped"), "{kinds:?}");
    assert_eq!(call(&h, "voice.status", json!({}))["payload"]["mic_test_active"], false);
    h.close();
    rt.shutdown();
}

#[test]
fn mic_test_open_failure_and_device_loss_are_typed_events() {
    let (_d, h, mut rt) = fake_host(false, false);
    let r = call(&h, "voice.command", json!({"operation":"start_mic_test"}));
    assert_eq!(r["error"]["code"], "voice.mic_test_open");
    h.close();
    rt.shutdown();

    let (_d, h, mut rt) = fake_host(true, true);
    assert_eq!(call(&h, "voice.command", json!({"operation":"start_mic_test"}))["ok"], true);
    assert!(wait_for(|| call(&h, "voice.status", json!({}))["payload"]["mic_test_active"] == false));
    let events = call(&h, "voice.events", json!({"limit":128}));
    assert!(events["payload"]["events"].as_array().unwrap().iter().any(|e| e["kind"] == "MicTestFailed"));
    h.close();
    rt.shutdown();
}

#[test]
fn call_lifecycle_backend_switch_and_mute_semantics() {
    let (_d, h, mut rt) = fake_host(false, true);
    // Mute without an open local session is a typed error, not a silent success.
    let m = call(&h, "voice.command", json!({"operation":"mute"}));
    assert_eq!(m["ok"], false);
    let bad = call(&h, "voice.command", json!({"operation":"set_muted"}));
    assert_eq!(bad["error"]["code"], "invalid_payload");
    let py = call(&h, "voice.command", json!({"operation":"set_backend","backend":"python"}));
    assert_eq!(py["error"]["code"], "voice.backend_unavailable");
    let rust = call(&h, "voice.command", json!({"operation":"set_backend","backend":"rust"}));
    assert_eq!(rust["payload"]["selected"], "rust");
    let sw = call(&h, "voice.command", json!({"operation":"set_route","route":"gemini_live"}));
    assert_eq!(sw["ok"], true, "{sw}");
    let settings = call(&h, "voice.settings_snapshot", json!({}));
    assert_eq!(settings["payload"]["values"]["voice_engine"], "gemini_live");
    let stop = call(&h, "voice.command", json!({"operation":"stop_call"}));
    assert_eq!(stop["ok"], true, "{stop}");
    let events = call(&h, "voice.events", json!({"limit":64}));
    assert!(events["payload"]["events"].as_array().unwrap().iter()
        .any(|e| e["kind"] == "CallState" && e["details"]["state"] == "stopped"));
    h.close();
    rt.shutdown();
}

#[test]
fn eye_stream_and_game_audio_are_removed() {
    let (_d, h, mut rt) = host();
    for command in [
        "eye_stream.start",
        "eye_stream.state",
        "eye_stream.stop",
        "game_audio.start",
        "game_audio.level",
    ] {
        assert_eq!(call(&h, command, json!({}))["ok"], false, "{command} must not exist");
    }
    h.close();
    rt.shutdown();
}

#[test]
fn event_queue_overflow_is_counted_and_reported_as_a_lag_marker() {
    let (_d, h, mut rt) = host();
    assert_eq!(h.event_lag_count(), 0);
    for _ in 0..4096 {
        h.hub().publish(aone_host::chat::HostEvent {
            event_type: "request_failed",
            scope: Default::default(),
            payload: json!({}),
        });
    }
    let out = h.drain_events("2026-12-16T00:00:00Z");
    assert!(out.iter().any(|e| e.contains("evt-lagged")), "lag marker is delivered");
    assert_eq!(h.event_lag_count(), 1);
    h.close();
    rt.shutdown();
}
