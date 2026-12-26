use aone_host::settings_runtime::{SettingsRuntimeService};
use aone_host::settings::{register, HostSettingsAuthorizer};
use aone_ipc::dispatch::Dispatcher;
use aone_ipc::schema::Registry;
use serde_json::{json, Value};

struct Rig {
    d: Dispatcher,
    _rt: aone_app::Runtime,
    _dir: tempfile::TempDir,
}

fn rig() -> Rig {
    let dir = tempfile::tempdir().unwrap();
    let svc = SettingsRuntimeService::new(
        dir.path().join("settings.json"),
        HostSettingsAuthorizer::default(),
    );
    let h = svc.handle();
    let mut rt = aone_app::RuntimeBuilder::new()
        .register(svc)
        .build()
        .unwrap();
    rt.start().unwrap();
    let mut d = Dispatcher::new(Registry::load().unwrap());
    register(&mut d, h, std::sync::Arc::new(|| Some("kira".to_owned()))).unwrap();
    Rig {
        d,
        _rt: rt,
        _dir: dir,
    }
}

fn call(r: &Rig, cmd: &str, payload: Value, scope: Option<&str>) -> Value {
    let mut v = json!({"protocol_version":1,"request_id":"q","command":cmd,"payload":payload});
    if let Some(s) = scope {
        v["character_id"] = json!(s);
    }
    r.d.dispatch_value(&v.to_string())
}

#[test]
fn read_write_search_catalog_and_export() {
    let r = rig();
    let got = call(
        &r,
        "settings.get",
        json!({"keys": ["ollama_url", "ui_lang"]}),
        None,
    );
    assert_eq!(got["ok"], json!(true), "{got}");
    assert!(got["payload"]["values"]["ollama_url"].is_string());
    let set = call(
        &r,
        "settings.set",
        json!({"key": "ui_lang", "value": "fa"}),
        None,
    );
    assert_eq!(set["ok"], json!(true), "{set}");
    assert_eq!(
        call(&r, "settings.get", json!({"keys": ["ui_lang"]}), None)["payload"]["values"]
            ["ui_lang"],
        json!("fa")
    );
    assert!(
        call(&r, "settings.catalog", json!({}), None)["payload"]["catalog"]
            .as_array()
            .unwrap()
            .len()
            > 100
    );
    assert!(
        !call(&r, "settings.search", json!({"query": "voice"}), None)["payload"]["results"]
            .as_array()
            .unwrap()
            .is_empty()
    );
    let exp = call(&r, "settings.export", json!({}), None);
    assert_eq!(exp["payload"]["document"]["format"], json!("aone-settings"));
    let reset = call(&r, "settings.reset", json!({"key": "ui_lang"}), None);
    assert_eq!(reset["ok"], json!(true), "{reset}");
}

#[test]
fn invalid_and_unknown_settings_are_typed_errors() {
    let r = rig();
    assert_eq!(
        call(&r, "settings.get", json!({"keys": ["nope"]}), None)["error"]["code"],
        json!("settings.unknown_key")
    );
    assert_eq!(
        call(
            &r,
            "settings.set",
            json!({"key": "ui_font_scale", "value": "huge"}),
            None
        )["error"]["code"],
        json!("settings.invalid")
    );
    assert_eq!(
        call(&r, "settings.reset", json!({}), None)["error"]["code"],
        json!("settings.invalid")
    );
}

#[test]
fn protected_keys_need_a_grant_and_secrets_never_use_set() {
    let r = rig();
    let before = call(
        &r,
        "settings.get",
        json!({"keys": ["network_policy"]}),
        None,
    )["payload"]["values"]["network_policy"]
        .clone();
    let flipped = if before == json!("local_only") {
        "cloud_permitted"
    } else {
        "local_only"
    };
    let denied = call(
        &r,
        "settings.set",
        json!({"key": "network_policy", "value": flipped}),
        None,
    );
    assert_eq!(denied["error"]["code"], json!("settings.denied"));
    assert_eq!(
        call(
            &r,
            "settings.get",
            json!({"keys": ["network_policy"]}),
            None
        )["payload"]["values"]["network_policy"],
        before
    );
    let sec = call(
        &r,
        "settings.set",
        json!({"key": "tavily_api_key", "value": "x"}),
        None,
    );
    assert_eq!(sec["error"]["code"], json!("settings.denied"));
    // secret storage fails closed off-Windows and never echoes the value
    let w = call(
        &r,
        "settings.set_secret",
        json!({"secret_key": "tavily_api_key", "value": "tvly-SECRET"}),
        None,
    );
    assert!(!w.to_string().contains("tvly-SECRET"));
}

