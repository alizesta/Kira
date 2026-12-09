use kira_host::bootstrap::{Host, HostConfig};
use serde_json::{json, Value};

fn call(h: &Host, cmd: &str, payload: Value) -> Value {
    serde_json::from_str(&h.handle(
        &json!({"protocol_version":1,"request_id":"q","command":cmd,"payload":payload}).to_string(),
    ))
    .unwrap()
}

#[test]
fn notes_crud_forget_and_character_isolation() {
    let dir = tempfile::tempdir().unwrap();
    let (host, mut rt) = Host::start(HostConfig::new(dir.path().to_path_buf())).unwrap();
    let a = call(
        &host,
        "memory.add_note",
        json!({"character_id":"kira","text":"likes tea"}),
    );
    assert_eq!(a["ok"], true, "{a}");
    let id = a["payload"]["item_id"].as_str().unwrap().to_string();
    let l = call(&host, "memory.list", json!({"character_id":"kira"}));
    assert!(l["payload"]["items"]
        .as_array()
        .unwrap()
        .iter()
        .any(|i| i["text"].as_str().is_some_and(|s| s.contains("likes tea"))));
    let other = call(&host, "memory.list", json!({"character_id":"ren"}));
    assert!(other["payload"]["items"].as_array().unwrap().is_empty());
    let u = call(
        &host,
        "memory.update_item",
        json!({"character_id":"kira","item_id":id,"text":"likes coffee"}),
    );
    assert_eq!(u["payload"]["updated"], true, "{u}");
    let unknown = call(&host, "memory.list", json!({"character_id":"nobody"}));
    assert_eq!(unknown["ok"], false);
    let d = call(
        &host,
        "memory.delete_item",
        json!({"character_id":"kira","item_id":id}),
    );
    assert_eq!(d["payload"]["deleted"], true, "{d}");
    call(
        &host,
        "memory.add_note",
        json!({"character_id":"kira","text":"x"}),
    );
    let f = call(&host, "memory.forget_all", json!({"character_id":"kira"}));
    assert_eq!(f["ok"], true, "{f}");
    let l = call(&host, "memory.list", json!({"character_id":"kira"}));
    assert!(l["payload"]["items"].as_array().unwrap().is_empty());
    host.close();
    rt.shutdown();
}

#[test]
fn emotion_current_message_and_replay() {
    let dir = tempfile::tempdir().unwrap();
    let (host, mut rt) = Host::start(HostConfig::new(dir.path().to_path_buf())).unwrap();
    let c = call(&host, "emotion.current", json!({"character_id":"kira"}));
    assert_eq!(c["ok"], true, "{c}");
    let m = call(
        &host,
        "emotion.user_message",
        json!({"character_id":"kira","text":"thank you so much!"}),
    );
    assert_eq!(m["ok"], true, "{m}");
    assert!(m["payload"]["signals"].is_array());
    let s = call(
        &host,
        "emotion.model_user_states",
        json!({"character_id":"kira","states":["bogus"]}),
    );
    assert_eq!(s["ok"], true, "{s}");
    assert_eq!(
        call(&host, "emotion.current", json!({"character_id":"nobody"}))["ok"],
        false
    );
    assert_eq!(
        call(
            &host,
            "emotion.activate_character",
            json!({"character_id":"kira"})
        )["ok"],
        true
    );
    host.close();
    rt.shutdown();
}

#[test]
fn diagnostics_snapshot_reports_health() {
    let dir = tempfile::tempdir().unwrap();
    let (host, mut rt) = Host::start(HostConfig::new(dir.path().to_path_buf())).unwrap();
    let s = call(&host, "diagnostics.snapshot", json!({}));
    assert_eq!(s["ok"], true, "{s}");
    assert_eq!(s["payload"]["snapshot"]["overall"], "HEALTHY");
    host.close();
    rt.shutdown();
}

#[test]
fn route_settings_validate_against_the_table() {
    let dir = tempfile::tempdir().unwrap();
    let (host, mut rt) = Host::start(HostConfig::new(dir.path().to_path_buf())).unwrap();
    let g = call(&host, "providers.get_routes", json!({}));
    assert_eq!(g["ok"], true, "{g}");
    assert_eq!(g["payload"]["routes"].as_array().unwrap().len(), 2);
    assert_eq!(
        call(
            &host,
            "providers.set_default_route",
            json!({"route_id":"nope"})
        )["ok"],
        false
    );
    assert_eq!(
        call(
            &host,
            "providers.set_default_route",
            json!({"route_id":"ollama"})
        )["ok"],
        true
    );
    assert_eq!(
        call(&host, "providers.set_manual_route", json!({"route_id":""}))["ok"],
        true
    );
    assert_eq!(
        call(&host, "providers.set_failover", json!({"enabled":false}))["ok"],
        true
    );
    let g = call(&host, "providers.get_routes", json!({}));
    assert_eq!(g["payload"]["default_route_id"], "ollama");
    assert_eq!(g["payload"]["failover_enabled"], false);
    host.close();
    rt.shutdown();
}

