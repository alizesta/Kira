use kira_host::bootstrap::{Host, HostConfig};
use serde_json::{json, Value};

fn call(h: &Host, cmd: &str, payload: Value) -> Value {
    serde_json::from_str(&h.handle(
        &json!({"protocol_version":1,"request_id":"q","command":cmd,"payload":payload}).to_string(),
    ))
    .unwrap()
}

fn host() -> (tempfile::TempDir, Host, kira_app::Runtime) {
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
fn adapter_bound_actions_fail_closed_with_a_typed_error() {
    let (_d, h, mut rt) = host();
    for (cmd, payload) in [
        ("vision.snapshot", json!({"session_id":"s"})),
        ("vision.set_mode", json!({"mode":"smart"})),
        ("vision.capture_attachment", json!({})),
        ("voice.speak", json!({"character_id":"kira","text":"hi"})),
        ("news.refresh", json!({"character_id":"kira"})),
        (
            "coding.stop",
            json!({"session_id":"s","character_id":"kira"}),
        ),
    ] {
        let r = call(&h, cmd, payload);
        assert_eq!(r["ok"], false, "{cmd}");
        assert_eq!(r["error"]["code"], "adapter_unavailable", "{cmd}");
    }
    h.close();
    rt.shutdown();
}

#[test]
fn unavailable_reads_are_honest_and_game_mode_denies() {
    let (_d, h, mut rt) = host();
    assert_eq!(
        call(&h, "voice.status", json!({}))["payload"]["available"],
        false
    );
    assert!(
        call(&h, "voice.devices", json!({"direction":"input"}))["payload"]["devices"]
            .as_array()
            .unwrap()
            .is_empty()
    );
    assert!(
        call(&h, "news.list", json!({"character_id":"kira"}))["payload"]["posts"]
            .as_array()
            .unwrap()
            .is_empty()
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
    assert_eq!(s["payload"]["capture_available"], false);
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
fn console_records_failures_filters_and_clears() {
    let (_d, h, mut rt) = host();
    call(
        &h,
        "providers.set_default_route",
        json!({"route_id":"nope"}),
    );
    call(&h, "vision.snapshot", json!({"session_id":"s"}));
    let all = call(&h, "console.snapshot", json!({}));
    assert_eq!(
        all["payload"]["entries"].as_array().unwrap().len(),
        2,
        "{all}"
    );
    let q = call(
        &h,
        "console.snapshot",
        json!({"query":"adapter_unavailable"}),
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