#[test]
fn secret_limit_is_enforced_in_bytes_at_the_host_boundary() {
    let r = rig();
    // 1281 two-byte characters: under the schema's character cap, over the 2560-byte vault limit
    let over = format!("canary-{}", "\u{e9}".repeat(1281));
    let w = call(&r, "settings.set_secret", json!({"secret_key": "tavily_api_key", "value": over}), None);
    assert_eq!(w["ok"], json!(false), "{w}");
    assert!(!w.to_string().contains("canary"), "error must not echo the value: {w}");
    // control characters are rejected without echo as well
    let c = call(&r, "settings.set_secret", json!({"secret_key": "tavily_api_key", "value": "canary\u{7}x"}), None);
    assert_eq!(c["ok"], json!(false), "{c}");
    assert!(!c.to_string().contains("canary"), "{c}");
}

#[test]
fn character_scoped_values_follow_the_request_scope() {
    let r = rig();
    let cat = call(&r, "settings.catalog", json!({}), None);
    let key = cat["payload"]["catalog"]
        .as_array()
        .unwrap()
        .iter()
        .find(|s| s["scope"] == "character" && !s["sensitive"].as_bool().unwrap_or(false))
        .map(|s| s["key"].as_str().unwrap().to_string());
    let Some(key) = key else { return };
    let missing = call(&r, "settings.get", json!({"keys": [key.clone()]}), None);
    assert_eq!(missing["ok"], json!(false));
    assert_eq!(
        call(&r, "settings.get", json!({"keys": [key]}), Some("kira"))["ok"],
        json!(true)
    );
}

#[test]
fn active_character_is_a_registry_projection_not_a_second_setting() {
    let r = rig();
    let got = call(&r, "settings.get", json!({"keys": ["active_character_id"]}), None);
    assert_eq!(got["payload"]["values"]["active_character_id"], json!("kira"), "{got}");
    let set = call(
        &r,
        "settings.set",
        json!({"key": "active_character_id", "value": "mika"}),
        None,
    );
    assert_eq!(set["ok"], json!(false), "{set}");
    assert_eq!(set["error"]["code"], json!("invalid_argument"));
    let again = call(&r, "settings.get", json!({"keys": ["active_character_id"]}), None);
    assert_eq!(again["payload"]["values"]["active_character_id"], json!("kira"));
}

struct AllowAll;
impl aone_app::settings::SettingsAuthorizer for AllowAll {
    fn authorize(
        &self,
        _key: &str,
        _op: aone_app::settings::SettingsOperation,
    ) -> Result<(), aone_app::settings::SettingsError> {
        Ok(())
    }
}

#[test]
fn concurrent_allowlist_appends_never_lose_a_rule() {
    // BUG-084: read-modify-write must be one writer transaction.
    let dir = tempfile::tempdir().unwrap();
    let svc = SettingsRuntimeService::new(dir.path().join("settings.json"), AllowAll);
    let h = svc.handle();
    let mut rt = aone_app::RuntimeBuilder::new().register(svc).build().unwrap();
    rt.start().unwrap();
    let barrier = std::sync::Arc::new(std::sync::Barrier::new(8));
    let threads: Vec<_> = (0..8)
        .map(|i| {
            let (h, b) = (h.clone(), barrier.clone());
            std::thread::spawn(move || {
                b.wait();
                for entry in [format!("exe:app{i}.exe"), "exe:app0.exe".to_owned()] {
                    h.append_unique_string("desktop_vision_allowlist", &entry, None).unwrap();
                }
            })
        })
        .collect();
    for t in threads {
        t.join().unwrap();
    }
    let list = h.get("desktop_vision_allowlist", None).unwrap();
    assert_eq!(list.as_array().unwrap().len(), 8, "{list}");
    rt.shutdown();
}
