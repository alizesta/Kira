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

#[test]
fn host_chat_history_isolation_holds_for_kira_ren_and_mika() {
    let directory = tempfile::tempdir().expect("temporary host data directory");
    let mut config = HostConfig::new(directory.path().to_path_buf());
    config.news_offline = true;
    let (host, mut runtime) = Host::start(config).expect("Host starts");

    let mut conversation_ids = Vec::new();
    for (character, title) in [
        ("kira", "Kira private conversation"),
        ("ren", "Ren private conversation"),
        ("mika", "Mika private conversation"),
    ] {
        let created = call(
            &host,
            "chat.create_conversation",
            json!({"character_id": character, "title": title}),
        );
        assert_eq!(created["ok"], json!(true), "{created}");
        conversation_ids.push(created["payload"]["conversation_id"].as_str().expect("conversation id").to_owned());
    }

    // Character-scoped listing returns only the owning character's conversations.
    for (index, (character, expected_title)) in [
        ("kira", "Kira private conversation"),
        ("ren", "Ren private conversation"),
        ("mika", "Mika private conversation"),
    ]
    .into_iter()
    .enumerate()
    {
        let listed = call(
            &host,
            "chat.list_conversations",
            json!({"character_id": character}),
        );
        assert_eq!(listed["ok"], json!(true), "{listed}");
        let conversations = listed["payload"]["conversations"]
            .as_array()
            .expect("conversation list");
        assert!(conversations.iter().any(|item| item["title"] == expected_title));
        for other in [
            "Kira private conversation",
            "Ren private conversation",
            "Mika private conversation",
        ] {
            if other != expected_title {
                assert!(!conversations.iter().any(|item| item["title"] == other));
            }
        }

        // Even knowing a foreign conversation ID cannot mutate its title.
        if index != 0 {
            let attempted = call(
                &host,
                "chat.update_conversation",
                json!({
                    "character_id": character,
                    "conversation_id": conversation_ids[0],
                    "title": "CROSS-CHARACTER-MUTATION"
                }),
            );
            assert_eq!(attempted["ok"], json!(false), "{attempted}");
        }
    }

    let kira_list = call(
        &host,
        "chat.list_conversations",
        json!({"character_id": "kira"}),
    );
    let kira_conversation = kira_list["payload"]["conversations"]
        .as_array()
        .expect("Kira conversation list")
        .iter()
        .find(|item| item["conversation_id"] == conversation_ids[0])
        .expect("Kira conversation remains present");
    assert_eq!(kira_conversation["title"], json!("Kira private conversation"));

    host.close();
    runtime.shutdown();
}
