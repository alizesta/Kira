use super::*;
use std::time::{SystemTime, UNIX_EPOCH};

fn fact_draft(value: &str) -> FactDraft {
    FactDraft {
        subject: "user".to_owned(),
        predicate: "pref".to_owned(),
        value: value.to_owned(),
        text: value.to_owned(),
        category: "permanent".to_owned(),
        status: "active".to_owned(),
        tier: "active".to_owned(),
        source_kind: "user_message".to_owned(),
        valid_from: 1,
        valid_to: None,
        supersedes: Vec::new(),
        origin_key: None,
    }
}

#[test]
fn memory_store_keeps_the_existing_character_allowlist() {
    let root = std::env::temp_dir().join(format!(
        "aone-memory-character-allowlist-{}",
        std::process::id()
    ));
    let custom = CharacterId::new("custom-character").unwrap();
    assert!(matches!(
        MemoryStore::open(&root, &custom),
        Err(MemoryError::InvalidCharacterId(_))
    ));
    let _ = fs::remove_dir_all(root);
}

#[test]
fn editing_fact_content_keeps_its_stable_character_scoped_id() {
    let nonce = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let root = std::env::temp_dir().join(format!("aone-memory-fact-id-{nonce}"));
    let character = CharacterId::new("kira").unwrap();
    let store = MemoryStore::open(&root, &character).unwrap();

    let created = store
        .create_fact(&character, &fact_draft("tea"), 10)
        .unwrap();
    let mut edited = fact_draft("coffee");
    edited.origin_key = Some("fixture:stable-id".to_owned());
    let updated = store
        .update_fact(&character, &created.id, &edited, 11)
        .unwrap();

    assert_eq!(created.id, updated.id);
    assert_eq!(updated.value, "coffee");
    drop(store);
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn supersession_tracks_multiple_ids_and_optional_evidence_message_ids() {
    let nonce = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let root = std::env::temp_dir().join(format!("aone-memory-supersession-{nonce}"));
    let character = CharacterId::new("ren").unwrap();
    let store = MemoryStore::open(&root, &character).unwrap();

    let first = store
        .create_fact(&character, &fact_draft("old"), 10)
        .unwrap();
    let mut replacement = fact_draft("new");
    replacement.supersedes.push(first.id.clone());
    let second = store.create_fact(&character, &replacement, 11).unwrap();
    assert_eq!(second.supersedes, vec![first.id.to_string()]);

    assert!(store
        .add_evidence(
            &character,
            &second.id,
            None,
            "user",
            "I said the new value",
            11
        )
        .unwrap());
    let evidence = store.evidence_for_fact(&character, &second.id).unwrap();
    assert_eq!(evidence[0].message_id, None);

    assert!(store.delete_fact(&character, &first.id).unwrap());
    let updated = store.get_fact(&character, &second.id).unwrap().unwrap();
    assert!(updated.supersedes.is_empty());

    drop(store);
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn opening_a_copied_database_for_another_character_is_refused_without_mutation() {
    let nonce = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let root = std::env::temp_dir().join(format!("aone-memory-isolation-{nonce}"));
    let character = CharacterId::new("kira").unwrap();
    let store = MemoryStore::open(&root, &character).unwrap();
    let source = store.database_path(&character).unwrap().to_path_buf();
    drop(store);

    let other_root = root.join("other");
    let target = other_root
        .join("memory_v3")
        .join("ren")
        .join("memory.sqlite3");
    fs::create_dir_all(target.parent().ok_or("missing test parent").unwrap()).unwrap();
    fs::copy(&source, &target).unwrap();
    let before = fs::read(&target).unwrap();
    let other_character = CharacterId::new("ren").unwrap();

    let result = MemoryStore::open(&other_root, &other_character);
    assert!(matches!(result, Err(MemoryError::CharacterMismatch { .. })));
    assert_eq!(fs::read(&target).unwrap(), before);

    fs::remove_dir_all(root).unwrap();
}

#[test]
fn corrupt_primary_is_preserved_and_restored_from_verified_backup() {
    let nonce = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let root = std::env::temp_dir().join(format!("aone-memory-recovery-{nonce}"));
    let character = CharacterId::new("mika").unwrap();
    let store = MemoryStore::open(&root, &character).unwrap();
    let fact = store
        .create_fact(&character, &fact_draft("piano"), 10)
        .unwrap();
    let database_path = store.database_path(&character).unwrap().to_path_buf();
    store.checkpoint_and_backup(&character).unwrap();
    drop(store);

    fs::write(&database_path, b"not a SQLite database").unwrap();
    let recovered = MemoryStore::open(&root, &character).unwrap();
    assert_eq!(
        recovered
            .get_fact(&character, &fact.id)
            .unwrap()
            .map(|record| record.value),
        Some("piano".to_owned())
    );
    let directory = database_path
        .parent()
        .ok_or("missing database parent")
        .unwrap();
    let preserved = fs::read_dir(directory).unwrap().any(|entry| {
        entry
            .map(|item| item.file_name().to_string_lossy().contains(".corrupt."))
            .unwrap_or(false)
    });
    assert!(preserved);

    drop(recovered);
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn integrity_check_rejects_retrieval_counter_mismatch() {
    let nonce = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let root = std::env::temp_dir().join(format!("aone-memory-counter-integrity-{nonce}"));
    let character = CharacterId::new("kira").unwrap();
    let store = MemoryStore::open(&root, &character).unwrap();

    store.set_meta(&character, "vector_count", "1").unwrap();
    assert!(matches!(
        store.integrity_check(&character),
        Err(MemoryError::CorruptDatabase(_))
    ));

    drop(store);
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn native_fact_and_content_upserts_are_idempotent() {
    let nonce = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let root = std::env::temp_dir().join(format!("aone-memory-native-upsert-{nonce}"));
    let character = CharacterId::new("kira").unwrap();
    let store = MemoryStore::open(&root, &character).unwrap();

    let mut draft = fact_draft("tea");
    draft.origin_key = Some("fact:stable-id".to_owned());
    let fact = store.create_fact(&character, &draft, 10).unwrap();
    let replayed = store.create_fact(&character, &draft, 11).unwrap();
    assert_eq!(fact.id, replayed.id);
    assert!(store
        .add_evidence(
            &character,
            &fact.id,
            Some("message-1"),
            "user",
            "I like tea",
            11
        )
        .unwrap());
    assert!(!store
        .add_evidence(
            &character,
            &fact.id,
            Some("message-2"),
            "user",
            "I like tea",
            12
        )
        .unwrap());
    assert_eq!(store.evidence_count(&character).unwrap(), 1);

    let summary = SummaryRecord {
        id: "summary-1".to_owned(),
        text: "first version".to_owned(),
        ts: 10,
        count: 1,
        source_ids: "[]".to_owned(),
    };
    store.put_summary(&character, &summary).unwrap();
    let updated_summary = SummaryRecord {
        text: "updated version".to_owned(),
        ..summary
    };
    store.put_summary(&character, &updated_summary).unwrap();
    let summaries = store.list_summaries(&character, 10).unwrap();
    assert_eq!(summaries.len(), 1);
    assert_eq!(summaries[0].text, "updated version");

    let voice = VoiceSampleRecord {
        id: "voice-1".to_owned(),
        text: "first voice".to_owned(),
        ts: 1,
    };
    store.put_voice_sample(&character, &voice).unwrap();
    let updated_voice = VoiceSampleRecord {
        text: "updated voice".to_owned(),
        ..voice
    };
    store.put_voice_sample(&character, &updated_voice).unwrap();
    let voices = store.list_voice_samples(&character, 10).unwrap();
    assert_eq!(voices.len(), 1);
    assert_eq!(voices[0].text, "updated voice");

    assert_ne!(
        store
            .quarantine(&character, "rejected input", r#"{"id":1}"#, 20)
            .unwrap(),
        0
    );
    assert_eq!(
        store
            .quarantine(&character, "rejected input", r#"{"id":1}"#, 20)
            .unwrap(),
        0
    );
    assert_eq!(store.memory_counts(&character).unwrap().quarantine_items, 1);

    drop(store);
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn idempotent_operation_and_message_marker_share_one_transaction() {
    let nonce = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let root = std::env::temp_dir().join(format!("aone-memory-idempotent-{nonce}"));
    let character = CharacterId::new("kira").unwrap();
    let store = MemoryStore::open(&root, &character).unwrap();

    let first = store
        .run_idempotent(&character, "message-1", 10, |transaction| {
            transaction.execute(
                "INSERT INTO meta(key,value) VALUES('atomic-probe','committed')",
                [],
            )?;
            Ok(())
        })
        .unwrap();
    assert!(first.is_some());

    let mut replay_invoked = false;
    let replay = store
        .run_idempotent(&character, "message-1", 11, |_| {
            replay_invoked = true;
            Ok(())
        })
        .unwrap();
    assert!(replay.is_none());
    assert!(!replay_invoked);
    assert!(store.is_message_processed(&character, "message-1").unwrap());

    let failed = store.run_idempotent(
        &character,
        "message-2",
        12,
        |transaction| -> Result<(), MemoryError> {
            transaction.execute(
                "INSERT INTO meta(key,value) VALUES('rollback-probe','must-not-persist')",
                [],
            )?;
            Err(MemoryError::InvalidInput("force transaction rollback"))
        },
    );
    assert!(failed.is_err());
    assert!(!store.is_message_processed(&character, "message-2").unwrap());
    assert!(store
        .get_meta(&character, "rollback-probe")
        .unwrap()
        .is_none());

    drop(store);
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn startup_resumes_pending_forget_before_any_backup_can_be_restored() {
    let nonce = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let root = std::env::temp_dir().join(format!("aone-memory-pending-forget-{nonce}"));
    let character = CharacterId::new("kira").unwrap();
    let store = MemoryStore::open(&root, &character).unwrap();
    let fact = store
        .create_fact(&character, &fact_draft("must be forgotten"), 10)
        .unwrap();
    let database_path = store.database_path(&character).unwrap().to_path_buf();
    store.checkpoint_and_backup(&character).unwrap();

    let directory = database_path.parent().unwrap();
    fs::write(directory.join("memory.forget-all.pending"), "20").unwrap();
    assert!(store.restore_latest_backup(&character).is_err());
    assert!(store.checkpoint_and_backup(&character).is_err());
    drop(store);

    let recovered = MemoryStore::open(&root, &character).unwrap();
    assert!(recovered.get_fact(&character, &fact.id).unwrap().is_none());
    assert!(backup_candidates(directory).unwrap().is_empty());
    assert!(!directory.join("memory.forget-all.pending").exists());

    drop(recovered);
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn rewinding_messages_removes_only_facts_learned_exclusively_from_them() {
    let nonce = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let root = std::env::temp_dir().join(format!("aone-memory-invalidate-{nonce}"));
    let character = CharacterId::new("ren").unwrap();
    let store = MemoryStore::open(&root, &character).unwrap();

    let only_deleted = store.create_fact(&character, &fact_draft("from deleted"), 10).unwrap();
    let shared = store.create_fact(&character, &fact_draft("shared"), 11).unwrap();
    let untouched = store.create_fact(&character, &fact_draft("untouched"), 12).unwrap();
    assert!(store.add_evidence(&character, &only_deleted.id, Some("5"), "user", "q1", 10).unwrap());
    assert!(store.add_evidence(&character, &shared.id, Some("5"), "user", "q2", 11).unwrap());
    assert!(store.add_evidence(&character, &shared.id, Some("2"), "user", "q3", 11).unwrap());
    assert!(store.add_evidence(&character, &untouched.id, Some("1"), "user", "q4", 12).unwrap());

    let deleted = store
        .invalidate_message_sources(&character, &["5".to_owned(), "6".to_owned()])
        .unwrap();
    assert_eq!(deleted, 1);
    assert!(store.get_fact(&character, &only_deleted.id).unwrap().is_none());
    assert!(store.get_fact(&character, &shared.id).unwrap().is_some());
    assert!(store.get_fact(&character, &untouched.id).unwrap().is_some());
    let remaining = store.evidence_for_fact(&character, &shared.id).unwrap();
    assert_eq!(remaining.len(), 1);
    assert_eq!(remaining[0].message_id.as_deref(), Some("2"));
    assert_eq!(store.invalidate_message_sources(&character, &[]).unwrap(), 0);

    drop(store);
    fs::remove_dir_all(root).unwrap();
}
