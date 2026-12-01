use std::{fs, path::PathBuf, time::{SystemTime, UNIX_EPOCH}};

use kira_memory_engine::{
    index, lifecycle, prompt, text, CharacterId, FactDraft, HistoryMessage, MemoryStore,
};

const FIXTURE: &str = include_str!("../fixtures/memory_task2_extended.json");
const NOW: i64 = 1_800_000_000;

fn root(label: &str) -> PathBuf {
    let nonce = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |v| v.as_nanos());
    std::env::temp_dir().join(format!("kira-memory-task2-{label}-{nonce}"))
}

fn draft(predicate: &str, value: &str, status: &str, valid_to: Option<i64>) -> FactDraft {
    FactDraft {
        subject: "user".to_owned(),
        predicate: predicate.to_owned(),
        value: value.to_owned(),
        text: value.to_owned(),
        category: if predicate == "event" { "event" } else { "permanent" }.to_owned(),
        status: status.to_owned(),
        tier: "active".to_owned(),
        source_kind: "conversation".to_owned(),
        valid_from: 0,
        valid_to,
        supersedes: Vec::new(),
        legacy: false,
        origin_key: None,
    }
}

fn character(value: &str) -> CharacterId {
    CharacterId::new(value).unwrap_or_else(|error| panic!("valid fixture character rejected: {error}"))
}

#[test]
fn extended_fixture_text_and_multilingual_retrieval_match() {
    let fixture: serde_json::Value = serde_json::from_str(FIXTURE).expect("fixture JSON");
    let documents = fixture["retrieval"]["documents"].as_array().expect("documents")
        .iter().map(|value| value.as_str().expect("document").to_owned()).collect::<Vec<_>>();
    for case in fixture["retrieval"]["cases"].as_array().expect("retrieval cases") {
        let query = case["query"].as_str().expect("query");
        let expected = case["expected_order"].as_array().expect("expected order")
            .iter().map(|value| value.as_u64().expect("document index") as usize).collect::<Vec<_>>();
        assert_eq!(index::rank_texts(&documents, query), expected, "case {}", case["name"]);
    }
    assert_eq!(text::normalize("ي و ك و ۱۲۳ و نیم‌فاصله"), "ی و ک و 123 و نیم فاصله");
    assert!(!text::needs_recall("سلام"));
    assert!(text::needs_recall("یادته من فردا امتحان دارم؟"));
}

#[test]
fn retrieval_filters_uncertain_superseded_and_expired_facts() {
    let root = root("retrieval-state");
    let kira = character("kira");
    let store = MemoryStore::open(&root, &kira).expect("open store");
    store.create_fact(&kira, &draft("name", "His name is Arman", "active", None), NOW - 100).expect("certain name");
    store.create_fact(&kira, &draft("age", "27", "uncertain", None), NOW - 90).expect("uncertain age");
    store.create_fact(&kira, &draft("name", "His name is Ali", "superseded", None), NOW - 80).expect("superseded name");
    store.create_fact(&kira, &draft("event", "Exam", "active", Some(NOW - 1)), NOW - 70).expect("expired event");

    let facts = store.retrieve(&kira, "Arman 27 Exam Ali", 20, NOW, 2_000).expect("retrieve");
    let texts = facts.iter().map(|fact| fact.text.as_str()).collect::<Vec<_>>();
    assert!(texts.contains(&"His name is Arman"));
    assert!(texts.contains(&"27"));
    assert!(!texts.contains(&"His name is Ali"));
    assert!(!texts.contains(&"Exam"));
    drop(store);
    let _ = fs::remove_dir_all(root);
}

#[test]
fn prompt_fixture_covers_kira_ren_mika_and_budget_boundaries() {
    let fixture: serde_json::Value = serde_json::from_str(FIXTURE).expect("fixture JSON");
    for name in ["kira", "ren", "mika"] {
        let root = root(name);
        let id = character(name);
        let store = MemoryStore::open(&root, &id).expect("open store");
        store.create_fact(&id, &draft("name", "His name is Arman", "active", None), NOW - 100).expect("name fact");
        store.create_fact(&id, &draft("note", "The user is a robotics engineer", "active", None), NOW - 90).expect("note fact");
        let block = prompt::build_block(&store, &id, &[], false, NOW, None, 4_200).expect("build block");
        let block_empty_query = prompt::build_block(&store, &id, &[], false, NOW, Some("  "), 4_200).expect("empty query block");
        assert_eq!(block, block_empty_query, "empty query semantics for {name}");
        assert!(block.contains("His name is Arman"));
        assert!(block.contains("robotics engineer"));
        if name == "kira" {
            assert!(block.contains(fixture["prompt_blocks"]["characters"]["kira"]["full_header"].as_str().expect("Kira header")));
        } else {
            let prefix = fixture["prompt_blocks"]["characters"][name]["header_prefix"].as_str().expect("character header");
            assert!(block.starts_with(prefix), "header for {name}");
        }
        for budget in fixture["prompt_blocks"]["budgets"].as_array().expect("budgets") {
            let limit = budget.as_u64().expect("budget") as usize;
            let bounded = prompt::build_block(&store, &id, &[], false, NOW, None, limit).expect("bounded block");
            assert!(bounded.chars().count() <= limit, "{name} exceeded {limit}");
        }
        let tiny = prompt::build_block(&store, &id, &[], false, NOW, None, 1).expect("tiny block");
        assert!(tiny.is_empty());
        drop(store);
        let _ = fs::remove_dir_all(root);
    }
}

