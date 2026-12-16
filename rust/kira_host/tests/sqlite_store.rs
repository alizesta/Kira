use kira_host::chat::ChatStore;
use kira_host::sqlite_store::SqliteChatStore;
use rusqlite::Connection;
use serde_json::json;

#[test]
fn append_recent_and_character_isolation() {
    let d = tempfile::tempdir().unwrap();
    let s = SqliteChatStore::open(&d.path().join("c.db")).unwrap();
    s.append("kira", "c1", "user", "hi").unwrap();
    s.append("kira", "c1", "assistant", "hello").unwrap();
    let r = s.recent("kira", "c1", 10).unwrap();
    assert_eq!((r.len(), r[1].content.as_str()), (2, "hello"));
    // another character can neither read nor write that conversation
    assert!(s.append("ren", "c1", "user", "x").is_err());
    assert!(s.recent("ren", "c1", 10).unwrap().is_empty());
    assert!(s.messages("ren", "c1", 10, 0).is_err());
    assert!(s.append("kira", "c1", "root", "x").is_err());
    assert_eq!(s.recent("kira", "c1", 1).unwrap()[0].content, "hello");
}

#[test]
fn conversations_list_filter_and_messages_paging() {
    let d = tempfile::tempdir().unwrap();
    let s = SqliteChatStore::open(&d.path().join("c.db")).unwrap();
    s.create_conversation("kira", "a", "First", &json!({}))
        .unwrap();
    s.create_conversation("kira", "b", "", &json!({})).unwrap();
    assert!(s.create_conversation("ren", "a", "", &json!({})).is_err());
    assert_eq!(s.list_conversations("kira", &[]).unwrap().len(), 2);
    assert!(s
        .list_conversations("kira", &["archived".into()])
        .unwrap()
        .is_empty());
    assert!(s.list_conversations("ren", &[]).unwrap().is_empty());
    for i in 0..5 {
        s.append("kira", "a", "user", &format!("m{i}")).unwrap();
    }
    let page = s.messages("kira", "a", 2, 0).unwrap();
    assert_eq!(
        (page[0]["content"].clone(), page[1]["content"].clone()),
        (json!("m3"), json!("m4"))
    );
    let after = s
        .messages("kira", "a", 10, page[0]["id"].as_i64().unwrap())
        .unwrap();
    assert_eq!(after.len(), 1);
}

#[test]
fn python_compatible_schema_is_written_and_reopened() {
    let d = tempfile::tempdir().unwrap();
    let p = d.path().join("c.db");
    SqliteChatStore::open(&p)
        .unwrap()
        .append("kira", "c", "user", "x")
        .unwrap();
    let c = Connection::open(&p).unwrap();
    let v: i64 = c
        .query_row("PRAGMA user_version", [], |r| r.get(0))
        .unwrap();
    assert_eq!(v, 2);
    let (status, meta): (String, String) = c
        .query_row("SELECT status, metadata FROM messages", [], |r| {
            Ok((r.get(0)?, r.get(1)?))
        })
        .unwrap();
    assert_eq!((status.as_str(), meta.as_str()), ("complete", "{}"));
    drop(c);
    assert_eq!(
        SqliteChatStore::open(&p)
            .unwrap()
            .recent("kira", "c", 5)
            .unwrap()
            .len(),
        1
    );
}

