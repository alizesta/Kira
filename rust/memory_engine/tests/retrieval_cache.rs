use std::{
    fs,
    path::PathBuf,
    time::{SystemTime, UNIX_EPOCH},
};

use kira_memory_engine::{CharacterId, FactDraft, MemoryStore};

fn root() -> PathBuf {
    let nonce = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |value| value.as_nanos());
    std::env::temp_dir().join(format!("kira-memory-vector-cache-{nonce}"))
}

fn draft(text: &str) -> FactDraft {
    FactDraft {
        subject: "user".to_owned(),
        predicate: "note".to_owned(),
        value: text.to_owned(),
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
fn vector_cache_is_reused_and_invalidated_after_vector_writes() {
    let directory = root();
    let character = CharacterId::new("kira").expect("valid character");
    let store = MemoryStore::open(&directory, &character).expect("open memory store");
    let first = store
        .create_fact(&character, &draft("robotics arm project"), 100)
        .expect("first fact");
    let second = store
        .create_fact(&character, &draft("travel plans"), 101)
        .expect("second fact");

    store
        .save_vector(&character, &first.id, "cache-test", 1, &[1.0, 0.0], 102)
        .expect("first vector");
    store
        .save_vector(&character, &second.id, "cache-test", 1, &[0.0, 1.0], 103)
        .expect("second vector");
    let query = [1.0_f32, 0.0];
    let initial = store
        .retrieve_hybrid(
            &character,
            "unmatched zebra query",
            Some(&query),
            Some("cache-test"),
            1,
            2,
            200,
            2_000,
            20_000,
        )
        .expect("initial hybrid retrieval");
    assert_eq!(
        initial.first().map(|fact| fact.id.as_str()),
        Some(first.id.as_str())
    );

    store
        .save_vector(&character, &first.id, "cache-test", 1, &[0.0, 1.0], 201)
        .expect("replace first vector");
    store
        .save_vector(&character, &second.id, "cache-test", 1, &[1.0, 0.0], 202)
        .expect("replace second vector");
    let refreshed = store
        .retrieve_hybrid(
            &character,
            "unmatched zebra query",
            Some(&query),
            Some("cache-test"),
            1,
            2,
            203,
            2_000,
            20_000,
        )
        .expect("retrieval after cache invalidation");
    assert_eq!(
        refreshed.first().map(|fact| fact.id.as_str()),
        Some(second.id.as_str())
    );

    drop(store);
    let _ = fs::remove_dir_all(directory);
}