#[test]
fn voice_settings_only_touch_voice_keys() {
    let dir = tempfile::tempdir().unwrap();
    let (host, mut rt) = Host::start(HostConfig::new(dir.path().to_path_buf())).unwrap();
    let s = call(&host, "voice.settings_snapshot", json!({}));
    assert_eq!(s["ok"], true, "{s}");
    let u = call(
        &host,
        "voice.update_settings",
        json!({"values":{"voice_rate":12}}),
    );
    assert_eq!(u["ok"], true, "{u}");
    assert_eq!(u["payload"]["values"]["voice_rate"], 12);
    let bad = call(
        &host,
        "voice.update_settings",
        json!({"values":{"network_policy":"cloud_permitted"}}),
    );
    assert_eq!(bad["ok"], false);
    host.close();
    rt.shutdown();
}

#[test]
fn conversation_lifecycle_and_character_crud() {
    let dir = tempfile::tempdir().unwrap();
    let (host, mut rt) = Host::start(HostConfig::new(dir.path().to_path_buf())).unwrap();
    let c = call(
        &host,
        "chat.create_conversation",
        json!({"character_id":"kira","title":"a"}),
    );
    let id = c["payload"]["conversation_id"]
        .as_str()
        .unwrap()
        .to_string();
    let p = json!({"character_id":"kira","conversation_id":id});
    assert_eq!(
        call(
            &host,
            "chat.update_conversation",
            json!({"character_id":"kira","conversation_id":id,"title":"b","pinned":true})
        )["ok"],
        true
    );
    assert_eq!(
        call(&host, "chat.archive_conversation", p.clone())["ok"],
        true
    );
    let l = call(
        &host,
        "chat.list_conversations",
        json!({"character_id":"kira"}),
    );
    assert!(l["payload"]["conversations"].as_array().unwrap().is_empty());
    assert_eq!(
        call(&host, "chat.restore_conversation", p.clone())["ok"],
        true
    );
    let e = call(&host, "chat.export_transcript", p.clone());
    assert_eq!(e["ok"], true, "{e}");
    assert_eq!(
        call(
            &host,
            "chat.trash_conversation",
            json!({"character_id":"ren","conversation_id":id})
        )["ok"],
        false
    );
    let n = call(
        &host,
        "character.create",
        json!({"name":"Zed","description":"d","prompt":"be zed"}),
    );
    assert_eq!(n["ok"], true, "{n}");
    let zid = n["payload"]["id"].as_str().unwrap().to_string();
    let u = call(
        &host,
        "character.update",
        json!({"character_id":zid,"name":"Zed2"}),
    );
    assert_eq!(u["payload"]["name"], "Zed2", "{u}");
    assert_eq!(
        call(&host, "character.delete", json!({"character_id":"kira"}))["ok"],
        false
    );
    let d = call(&host, "character.delete", json!({"character_id":zid}));
    assert_eq!(d["payload"]["deleted"], true, "{d}");
    host.close();
    rt.shutdown();
}

#[test]
fn provider_registry_crud_persists_and_protects_built_ins() {
    let dir = tempfile::tempdir().unwrap();
    let (host, mut rt) = Host::start(HostConfig::new(dir.path().to_path_buf())).unwrap();
    let bad = call(
        &host,
        "providers.add_provider",
        json!({"label":"x","base_url":"http://u:p@h/v1"}),
    );
    assert_eq!(bad["ok"], false);
    let a = call(
        &host,
        "providers.add_provider",
        json!({"label":"My LLM","base_url":"http://localhost:8000/v1","local":true,"first_model":"m1"}),
    );
    assert_eq!(a["ok"], true, "{a}");
    let pid = a["payload"]["provider_id"].as_str().unwrap().to_string();
    let r = call(
        &host,
        "providers.add_route",
        json!({"provider_id":pid,"model":"m2"}),
    );
    let rid = r["payload"]["route_id"].as_str().unwrap().to_string();
    assert_eq!(
        call(
            &host,
            "providers.update_route",
            json!({"route_id":rid,"changes":{"enabled":false}})
        )["ok"],
        true
    );
    assert_eq!(
        call(
            &host,
            "providers.set_default_route",
            json!({"route_id":rid})
        )["ok"],
        true
    );
    assert_eq!(
        call(
            &host,
            "providers.update_provider",
            json!({"provider_id":"ollama","changes":{"enabled":false}})
        )["ok"],
        false
    );
    assert_eq!(
        call(
            &host,
            "providers.remove_route",
            json!({"route_id":"ollama"})
        )["ok"],
        false
    );
    let g = call(&host, "providers.get_routes", json!({}));
    assert_eq!(g["payload"]["routes"].as_array().unwrap().len(), 4);
    assert_eq!(
        call(
            &host,
            "providers.remove_provider",
            json!({"provider_id":pid})
        )["ok"],
        true
    );
    let g = call(&host, "providers.get_routes", json!({}));
    assert_eq!(g["payload"]["routes"].as_array().unwrap().len(), 2);
    host.close();
    rt.shutdown();
}
