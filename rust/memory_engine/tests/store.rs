use std::{
    fs,
    path::PathBuf,
    time::{SystemTime, UNIX_EPOCH},
};

use kira_memory_engine::{CharacterId, FactDraft, FactId, MemoryError, MemoryStore};
use rusqlite::Connection;

fn test_directory(label: &str) -> PathBuf {
    let nonce = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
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
        valid_from: 0,
        valid_to: None,
        supersedes: Vec::new(),
        origin_key: None,
    }
}

#[test]
fn character_ids_are_closed_and_fact_ids_are_opaque() {
    assert!(CharacterId::new("kira").is_ok());
    assert!(CharacterId::new("ren").is_ok());
    assert!(CharacterId::new("mika").is_ok());
    // The shared CharacterId accepts any safe identifier; the memory store keeps the closed set.
    let other = CharacterId::new("other").unwrap();
    let other_root = std::env::temp_dir().join(format!("kira-closed-set-{}", std::process::id()));
    assert!(MemoryStore::open(&other_root, &other).is_err());
    let _ = std::fs::remove_dir_all(&other_root);

    let character = CharacterId::new("kira").unwrap();
    let first = FactId::generate(&character);
    let second = FactId::generate(&character);
    assert_ne!(first, second);
    assert!(FactId::parse(&character, first.as_str()).is_ok());
}

#[test]
fn fact_identity_survives_edits_and_native_origin_is_idempotent() {
    let root = test_directory("crud");
    let character = CharacterId::new("kira").unwrap();
    let store = MemoryStore::open(&root, &character).unwrap();

    let mut initial = draft("The user prefers concise answers.");
    initial.origin_key = Some("fact:persona:stable-1".to_owned());
    let saved = store.create_fact(&character, &initial, 100).unwrap();
    let repeated = store.create_fact(&character, &initial, 101).unwrap();
    assert_eq!(saved.id, repeated.id);

    let mut edited = draft("The user prefers short answers.");
    edited.origin_key = initial.origin_key.clone();
    let updated = store
        .update_fact(&character, &saved.id, &edited, 102)
        .unwrap();
    assert_eq!(updated.id, saved.id);
    assert_eq!(updated.text, "The user prefers short answers.");

    drop(store);
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn each_character_has_an_independent_database() {
    let root = test_directory("isolation");
    let kira_id = CharacterId::new("kira").unwrap();
    let ren_id = CharacterId::new("ren").unwrap();
    let kira = MemoryStore::open(&root, &kira_id).unwrap();
    let ren = MemoryStore::open(&root, &ren_id).unwrap();
    let fact = kira
        .create_fact(&kira_id, &draft("Kira-only fact."), 100)
        .unwrap();

    assert!(kira.get_fact(&kira_id, &fact.id).unwrap().is_some());
    assert!(ren.get_fact(&ren_id, &fact.id).unwrap().is_none());

    drop(kira);
    drop(ren);
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn corrupt_database_is_preserved_and_restored_from_verified_backup() {
    let root = test_directory("recovery");
    let character = CharacterId::new("mika").unwrap();
    let store = MemoryStore::open(&root, &character).unwrap();
    let fact = store
        .create_fact(&character, &draft("A recoverable fact."), 200)
        .unwrap();
    store.checkpoint_and_backup(&character).unwrap();
    let database = store.database_path(&character).unwrap().to_path_buf();
    drop(store);

    fs::write(&database, b"not a sqlite database").unwrap();
    let recovered = MemoryStore::open(&root, &character).unwrap();
    assert!(recovered.get_fact(&character, &fact.id).unwrap().is_some());
    let character_dir = database.parent().unwrap();
    assert!(fs::read_dir(character_dir).unwrap().any(|entry| {
        entry
            .unwrap()
            .file_name()
            .to_string_lossy()
            .contains(".corrupt.")
    }));

    drop(recovered);
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn database_identity_mismatch_is_refused_even_when_a_valid_backup_exists() {
    let root = test_directory("identity-mismatch");
    let character = CharacterId::new("kira").unwrap();
    let store = MemoryStore::open(&root, &character).unwrap();
    store.checkpoint_and_backup(&character).unwrap();
    let database = store.database_path(&character).unwrap().to_path_buf();
    drop(store);

    let connection = Connection::open(&database).unwrap();
    connection
        .execute("UPDATE meta SET value='ren' WHERE key='character_id'", [])
        .unwrap();
    drop(connection);

    let reopened = MemoryStore::open(&root, &character);
    assert!(matches!(
        reopened,
        Err(MemoryError::CharacterMismatch { .. })
    ));
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn explicit_restore_reverts_to_latest_verified_snapshot() {
    let root = test_directory("explicit-restore");
    let character = CharacterId::new("ren").unwrap();
    let store = MemoryStore::open(&root, &character).unwrap();
    let original = store
        .create_fact(&character, &draft("Original snapshot."), 300)
        .unwrap();
    store.checkpoint_and_backup(&character).unwrap();

    let mut changed = draft("Uncheckpointed replacement.");
    changed.origin_key = None;
    store
        .update_fact(&character, &original.id, &changed, 301)
        .unwrap();
    store.restore_latest_backup(&character).unwrap();

    let restored = store.get_fact(&character, &original.id).unwrap().unwrap();
    assert_eq!(restored.text, "Original snapshot.");

    drop(store);
    fs::remove_dir_all(root).unwrap();
}
