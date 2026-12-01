use super::*;
use serde_json::{json, Value};
use rusqlite::{params, Connection};
use std::{
    fs,
    time::{SystemTime, UNIX_EPOCH},
};

fn test_store(label: &str, character_name: &str) -> (std::path::PathBuf, CharacterId, MemoryStore) {
    let nonce = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let root = std::env::temp_dir().join(format!("kira-memory-{label}-{nonce}"));
    let character = CharacterId::new(character_name).unwrap();
    let store = MemoryStore::open(&root, &character).unwrap();
    (root, character, store)
}

#[test]
fn quarantine_history_is_bounded_per_character() {
    let (root, character, store) = test_store("quarantine-cap", "kira");
    let database = store.database_path(&character).unwrap().to_path_buf();
    let mut connection = Connection::open(database).unwrap();

    for index in 0..(common::MAX_QUARANTINE_ITEMS_PER_CHARACTER + 7) {
        let transaction = connection.transaction().unwrap();
        common::quarantine_tx(
            &transaction,
            &character,
            "invalid source quote",
            &format!("payload-{index}"),
            index,
        )
        .unwrap();
        transaction.commit().unwrap();
    }

    let count: i64 = connection
        .query_row(
            "SELECT COUNT(*) FROM quarantine WHERE character_id=?1",
            params![character.as_str()],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(count, common::MAX_QUARANTINE_ITEMS_PER_CHARACTER);

    let oldest: String = connection
        .query_row(
            "SELECT payload FROM quarantine WHERE character_id=?1 ORDER BY created_at ASC, id ASC LIMIT 1",
            params![character.as_str()],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(oldest, "payload-7");

    drop(connection);
    drop(store);
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn frozen_python_habit_observation_fixture_matches_and_replay_is_idempotent() {
    let fixture: Value =
        serde_json::from_str(include_str!("../../fixtures/memory_task2_parity.json")).unwrap();
    let habits_fixture = &fixture["habits"];
    let (root, character, store) = test_store("habit-fixture", "kira");

    let steps = habits_fixture["observation_steps"].as_array().unwrap();
    for (index, step) in steps.iter().enumerate() {
        let content = step["content"].as_str().unwrap();
        let timestamp = step["timestamp"].as_i64().unwrap();
        let flags = ObservationFlags {
            local_date: step["local_date"].as_str().unwrap().to_owned(),
            local_hour: step["local_hour"].as_u64().unwrap() as u8,
            assistant_style_ok: false,
        };
        let report = observe_message(
            &store,
            &character,
            &format!("habit-message-{index}"),
            "user",
            content,
            timestamp,
            &flags,
        )
        .unwrap()
        .unwrap();
        assert!(report.habit_updated);

        let actual = store.get_habits(&character).unwrap().unwrap();
        let expected = &step["expected"];
        assert_eq!(actual.messages, expected["messages"].as_u64().unwrap());
        assert_eq!(actual.chars, expected["chars"].as_u64().unwrap());
        assert_eq!(actual.first_seen, expected["first_seen"].as_i64());
        assert_eq!(
            actual.days,
            serde_json::from_value::<Vec<String>>(expected["days"].clone()).unwrap()
        );
    }

    let final_habits = store.get_habits(&character).unwrap().unwrap();
    let expected_final = &habits_fixture["observation_final"];
    assert_eq!(
        final_habits.hour_counts,
        serde_json::from_value::<Vec<u64>>(expected_final["hours"].clone()).unwrap()
    );
    assert_eq!(
        final_habits.messages,
        expected_final["messages"].as_u64().unwrap()
    );
    assert_eq!(
        final_habits.chars,
        expected_final["chars"].as_u64().unwrap()
    );

    let last = steps.last().unwrap();
    let replay_flags = ObservationFlags {
        local_date: last["local_date"].as_str().unwrap().to_owned(),
        local_hour: last["local_hour"].as_u64().unwrap() as u8,
        assistant_style_ok: false,
    };
    assert!(observe_message(
        &store,
        &character,
        "habit-message-2",
        "user",
        last["content"].as_str().unwrap(),
        last["timestamp"].as_i64().unwrap(),
        &replay_flags,
    )
    .unwrap()
    .is_none());
    assert_eq!(store.get_habits(&character).unwrap().unwrap(), final_habits);

    drop(store);
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn assistant_messages_are_never_extracted_as_user_facts() {
    let (root, character, store) = test_store("assistant-source", "ren");
    let flags = ObservationFlags {
        local_date: "2024-01-01".to_owned(),
        local_hour: 12,
        assistant_style_ok: true,
    };
    observe_message(
        &store,
        &character,
        "assistant-1",
        "assistant",
        "My name is Alex. I work as a software engineer.",
        1_704_110_400,
        &flags,
    )
    .unwrap()
    .unwrap();

    assert!(store.list_facts(&character, true, 100).unwrap().is_empty());
    assert_eq!(store.list_voice_samples(&character, 30).unwrap().len(), 1);

    drop(store);
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn corrupt_history_watermark_rejects_observation_instead_of_repopulating_memory() {
    let (root, character, store) = test_store("corrupt-history-watermark", "mika");
    // `set_meta` validates the watermark, so corrupt the stored value directly.
    rusqlite::Connection::open(store.database_path(&character).unwrap())
        .unwrap()
        .execute(
            "UPDATE meta SET value='not-a-number' WHERE key='history_watermark'",
            [],
        )
        .unwrap();
    let flags = ObservationFlags {
        local_date: "2024-01-01".to_owned(),
        local_hour: 12,
        assistant_style_ok: false,
    };

    let result = observe_message(
        &store,
        &character,
        "123",
        "user",
        "My name is Alex.",
        10,
        &flags,
    );
    assert!(matches!(result, Err(MemoryError::CorruptDatabase(_))));
    assert!(store.list_facts(&character, true, 100).unwrap().is_empty());

    drop(store);
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn model_fact_fixture_policy_requires_user_quotes_and_quarantines_invalid_claims() {
    let fixture: Value =
        serde_json::from_str(include_str!("../../fixtures/memory_task2_parity.json")).unwrap();
    let expected = &fixture["ingestion"]["model_validation"];
    let (root, character, store) = test_store("model-validation", "mika");
    let sources = vec![
        ModelSource {
            source_id: "1".to_owned(),
            speaker: "user".to_owned(),
            text: "My name is Alex".to_owned(),
        },
        ModelSource {
            source_id: "2".to_owned(),
            speaker: "user".to_owned(),
            text: "I live in Amsterdam".to_owned(),
        },
        ModelSource {
            source_id: "3".to_owned(),
            speaker: "assistant".to_owned(),
            text: "I am telling you that your name is Sam".to_owned(),
        },
        ModelSource {
            source_id: "4".to_owned(),
            speaker: "user".to_owned(),
            text: "I live in Brussels".to_owned(),
        },
    ];
    let raw = json!({
        "facts": [
            {
                "subject": "user", "predicate": "name", "value": "Alex",
                "text": "His name is Alex", "category": "permanent", "status": "active",
                "quotes": [{"source_id": "1", "speaker": "user", "quote": "My name is Alex"}]
            },
            {
                "subject": "user", "predicate": "place", "value": "Amsterdam",
                "text": "He lives in Amsterdam", "category": "unverified", "status": "active",
                "quotes": [{"source_id": "2", "speaker": "user", "quote": "I live in Amsterdam"}]
            },
            {
                "subject": "user", "predicate": "name", "value": "Sam",
                "text": "His name is Sam", "category": "permanent", "status": "active",
                "quotes": [{"source_id": "3", "speaker": "assistant", "quote": "your name is Sam"}]
            },
            {
                "subject": "user", "predicate": "place", "value": "Antwerp",
                "text": "He lives in Antwerp", "category": "permanent", "status": "active",
                "quotes": [{"source_id": "4", "speaker": "user", "quote": "I live in Antwerp"}]
            }
        ]
    })
    .to_string();

    let report = ingest_model_facts(&store, &character, "model-batch-1", &raw, &sources, 100)
        .unwrap()
        .unwrap();
    assert_eq!(
        report.accepted,
        expected["accepted"].as_u64().unwrap() as usize
    );
    assert_eq!(
        report.rejected.len(),
        expected["rejected"].as_array().unwrap().len() + 1,
        "Rust additionally rejects assistant-origin claims per the documented safety deviation"
    );
    assert!(report
        .rejected
        .iter()
        .any(|reason| reason.contains("assistant-sourced")));
    assert_eq!(store.list_facts(&character, true, 100).unwrap().len(), 2);

    assert!(
        ingest_model_facts(&store, &character, "model-batch-1", &raw, &sources, 101)
            .unwrap()
            .is_none()
    );
    assert_eq!(store.list_facts(&character, true, 100).unwrap().len(), 2);

    drop(store);
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn uncertainty_correction_and_like_dislike_supersession_match_policy() {
    let (root, character, store) = test_store("supersession-policy", "kira");
    let flags = ObservationFlags {
        local_date: "2024-01-01".to_owned(),
        local_hour: 12,
        assistant_style_ok: false,
    };

    observe_message(
        &store,
        &character,
        "name-1",
        "user",
        "My name is Alex.",
        10,
        &flags,
    )
    .unwrap()
    .unwrap();
    let alex = store
        .list_facts(&character, true, 100)
        .unwrap()
        .into_iter()
        .find(|fact| fact.predicate == "name" && fact.value == "Alex")
        .unwrap();
    assert_eq!(alex.status, "active");

    observe_message(
        &store,
        &character,
        "name-2",
        "user",
        "Maybe my name is Bob.",
        11,
        &flags,
    )
    .unwrap()
    .unwrap();
    let after_uncertain = store.list_facts(&character, true, 100).unwrap();
    let bob = after_uncertain
        .iter()
        .find(|fact| fact.predicate == "name" && fact.value == "Bob")
        .unwrap();
    assert_eq!(bob.status, "uncertain");
    assert_eq!(
        after_uncertain
            .iter()
            .find(|fact| fact.id == alex.id)
            .unwrap()
            .status,
        "active",
        "an uncertain replacement must not supersede an established value"
    );

    observe_message(
        &store,
        &character,
        "name-3",
        "user",
        "Actually, my name is Alice.",
        12,
        &flags,
    )
    .unwrap()
    .unwrap();
    let after_correction = store.list_facts(&character, true, 100).unwrap();
    let alice = after_correction
        .iter()
        .find(|fact| fact.predicate == "name" && fact.value == "Alice")
        .unwrap();
    assert_eq!(alice.status, "active");
    assert_eq!(alice.supersedes.len(), 2);
    for old in [&alex, bob] {
        assert_eq!(
            after_correction
                .iter()
                .find(|fact| fact.id == old.id)
                .unwrap()
                .status,
            "superseded"
        );
    }

    observe_message(
        &store,
        &character,
        "like-1",
        "user",
        "I really like green tea.",
        13,
        &flags,
    )
    .unwrap()
    .unwrap();
    observe_message(
        &store,
        &character,
        "like-2",
        "user",
        "I really hate tea.",
        14,
        &flags,
    )
    .unwrap()
    .unwrap();
    let final_facts = store.list_facts(&character, true, 100).unwrap();
    assert_eq!(
        final_facts
            .iter()
            .find(|fact| fact.predicate == "like" && fact.value == "green tea")
            .unwrap()
            .status,
        "superseded"
    );
    assert_eq!(
        final_facts
            .iter()
            .find(|fact| fact.predicate == "dislike" && fact.value == "tea")
            .unwrap()
            .status,
        "active"
    );

    drop(store);
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn habit_lines_match_frozen_python_cases_and_preserve_tie_order() {
    let fixture: Value =
        serde_json::from_str(include_str!("../../fixtures/memory_task2_parity.json")).unwrap();
    let cases = &fixture["habits"]["lines"];

    let make_record = |messages: u64, chars: u64, hours: Vec<u64>| HabitRecord {
        hour_counts: hours,
        messages,
        chars,
        first_seen: Some(1_704_110_400),
        first_seen_date: Some("2024-01-01".to_owned()),
        days: vec!["2024-01-01".to_owned(), "2024-01-02".to_owned()],
    };

    let mut night = vec![0; 24];
    night[0] = 20;
    let mut evening = vec![0; 24];
    evening[18] = 20;
    let mut tied = vec![0; 24];
    tied[0] = 10;
    tied[6] = 10;

    let fixtures = [
        ("insufficient_messages", make_record(3, 52, vec![0; 24])),
        ("night_short", make_record(20, 200, night)),
        ("evening_long", make_record(20, 4_000, evening)),
        ("tied_bands", make_record(20, 2_000, tied)),
    ];

    for (name, record) in fixtures {
        let actual = habit_lines_from_record(&record);
        let expected: Vec<String> = serde_json::from_value(cases[name].clone()).unwrap();
        assert_eq!(actual, expected, "habit-line fixture: {name}");
    }
}

#[test]
fn oversized_model_fact_batch_is_quarantined_without_partial_ingestion() {
    let (root, character, store) = test_store("model-overflow", "kira");
    let facts = (0..=12).map(|_| json!({})).collect::<Vec<_>>();
    let raw = json!({"facts": facts}).to_string();
    let report = ingest_model_facts(&store, &character, "model-overflow-batch", &raw, &[], 100)
        .unwrap()
        .unwrap();
    assert_eq!(report.accepted, 0);
    assert_eq!(report.rejected.len(), 1);
    assert!(report.rejected[0].contains("maximum"));
    assert!(store.list_facts(&character, true, 100).unwrap().is_empty());
    assert_eq!(store.memory_counts(&character).unwrap().quarantine_items, 1);
    drop(store);
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn duplicate_model_source_ids_are_rejected_without_overwriting_sources() {
    let (root, character, store) = test_store("model-duplicate-source", "ren");
    let sources = vec![
        ModelSource {
            source_id: "7".to_owned(),
            speaker: "user".to_owned(),
            text: "My name is Alex".to_owned(),
        },
        ModelSource {
            source_id: "7".to_owned(),
            speaker: "user".to_owned(),
            text: "My name is Bob".to_owned(),
        },
    ];
    let raw = json!({"facts": [{
        "subject": "user", "predicate": "name", "value": "Alex",
        "text": "His name is Alex", "category": "permanent", "status": "active",
        "quotes": [{"source_id": "7", "speaker": "user", "quote": "My name is Alex"}]
    }]})
    .to_string();
    let report = ingest_model_facts(
        &store,
        &character,
        "model-duplicate-source-batch",
        &raw,
        &sources,
        100,
    )
    .unwrap()
    .unwrap();
    assert_eq!(report.accepted, 0);
    assert!(report
        .rejected
        .iter()
        .any(|reason| reason.contains("duplicated")));
    assert!(store.list_facts(&character, true, 100).unwrap().is_empty());
    assert_eq!(store.memory_counts(&character).unwrap().quarantine_items, 1);
    drop(store);
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn model_fact_expiry_rejects_noncanonical_calendar_dates() {
    let (root, character, store) = test_store("model-expiry-date", "mika");
    let sources = vec![ModelSource {
        source_id: "9".to_owned(),
        speaker: "user".to_owned(),
        text: "I live in Berlin".to_owned(),
    }];
    let raw = json!({"facts": [{
        "subject": "user", "predicate": "place", "value": "Berlin",
        "text": "He lives in Berlin", "category": "temporary", "status": "active",
        "valid_to": "2025-01-01garbage",
        "quotes": [{"source_id": "9", "speaker": "user", "quote": "I live in Berlin"}]
    }]})
    .to_string();
    let report = ingest_model_facts(
        &store,
        &character,
        "model-expiry-date-batch",
        &raw,
        &sources,
        100,
    )
    .unwrap()
    .unwrap();
    assert_eq!(report.accepted, 0);
    assert!(report
        .rejected
        .iter()
        .any(|reason| reason.contains("YYYY-MM-DD")));
    assert!(store.list_facts(&character, true, 100).unwrap().is_empty());
    assert_eq!(store.memory_counts(&character).unwrap().quarantine_items, 1);
    drop(store);
    fs::remove_dir_all(root).unwrap();
}