#[test]
fn newer_or_unmigrated_databases_are_refused_and_untouched() {
    let d = tempfile::tempdir().unwrap();
    let newer = d.path().join("n.db");
    let c = Connection::open(&newer).unwrap();
    c.execute_batch(
        "CREATE TABLE messages(id INTEGER PRIMARY KEY, role TEXT); PRAGMA user_version = 9;",
    )
    .unwrap();
    drop(c);
    assert!(SqliteChatStore::open(&newer).is_err());
    let legacy = d.path().join("l.db");
    let c = Connection::open(&legacy).unwrap();
    c.execute_batch("CREATE TABLE messages(id INTEGER PRIMARY KEY, body TEXT); INSERT INTO messages VALUES (1,'keep me');").unwrap();
    drop(c);
    assert!(SqliteChatStore::open(&legacy).is_err());
    let c = Connection::open(&legacy).unwrap();
    let n: i64 = c
        .query_row("SELECT count(*) FROM messages", [], |r| r.get(0))
        .unwrap();
    assert_eq!(n, 1);
    let tables: i64 = c
        .query_row(
            "SELECT count(*) FROM sqlite_master WHERE type='table'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(tables, 1);
}

#[test]
fn history_commands_over_ipc() {
    use kira_ipc::dispatch::Dispatcher;
    use kira_ipc::schema::Registry;
    use std::sync::Arc;
    let d = tempfile::tempdir().unwrap();
    let store = Arc::new(SqliteChatStore::open(&d.path().join("c.db")).unwrap());
    let mut disp = Dispatcher::new(Registry::load().unwrap());
    kira_host::history::register(&mut disp, store.clone()).unwrap();
    let call = |cmd: &str, payload: serde_json::Value| {
        disp.dispatch_value(
            &json!({"protocol_version":1,"request_id":"q","command":cmd,"payload":payload})
                .to_string(),
        )
    };
    let made = call(
        "chat.create_conversation",
        json!({"character_id": "kira", "title": "T"}),
    );
    let cid = made["payload"]["conversation_id"]
        .as_str()
        .unwrap()
        .to_string();
    store.append("kira", &cid, "user", "hey").unwrap();
    let list = call("chat.list_conversations", json!({"character_id": "kira"}));
    assert_eq!(list["payload"]["conversations"][0]["title"], json!("T"));
    let m = call(
        "chat.get_messages",
        json!({"character_id": "kira", "conversation_id": cid}),
    );
    assert_eq!(m["payload"]["messages"][0]["content"], json!("hey"));
    let foreign = call(
        "chat.get_messages",
        json!({"character_id": "ren", "conversation_id": cid}),
    );
    assert_eq!(foreign["error"]["code"], json!("invalid_argument"));
    assert_eq!(
        call("chat.list_conversations", json!({"character_id": "ren"}))["payload"]["conversations"],
        json!([])
    );
}

#[test]
fn rewind_turn_deletes_that_turn_and_everything_after_it() {
    let d = tempfile::tempdir().unwrap();
    let s = SqliteChatStore::open(&d.path().join("c.db")).unwrap();
    s.append_turn("kira", "c1", "user", "one", "t1").unwrap();
    s.append_turn("kira", "c1", "assistant", "a1", "t1").unwrap();
    s.append_turn("kira", "c1", "user", "two", "t2").unwrap();
    s.append_turn("kira", "c1", "assistant", "a2", "t2").unwrap();
    assert!(s.rewind_turn("ren", "c1", "t2").is_err());
    assert!(s.rewind_turn("kira", "c1", "nope").is_err());
    assert_eq!(s.rewind_turn("kira", "c1", "t2").unwrap().as_deref(), Some("two"));
    let left = s.recent("kira", "c1", 10).unwrap();
    assert_eq!(left.len(), 2);
    assert_eq!(left[1].content, "a1");
    assert_eq!(s.rewind_turn("kira", "c1", "t1").unwrap().as_deref(), Some("one"));
    assert!(s.recent("kira", "c1", 10).unwrap().is_empty());
}

#[test]
fn transcript_export_is_byte_bounded_utf8_safe_and_prefers_newest_rows() {
    let directory = tempfile::tempdir().unwrap();
    let store = SqliteChatStore::open(&directory.path().join("chat.db")).unwrap();
    store
        .create_conversation("kira", "conversation", "", &json!({}))
        .unwrap();
    store
        .append("kira", "conversation", "user", "older history that must not be partially appended")
        .unwrap();
    store
        .append("kira", "conversation", "assistant", &"🧠".repeat(200))
        .unwrap();

    let export = store
        .export_transcript("kira", "conversation", 128, 100_000)
        .unwrap();
    assert!(export.truncated);
    assert_eq!(export.total_messages, 2);
    assert_eq!(export.exported_messages, 1);
    assert!(export.transcript.len() <= 128);
    assert!(export.transcript.starts_with("assistant: "));
    assert!(export.transcript.contains("[message truncated]"));
    assert!(!export.transcript.contains("older history"));
    assert!(export.transcript.is_char_boundary(export.transcript.len()));

    let empty = store
        .export_transcript("ren", "conversation", 128, 100)
        .unwrap_err();
    assert!(empty.contains("unknown conversation"));
}

#[test]
fn message_page_limit_is_clamped() {
    let d = tempfile::tempdir().unwrap();
    let s = SqliteChatStore::open(&d.path().join("c.db")).unwrap();
    for i in 0..2005 {
        s.append("kira", "c1", "user", &format!("m{i}")).unwrap();
    }
    assert_eq!(s.messages("kira", "c1", 0, 0).unwrap().len(), 1);
    assert_eq!(s.messages("kira", "c1", 200, 0).unwrap().len(), 200);
    assert_eq!(s.messages("kira", "c1", 2000, 0).unwrap().len(), 2000);
    // usize::MAX would wrap to -1 (= unlimited in SQLite) without the clamp
    assert_eq!(s.messages("kira", "c1", usize::MAX, 0).unwrap().len(), 2000);
    assert_eq!(s.messages("kira", "c1", (i64::MAX as usize) + 5, 0).unwrap().len(), 2000);
}
