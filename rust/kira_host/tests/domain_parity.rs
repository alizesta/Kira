use kira_host::bootstrap::{Host, HostConfig};
use serde_json::{json, Value};

fn call(host: &Host, command: &str, payload: Value) -> Value {
    let request = json!({
        "protocol_version": 1,
        "request_id": format!("domain-parity-{command}"),
        "command": command,
        "payload": payload
    });
    serde_json::from_str(&host.handle(&request.to_string()))
        .expect("Host returns a JSON response")
}

fn scoped_call(host: &Host, command: &str, envelope_character: &str, payload: Value) -> Value {
    let request = json!({
        "protocol_version": 1,
        "request_id": format!("domain-parity-{command}-{envelope_character}"),
        "command": command,
        "character_id": envelope_character,
        "payload": payload
    });
    serde_json::from_str(&host.handle(&request.to_string()))
        .expect("Host returns a JSON response")
}

#[test]
fn host_memory_isolation_holds_for_kira_ren_and_mika() {
    let directory = tempfile::tempdir().expect("temporary host data directory");
    let mut config = HostConfig::new(directory.path().to_path_buf());
    config.news_offline = true;
    let (host, mut runtime) = Host::start(config).expect("Host starts");

    let mut note_ids = Vec::new();
    for (character, marker) in [
        ("kira", "KIRA-PRIVATE-MEMORY"),
        ("ren", "REN-PRIVATE-MEMORY"),
        ("mika", "MIKA-PRIVATE-MEMORY"),
    ] {
        let added = call(
            &host,
            "memory.add_note",
            json!({"character_id": character, "text": marker}),
        );
        assert_eq!(added["ok"], json!(true), "{added}");
        note_ids.push(added["payload"]["item_id"].as_str().expect("item id").to_owned());
    }

    for (index, (character, marker)) in [
        ("kira", "KIRA-PRIVATE-MEMORY"),
        ("ren", "REN-PRIVATE-MEMORY"),
        ("mika", "MIKA-PRIVATE-MEMORY"),
    ]
    .into_iter()
    .enumerate()
    {
        let listed = call(&host, "memory.list", json!({"character_id": character}));
        assert_eq!(listed["ok"], json!(true), "{listed}");
        let items = listed["payload"]["items"].as_array().expect("memory items");
        assert!(items.iter().any(|item| item["text"] == marker));
        for other in ["KIRA-PRIVATE-MEMORY", "REN-PRIVATE-MEMORY", "MIKA-PRIVATE-MEMORY"] {
            if other != marker {
                assert!(!items.iter().any(|item| item["text"] == other));
            }
        }

        if index != 0 {
            let attempted = call(
                &host,
                "memory.delete_item",
                json!({"character_id": character, "item_id": note_ids[0]}),
            );
            assert_eq!(attempted["ok"], json!(true), "{attempted}");
            assert_eq!(attempted["payload"]["deleted"], json!(false));
        }
    }

    let kira_after_foreign_delete =
        call(&host, "memory.list", json!({"character_id": "kira"}));
    assert!(
        kira_after_foreign_delete["payload"]["items"]
            .as_array()
            .expect("Kira memory")
            .iter()
            .any(|item| item["text"] == "KIRA-PRIVATE-MEMORY"),
        "Ren/Mika must not delete Kira's private memory"
    );

    let mismatch = scoped_call(
        &host,
        "memory.add_note",
        "ren",
        json!({"character_id": "mika", "text": "MUST-NOT-BE-WRITTEN"}),
    );
    assert_eq!(mismatch["ok"], json!(false));
    assert_eq!(mismatch["error"]["code"], json!("scope_mismatch"));

    let mika_after_mismatch = call(&host, "memory.list", json!({"character_id": "mika"}));
    assert!(
        !mika_after_mismatch["payload"]["items"]
            .as_array()
            .expect("Mika memory")
            .iter()
            .any(|item| item["text"] == "MUST-NOT-BE-WRITTEN")
    );

    host.close();
    runtime.shutdown();
}
