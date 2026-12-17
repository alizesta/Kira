use kira_host::chat::ChatStore;
use kira_host::bootstrap::{Host, HostConfig};
use kira_host::sqlite_store::SqliteChatStore;
use serde_json::{json, Value};

fn call(h: &Host, cmd: &str, payload: Value) -> Value {
    call_with_id(h, "q", cmd, payload)
}

fn call_with_id(h: &Host, request_id: &str, cmd: &str, payload: Value) -> Value {
    serde_json::from_str(&h.handle(
        &json!({"protocol_version":1,"request_id":request_id,"command":cmd,"payload":payload}).to_string(),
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
    let f = call(
        &host,
        "emotion.feedback",
        json!({"character_id":"kira","category":"liked_support","confidence":0.8}),
    );
    assert_eq!(f["ok"], true, "{f}");
    assert_eq!(
        call(
            &host,
            "emotion.feedback",
            json!({"character_id":"kira","category":"bogus"})
        )["ok"],
        false
    );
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
fn emotion_reply_user_turn_and_memory_event_handlers_apply_and_scope() {
    let dir = tempfile::tempdir().unwrap();
    let (host, mut rt) = Host::start(HostConfig::new(dir.path().to_path_buf())).unwrap();
    let reply = call_with_id(
        &host,
        "reply-1",
        "emotion.reply",
        json!({
            "character_id":"kira",
            "emotions":["happy"],
            "intensity":70,
            "text":"hello there"
        }),
    );
    assert_eq!(reply["ok"], true, "{reply}");
    assert_eq!(reply["payload"]["applied"], true, "{reply}");
    assert!(
        reply["payload"]["emotions"].to_string().contains("happy"),
        "{reply}"
    );
    assert_eq!(
        call_with_id(
            &host,
            "reply-bad",
            "emotion.reply",
            json!({"character_id":"kira","emotions":["happy"],"intensity":200,"text":"x"})
        )["ok"],
        false
    );
    let current = call(&host, "emotion.current", json!({"character_id":"kira"}));
    assert_eq!(current["ok"], true, "{current}");
    assert!(
        current["payload"]["state"].to_string().contains("happy"),
        "{current}"
    );

    let turn = call_with_id(
        &host,
        "turn-1",
        "emotion.user_turn",
        json!({
            "character_id":"kira",
            "signals":["thanks","bogus"],
            "model_signals":["praise"],
            "model_weight":0.2
        }),
    );
    assert_eq!(turn["ok"], true, "{turn}");
    assert_eq!(turn["payload"]["applied"], true, "{turn}");
    assert_eq!(
        call_with_id(
            &host,
            "turn-bad",
            "emotion.user_turn",
            json!({"character_id":"kira","signals":[],"model_weight":-1})
        )["ok"],
        false
    );

    let memory = call_with_id(
        &host,
        "mem-1",
        "emotion.memory_event",
        json!({
            "character_id":"kira",
            "kind":"interaction",
            "text":"we talked about tea",
            "impact":0.4,
            "signal":"thanks"
        }),
    );
    assert_eq!(memory["ok"], true, "{memory}");
    assert_eq!(memory["payload"]["applied"], true, "{memory}");
    assert_eq!(
        call_with_id(
            &host,
            "mem-bad",
            "emotion.memory_event",
            json!({"character_id":"kira","kind":"bogus","text":"x"})
        )["ok"],
        false
    );
    let scoped = call_with_id(
        &host,
        "reply-ren",
        "emotion.reply",
        json!({"character_id":"ren","emotions":["happy"],"intensity":40,"text":"x"}),
    );
    assert_eq!(scoped["ok"], true, "{scoped}");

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
    let unavailable = call(
        &host,
        "voice.update_settings",
        json!({"values":{"default_tts_backend":"kitten","tts_engine":"kitten"}}),
    );
    assert_eq!(unavailable["ok"], false, "{unavailable}");
    assert_eq!(unavailable["error"]["code"], "invalid_payload");
    assert!(unavailable["error"]["message"].as_str().is_some_and(|m| m.contains("unavailable")));
    let after = call(&host, "voice.settings_snapshot", json!({}));
    assert_ne!(after["payload"]["values"]["default_tts_backend"], "kitten");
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

#[test]
fn host_migrates_existing_emotion_files_and_reuses_the_legacy_memory_root() {
    let dir = tempfile::tempdir().unwrap();
    let data = dir.path();
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs() as f64;
    let legacy_runtime = data.join("kira_emotional_state.json");
    let legacy_mood = data.join("kira_mood.json");
    std::fs::write(
        &legacy_runtime,
        serde_json::json!({
            "updated": now,
            "last_interaction": now,
            "energy": 81.0,
            "emotions": {"happy": 84.0},
            "behaviors": {},
            "relationship": {
                "trust": 66.0,
                "closeness": 40.0,
                "familiarity": 25.0,
                "comfort": 55.0,
                "tension": 0.0
            },
            "memories": [{
                "kind": "interaction",
                "text": "legacy migration sentinel",
                "impact": 12.0,
                "created": now - 20.0,
                "reinforced_at": now - 5.0,
                "signal": "praise"
            }]
        })
        .to_string(),
    )
    .unwrap();
    std::fs::write(&legacy_mood, r#"{"scores":{"happy":55},"energy":72}"#).unwrap();

    // Ren's previous native sidecar lived in rust_feedback_shadow, not in the new
    // journal directory. Seed a valid schema-v5 aggregate to exercise that exact path.
    let ren = kira_core::CharacterId::new("ren").unwrap();
    let ren_profile = kira_emotional_engine::CharacterProfile {
        id: ren.clone(),
        display_name: "Ren".to_owned(),
        identity_version: 1,
        baseline_traits: std::collections::BTreeMap::new(),
    };
    let mut ren_runtime = kira_emotional_engine::SelfAwarenessRuntime::new();
    ren_runtime.register(ren_profile, now - 2.0).unwrap();
    assert!(ren_runtime
        .observe_memory_event(
            &ren,
            "interaction",
            "legacy Ren sidecar sentinel",
            12.0,
            now - 1.0,
            Some("down"),
            "ren-legacy-sidecar",
        )
        .unwrap());
    let sidecar_directory = data.join("rust_feedback_shadow");
    std::fs::create_dir_all(&sidecar_directory).unwrap();
    let ren_sidecar = sidecar_directory.join("ren.emotion.json");
    std::fs::write(
        &ren_sidecar,
        ren_runtime
            .aggregate_snapshot_json(&ren, now - 1.0)
            .unwrap(),
    )
    .unwrap();

    let (host, mut runtime) = Host::start(HostConfig::new(data.to_path_buf())).unwrap();

    let current = call(&host, "emotion.current", json!({"character_id":"kira"}));
    assert_eq!(current["ok"], true, "{current}");
    assert_eq!(current["payload"]["memory_count"], 1, "{current}");
    let ren_current = call(&host, "emotion.current", json!({"character_id":"ren"}));
    assert_eq!(ren_current["ok"], true, "{ren_current}");
    assert_eq!(ren_current["payload"]["memory_count"], 1, "{ren_current}");
    assert!(
        ren_sidecar.is_file(),
        "legacy Emotion sidecar source must be retained"
    );
    assert!(
        legacy_runtime.is_file(),
        "legacy runtime source must be retained"
    );
    assert!(legacy_mood.is_file(), "legacy mood source must be retained");
    assert!(
        data.join("emotion_runtime")
            .join("kira.emotion.sqlite3")
            .is_file(),
        "the existing RustEmotionRuntime database location must be reused"
    );

    let note = call(
        &host,
        "memory.add_note",
        json!({"character_id":"kira","text":"memory root sentinel"}),
    );
    assert_eq!(note["ok"], true, "{note}");
    assert!(
        data.join("memory_v3")
            .join("kira")
            .join("memory.sqlite3")
            .is_file(),
        "the existing MemoryEngine database location must be reused"
    );

    host.close();
    runtime.shutdown();
}

#[test]
fn chat_export_transcript_ipc_is_byte_bounded_and_keeps_the_newest_message() {
    let dir = tempfile::tempdir().unwrap();
    let (host, mut rt) = Host::start(HostConfig::new(dir.path().to_path_buf())).unwrap();
    let chat_path = SqliteChatStore::preferred_path(dir.path());
    let chat = SqliteChatStore::open(&chat_path).unwrap();
    chat.create_conversation("kira", "export-host", "", &json!({}))
        .unwrap();
    chat.append_turn(
        "kira",
        "export-host",
        "user",
        "older transcript entry",
        "export-turn-1",
    )
    .unwrap();
    let large_message = "x".repeat(8 * 1024 * 1024 + 128);
    chat.append_turn(
        "kira",
        "export-host",
        "assistant",
        &large_message,
        "export-turn-2",
    )
    .unwrap();
    drop(chat);

    let exported = call(
        &host,
        "chat.export_transcript",
        json!({"character_id":"kira","conversation_id":"export-host"}),
    );
    assert_eq!(exported["ok"], true, "{exported}");
    let transcript = exported["payload"]["transcript"]
        .as_str()
        .expect("transcript string");
    assert!(transcript.len() <= 8 * 1024 * 1024);
    assert_eq!(exported["payload"]["message_count"], 1);
    assert_eq!(exported["payload"]["total_messages"], 2);
    assert_eq!(exported["payload"]["truncated"], true);
    assert!(transcript.contains("[message truncated]"));
    assert!(!transcript.contains("older transcript entry"));

    host.close();
    rt.shutdown();
}

#[test]
fn chat_history_backfill_resumes_by_memory_watermark_and_is_character_scoped() {
    let dir = tempfile::tempdir().unwrap();
    let (host, mut rt) = Host::start(HostConfig::new(dir.path().to_path_buf())).unwrap();
    let chat_path = SqliteChatStore::preferred_path(dir.path());
    let chat = SqliteChatStore::open(&chat_path).unwrap();
    chat.create_conversation("kira", "history-kira", "", &json!({}))
        .unwrap();
    chat.create_conversation("ren", "history-ren", "", &json!({}))
        .unwrap();

    let first_id = chat
        .append_turn(
            "kira",
            "history-kira",
            "user",
            "I live in Toronto.",
            "kira-turn-1",
        )
        .unwrap();
    let second_id = chat
        .append_turn(
            "kira",
            "history-kira",
            "assistant",
            "I will remember that.",
            "kira-turn-1",
        )
        .unwrap();
    chat.append_turn(
        "ren",
        "history-ren",
        "user",
        "I live in Paris.",
        "ren-turn-1",
    )
    .unwrap();
    drop(chat);

    let first = call(
        &host,
        "memory.backfill_history",
        json!({"character_id":"kira","limit":1}),
    );
    assert_eq!(first["ok"], true, "{first}");
    assert_eq!(first["payload"]["processed"], 1);
    assert_eq!(first["payload"]["watermark"], first_id.to_string());
    assert_eq!(first["payload"]["has_more"], true);

    let second = call(
        &host,
        "memory.backfill_history",
        json!({"character_id":"kira","limit":1}),
    );
    assert_eq!(second["ok"], true, "{second}");
    assert_eq!(second["payload"]["processed"], 1);
    assert_eq!(second["payload"]["watermark"], second_id.to_string());
    assert_eq!(second["payload"]["has_more"], false);

    let finished = call(
        &host,
        "memory.backfill_history",
        json!({"character_id":"kira","limit":1}),
    );
    assert_eq!(finished["ok"], true, "{finished}");
    assert_eq!(finished["payload"]["processed"], 0);
    assert_eq!(finished["payload"]["has_more"], false);

    let ren = call(
        &host,
        "memory.backfill_history",
        json!({"character_id":"ren","limit":10}),
    );
    assert_eq!(ren["ok"], true, "{ren}");
    assert_eq!(ren["payload"]["processed"], 1, "{ren}");
    assert_eq!(ren["payload"]["has_more"], false);

    host.close();
    rt.shutdown();
}


#[test]
fn introspection_confirm_capability_is_scoped() {
    let dir = tempfile::tempdir().unwrap();
    let (host, mut rt) = Host::start(HostConfig::new(dir.path().to_path_buf())).unwrap();
    let w = call(
        &host,
        "introspection.user_confirmed_capability",
        json!({"character_id":"kira","capability":"singing"}),
    );
    assert_eq!(w["ok"], true, "{w}");
    let k = call(&host, "introspection.self_model", json!({"character_id":"kira"}));
    assert!(k["payload"]["verified_capabilities"].to_string().contains("singing"), "{k}");
    let r = call(&host, "introspection.self_model", json!({"character_id":"ren"}));
    assert!(!r["payload"]["verified_capabilities"].to_string().contains("singing"), "{r}");
    host.close();
    rt.shutdown();
}