#[test]
fn summary_and_maintain_fixture_preserve_text_and_source_ids() {
    let fixture: serde_json::Value = serde_json::from_str(FIXTURE).expect("fixture JSON");
    let rows = fixture["summaries"]["messages"].as_array().expect("messages").iter().map(|item| {
        HistoryMessage {
            id: item["id"].as_str().unwrap_or_default().to_owned(),
            role: item["role"].as_str().unwrap_or_default().to_owned(),
            content: item["content"].as_str().unwrap_or_default().to_owned(),
            state_labels: item["state_labels"].as_array().map(|labels| labels.iter()
                .filter_map(|label| label.as_str().map(str::to_owned)).collect()).unwrap_or_default(),
        }
    }).collect::<Vec<_>>();
    assert_eq!(prompt::summarize(&rows), fixture["summaries"]["expected"].as_str().expect("summary expectation"));

    let root = root("maintain");
    let kira = character("kira");
    let store = MemoryStore::open(&root, &kira).expect("open store");
    let mut history = Vec::new();
    for index in 0..100 {
        history.push(HistoryMessage {
            id: format!("message-{index}"),
            role: "user".to_owned(),
            content: format!("The user discussed a distinct subject number {index} and its practical details."),
            state_labels: Vec::new(),
        });
    }
    assert!(lifecycle::needs_summary(&store, &kira, history.len(), 30).expect("summary due"));
    assert!(lifecycle::maintain(&store, &kira, &history, 30, NOW).expect("maintain"));
    let summaries = store.list_summaries(&kira, 10).expect("summaries");
    assert_eq!(summaries.len(), fixture["summaries"]["maintain"]["expected_summary_count"].as_u64().expect("count") as usize);
    assert_eq!(store.get_meta(&kira, "summarized").expect("cursor").as_deref(), Some("30"));
    let ids: Vec<String> = serde_json::from_str(&summaries[0].source_ids).expect("source ids");
    assert_eq!(ids.len(), fixture["summaries"]["maintain"]["expected_source_ids"].as_u64().expect("source count") as usize);
    assert_eq!(ids[0], "message-0");
    assert_eq!(ids[29], "message-29");
    drop(store);
    let _ = fs::remove_dir_all(root);
}

#[test]
fn lifecycle_archive_restore_and_editable_ids_are_stable() {
    let fixture: serde_json::Value = serde_json::from_str(FIXTURE).expect("fixture JSON");
    let root = root("lifecycle");
    let kira = character("kira");
    let store = MemoryStore::open(&root, &kira).expect("open store");
    let expired = store.create_fact(&kira, &draft("event", "Expired exam", "active", Some(NOW - 1)), NOW - 100).expect("expired fact");
    let old_superseded = store.create_fact(&kira, &draft("note", "Old preference", "superseded", None), NOW - 7_776_001).expect("old superseded");
    let report = lifecycle::archive_expired(&store, &kira, NOW).expect("archive sweep");
    assert_eq!(report.archived_expired, 1);
    assert_eq!(report.archived_superseded, 1);
    let archived = store.list_facts(&kira, true, 100).expect("all facts");
    assert!(archived.iter().any(|fact| fact.id == expired.id && fact.tier == "archive"));
    assert!(archived.iter().any(|fact| fact.id == old_superseded.id && fact.tier == "archive"));
    let restored = lifecycle::restore_fact(&store, &kira, &expired.id, NOW).expect("restore fact");
    assert_eq!(restored.id, expired.id);
    assert_eq!(restored.valid_to, None);

    let editable = lifecycle::list_items(&store, &kira, true, 100, NOW).expect("editable list");
    let item = editable.iter().find(|item| item.id == restored.id.as_str()).expect("stable fact id");
    assert_eq!(item.group, "moment");
    assert!(lifecycle::update_item(&store, &kira, &item.id, "Updated exam memory", NOW + 1).expect("edit"));
    let after = lifecycle::list_items(&store, &kira, true, 100, NOW + 1).expect("edited list");
    assert!(after.iter().any(|item| item.id == item_id_for(&restored.id) && item.text == "Updated exam memory"));

    for legacy in fixture["editable_ids"]["legacy_persona_ids"].as_array().expect("legacy IDs") {
        assert_eq!(legacy["id"].as_str().expect("id").len(), 8);
    }
    assert!(fixture["editable_ids"]["legacy_evidence_id"]["example"].as_str().expect("ev id").starts_with("ev:"));
    drop(store);
    let _ = fs::remove_dir_all(root);
}

fn item_id_for(id: &kira_memory_engine::FactId) -> String {
    id.as_str().to_owned()
}
