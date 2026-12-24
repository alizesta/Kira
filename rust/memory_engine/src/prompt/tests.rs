use super::*;
use crate::store::FactDraft;
use std::{
    fs,
    time::{SystemTime, UNIX_EPOCH},
};

fn test_store(character_id: &str) -> (std::path::PathBuf, MemoryStore, CharacterId) {
    let stamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos());
    let root =
        std::env::temp_dir().join(format!("kira-memory-prompt-{}-{stamp}", std::process::id()));
    fs::create_dir_all(&root).unwrap();
    let character = CharacterId::new(character_id).unwrap();
    let store = MemoryStore::open(&root, &character).unwrap();
    (root, store, character)
}

fn draft(predicate: &str, text: &str, now: i64) -> FactDraft {
    FactDraft {
        subject: "user".to_owned(),
        predicate: predicate.to_owned(),
        value: text.to_owned(),
        text: text.to_owned(),
        category: "permanent".to_owned(),
        status: "active".to_owned(),
        tier: "active".to_owned(),
        source_kind: "user".to_owned(),
        valid_from: now,
        valid_to: None,
        supersedes: Vec::new(),
        origin_key: None,
    }
}

#[test]
fn ren_rendering_uses_user_perspective_not_kira_pronouns() {
    let (root, store, character) = test_store("ren");
    let mut fact = draft("note", "The user prefers concise answers", 1);
    fact.status = "uncertain".to_owned();
    let record = store.create_fact(&character, &fact, 1).unwrap();
    let rendered = render_fact(&character, &record, 2, Some("older preference"), true);
    assert!(rendered.contains("the user sounded unsure"));
    assert!(rendered.contains("the user changed this"));
    assert!(!rendered.contains("he sounded"));
    drop(store);
    let _ = fs::remove_dir_all(root);
}

#[test]
fn fitting_keeps_complete_lines_and_never_exceeds_budget() {
    let header = "H";
    let parts = vec![
        "Section\n- first\n- second".to_owned(),
        "Later\n- item".to_owned(),
    ];
    let result = fit_memory_block(header, &parts, 15);
    assert!(result.starts_with("H"));
    assert!(result.chars().count() <= 15);
    assert!(!result.contains("- second"));
}

#[test]
fn query_followup_only_joins_anaphoric_short_turns() {
    assert_eq!(
        query_from_context("I have an exam tomorrow", "what about it"),
        "I have an exam tomorrow what about it"
    );
    assert_eq!(
        query_from_context("I have an exam tomorrow", "hello"),
        "hello"
    );
    assert_eq!(
        query_from_context("I have an exam tomorrow", "more details"),
        "more details"
    );
}

#[test]
fn prompt_is_character_isolated_and_query_relevance_is_applied() {
    let now = 1_800_000_000;
    let (root, kira_store, kira) = test_store("kira");
    let (ren_root, ren_store, ren) = test_store("ren");
    kira_store
        .create_fact(
            &kira,
            &draft("name", "His name is Arman", now - 100),
            now - 100,
        )
        .unwrap();
    kira_store
        .create_fact(
            &kira,
            &draft("note", "He has an exam tomorrow", now - 90),
            now - 90,
        )
        .unwrap();
    ren_store
        .create_fact(
            &ren,
            &draft("note", "The user is a robotics engineer", now - 80),
            now - 80,
        )
        .unwrap();

    let kira_block = build_block(
        &kira_store,
        &kira,
        &[],
        false,
        now,
        None,
        DEFAULT_BLOCK_BUDGET,
    )
    .unwrap();
    let ren_block = build_block(
        &ren_store,
        &ren,
        &[],
        false,
        now,
        None,
        DEFAULT_BLOCK_BUDGET,
    )
    .unwrap();
    assert!(kira_block.contains("His name is Arman"));
    assert!(!kira_block.contains("robotics engineer"));
    assert!(ren_block.contains("robotics engineer"));
    assert!(!ren_block.contains("Arman"));
    // OPT-085: a query-less block (Gemini Live) still dates each fact so staleness is visible.
    assert!(ren_block.contains("robotics engineer ["), "{ren_block}");

    let relevant = build_block(
        &kira_store,
        &kira,
        &[],
        false,
        now,
        Some("exam tomorrow"),
        DEFAULT_BLOCK_BUDGET,
    )
    .unwrap();
    assert!(relevant.contains("He has an exam tomorrow"));
    assert!(relevant.contains("["));
    let small_talk = build_block(
        &kira_store,
        &kira,
        &[],
        false,
        now,
        Some("hello"),
        DEFAULT_BLOCK_BUDGET,
    )
    .unwrap();
    assert!(small_talk.contains("His name is Arman"));
    assert!(!small_talk.contains("exam tomorrow"));

    // A new conversation has no older transcript, but must still see identity from
    // the same character-scoped persistent store.
    let new_conversation = build_block(
        &kira_store,
        &kira,
        &[],
        false,
        now,
        Some("اسمم چیه؟"),
        DEFAULT_BLOCK_BUDGET,
    )
    .unwrap();
    assert!(new_conversation.contains("His name is Arman"));

    drop(kira_store);
    drop(ren_store);
    let _ = fs::remove_dir_all(root);
    let _ = fs::remove_dir_all(ren_root);
}
