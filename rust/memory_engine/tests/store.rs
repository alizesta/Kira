use std::{fs, path::PathBuf, time::{SystemTime, UNIX_EPOCH}};

use kira_memory_engine::{CharacterId, FactDraft, FactId, MemoryError, MemoryStore};
use rusqlite::Connection;

fn test_directory(label: &str) -> PathBuf {
    let nonce = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
    std::env::temp_dir().join(format!("kira-memory-{label}-{nonce}"))
}

fn draft(text: &str) -> FactDraft {
    FactDraft {
        subject: "user".to_owned(),
        predicate: "pref_len".to_owned(),
        value: "concise".to_owned(),
        text: text.to_owned(),
        category: "permanent".to_owned(),
        status: "active".to_owned(),
        tier: "active".to_owned(),
        source_kind: "conversation".to_owned(),
        valid_from: None,
        valid_to: None,
        supersedes: None,
        legacy: false,
        origin_key: None,
    }
}

#[test]
fn character_ids_are_closed_and_fact_ids_are_opaque() {
    assert!(CharacterId::new("kira").is_ok());
    assert!(CharacterId::new("ren").is_ok());
    assert!(CharacterId::new("mika").is_ok());
    assert!(CharacterId::new("other").is_err());

    let first = FactId::generate();
    let second = FactId::generate();
    assert_ne!(first, second);
    assert!(FactId::parse(first.as_str()).is_ok());
}

#[test]
fn fact_identity_survives_text_edits_and_message_claims_are_idempotent() {
    let root = test_directory("crud");
    let store = MemoryStore::open(&root, CharacterId::new("kira").unwrap()).unwrap();
    let id = store.insert_fact(&draft("The user prefers concise answers."), 100).unwrap();
    assert!(store.update_fact_text(&id, "The user prefers short answers.", 101).unwrap());
    let saved = store.get_fact(&id).unwrap().unwrap();
    assert_eq!(saved.id, id.as_str());
    assert_eq!(saved.text, "The user prefers short answers.");

    assert!(store.mark_message_processed("message-1", 102).unwrap());
    assert!(!store.mark_message_processed("message-1", 103).unwrap());
    assert!(store.is_message_processed("message-1").unwrap());

    drop(store);
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn each_character_has_an_independent_database() {
    let root = test_directory("isolation");
    let kira = MemoryStore::open(&root, CharacterId::new("kira").unwrap()).unwrap();
    let ren = MemoryStore::open(&root, CharacterId::new("ren").unwrap()).unwrap();
    let id = kira.insert_fact(&draft("Kira-only fact."), 100).unwrap();

    assert!(kira.get_fact(&id).unwrap().is_some());
    assert!(ren.get_fact(&id).unwrap().is_none());

    drop(kira);
    drop(ren);
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn corrupt_database_is_preserved_and_restored_from_verified_backup() {
    let root = test_directory("recovery");
    let store = MemoryStore::open(&root, CharacterId::new("mika").unwrap()).unwrap();
    let id = store.insert_fact(&draft("A recoverable fact."), 200).unwrap();
    store.backup_now().unwrap();
    let database = store.database_path().to_path_buf();
    drop(store);

    fs::write(&database, b"not a sqlite database").unwrap();
    let recovered = MemoryStore::open(&root, CharacterId::new("mika").unwrap()).unwrap();
    assert!(recovered.get_fact(&id).unwrap().is_some());
    let character_dir = database.parent().unwrap();
    assert!(fs::read_dir(character_dir).unwrap().any(|entry| {
        entry.unwrap().file_name().to_string_lossy().starts_with("memory.corrupt-")
    }));

    drop(recovered);
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn database_identity_mismatch_is_refused_even_when_a_valid_backup_exists() {
    let root = test_directory("identity-mismatch");
    let store = MemoryStore::open(&root, CharacterId::new("kira").unwrap()).unwrap();
    let database = store.database_path().to_path_buf();
    drop(store);

    let connection = Connection::open(&database).unwrap();
    connection.execute(
        "UPDATE meta SET value='ren' WHERE key='character_id'",
        [],
    ).unwrap();
    drop(connection);

    let reopened = MemoryStore::open(&root, CharacterId::new("kira").unwrap());
    assert!(matches!(reopened, Err(MemoryError::CharacterMismatch { .. })));
    fs::remove_dir_all(root).unwrap();
}
