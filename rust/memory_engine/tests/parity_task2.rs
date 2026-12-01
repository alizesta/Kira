use std::{
    fs,
    path::PathBuf,
    time::{SystemTime, UNIX_EPOCH},
};

use kira_memory_engine::{
    extract, index, lifecycle, prompt, text, CharacterId, FactDraft, HistoryMessage, MemoryStore,
};

const FIXTURE: &str = include_str!("../fixtures/memory_task2_extended.json");

fn root(label: &str) -> PathBuf {
    let nonce = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |v| v.as_nanos());
    std::env::temp_dir().join(format!("kira-memory-task2-{label}-{nonce}"))
}

fn character(value: &str) -> CharacterId {
    CharacterId::new(value)
        .unwrap_or_else(|error| panic!("valid fixture character rejected: {error}"))
}

fn draft(
    predicate: &str,
    value: &str,
    text: &str,
    status: &str,
    category: &str,
    valid_to: Option<i64>,
) -> FactDraft {
    FactDraft {
        subject: "user".to_owned(),
        predicate: predicate.to_owned(),
        value: value.to_owned(),
        text: text.to_owned(),
        category: category.to_owned(),
        status: status.to_owned(),
        tier: "active".to_owned(),
        source_kind: "conversation".to_owned(),
        valid_from: 0,
        valid_to,
        supersedes: Vec::new(),
        origin_key: None,
    }
}

fn history_from_fixture(value: &serde_json::Value) -> Vec<HistoryMessage> {
    value
        .as_array()
        .expect("message array")
        .iter()
        .map(|item| HistoryMessage {
            id: item["id"].as_str().unwrap_or_default().to_owned(),
            role: item["role"].as_str().unwrap_or_default().to_owned(),
            content: item["content"].as_str().unwrap_or_default().to_owned(),
            state_labels: item["state_labels"]
                .as_array()
                .map(|labels| {
                    labels
                        .iter()
                        .filter_map(|label| label.as_str().map(str::to_owned))
                        .collect()
                })
                .unwrap_or_default(),
        })
        .collect()
}

#[test]
fn extended_fixture_text_and_multilingual_retrieval_match() {
    let fixture: serde_json::Value = serde_json::from_str(FIXTURE).expect("fixture JSON");
    let documents = fixture["retrieval"]["documents"]
        .as_array()
        .expect("documents")
        .iter()
        .map(|value| value.as_str().expect("document").to_owned())
        .collect::<Vec<_>>();
    for case in fixture["retrieval"]["cases"]
        .as_array()
        .expect("retrieval cases")
    {
        let query = case["query"].as_str().expect("query");
        let expected = case["expected_order"]
            .as_array()
            .expect("expected order")
            .iter()
            .map(|value| value.as_u64().expect("document index") as usize)
            .collect::<Vec<_>>();
        assert_eq!(
            index::rank_texts(&documents, query),
            expected,
            "case {}",
            case["name"]
        );
    }
    assert_eq!(
        text::normalize("ي و ك و ۱۲۳ و نیم‌فاصله"),
        "ی و ک و 123 و نیم فاصله"
    );
    assert!(!text::needs_recall("سلام"));
    assert!(text::needs_recall("یادته من فردا امتحان دارم؟"));
}

#[test]
fn retrieval_filters_uncertain_superseded_and_expired_facts() {
    let fixture: serde_json::Value = serde_json::from_str(FIXTURE).expect("fixture JSON");
    let now = fixture["retrieval"]["state_filtering"]["now"]
        .as_i64()
        .expect("now");
    let root = root("retrieval-state");
    let kira = character("kira");
    let store = MemoryStore::open(&root, &kira).expect("open store");
    for fact in fixture["retrieval"]["state_filtering"]["facts"]
        .as_array()
        .expect("facts")
    {
        let predicate = fact["predicate"].as_str().expect("predicate");
        let value = fact["value"].as_str().expect("value");
        let id = fact["id"].as_str().expect("fixture id");
        let status = fact["status"].as_str().expect("status");
        let valid_to = fact["valid_to"].as_i64();
        let record = store
            .create_fact(
                &kira,
                &draft(
                    predicate,
                    value,
                    value,
                    status,
                    if predicate == "event" {
                        "event"
                    } else {
                        "permanent"
                    },
                    valid_to,
                ),
                now - 100,
            )
            .expect("insert fixture fact");
        assert!(!record.id.as_str().is_empty(), "{id}");
    }
    let facts = fixture["retrieval"]["state_filtering"]["facts"]
        .as_array()
        .expect("facts");
    let identity = store
        .retrieve(&kira, "Arman", 20, now, 2_000)
        .expect("identity retrieval");
    assert!(identity.iter().any(|fact| fact.value == "Arman"));
    let uncertain = store
        .retrieve(&kira, "age 27", 20, now, 2_000)
        .expect("uncertain retrieval");
    assert!(uncertain.iter().any(|fact| fact.value == "27"));
    let superseded = store
        .retrieve(&kira, "Ali changed", 20, now, 2_000)
        .expect("superseded retrieval");
    assert!(!superseded.iter().any(|fact| fact.value == "Ali"));
    let expired = store
        .retrieve(&kira, "Exam expired", 20, now, 2_000)
        .expect("expiry retrieval");
    assert!(!expired.iter().any(|fact| fact.value == "Exam"));
    assert_eq!(
        facts
            .iter()
            .filter(|fact| fact["expected_recall"] == true)
            .count(),
        2
    );
    drop(store);
    let _ = fs::remove_dir_all(root);
}

#[test]
fn prompt_fixture_covers_kira_ren_mika_and_budget_boundaries() {
    let fixture: serde_json::Value = serde_json::from_str(FIXTURE).expect("fixture JSON");
    let fixed = &fixture["prompt_blocks"]["fixed_store"];
    let now = fixed["now"].as_i64().expect("fixed-store timestamp");
    let older = fixed["older_user_messages"]
        .as_array()
        .expect("older messages")
        .iter()
        .map(|message| prompt::OlderMessage {
            role: "user".to_owned(),
            content: message.as_str().expect("message").to_owned(),
        })
        .collect::<Vec<_>>();
    for name in ["kira", "ren", "mika"] {
        let root = root(name);
        let id = character(name);
        let store = MemoryStore::open(&root, &id).expect("open store");
        for fact in fixed["facts"].as_array().expect("fixed facts") {
            let predicate = fact["predicate"].as_str().expect("predicate");
            let value = fact["value"].as_str().expect("value");
            let text = fact["text"].as_str().expect("text");
            let created_at = fact["created_at"].as_i64().expect("created_at");
            let category = if predicate == "event" {
                "event"
            } else {
                "permanent"
            };
            store
                .create_fact(
                    &id,
                    &draft(predicate, value, text, "active", category, None),
                    created_at,
                )
                .expect("insert fixed fact");
        }
        let block =
            prompt::build_block(&store, &id, &older, false, now, None, 4_200).expect("build block");
        let block_empty_query =
            prompt::build_block(&store, &id, &older, false, now, Some("  "), 4_200)
                .expect("empty query block");
        assert_eq!(block, block_empty_query, "empty query semantics for {name}");
        let query = fixed["query"].as_str().expect("fixed-store query");
        let relevant = prompt::build_block(&store, &id, &older, false, now, Some(query), 4_200)
            .expect("relevant block");
        assert!(
            !relevant.contains("robotics engineer"),
            "unrelated fact leaked into {name}'s query block"
        );
        assert!(block.contains("His name is Arman"));
        assert!(block.contains("robotics engineer"));
        if name == "kira" {
            assert!(block.contains(
                fixture["prompt_blocks"]["characters"]["kira"]["full_header"]
                    .as_str()
                    .expect("Kira header")
            ));
            assert!(block.contains("Earlier topics he raised"));
            assert!(relevant.starts_with(
                fixture["prompt_blocks"]["characters"]["kira"]["relevant_header"]
                    .as_str()
                    .expect("Kira relevant header")
            ));
        } else {
            let prefix = fixture["prompt_blocks"]["characters"][name]["header_prefix"]
                .as_str()
                .expect("character header");
            assert!(block.starts_with(prefix), "header for {name}");
            assert!(relevant.starts_with(prefix), "relevant header for {name}");
            assert!(
                !block.contains("Earlier topics he raised"),
                "legacy chat digest leaked into {name}"
            );
            assert!(
                !relevant.contains("Earlier topics he raised"),
                "legacy chat digest leaked into {name}'s query block"
            );
        }
        for budget in fixture["prompt_blocks"]["budgets"]
            .as_array()
            .expect("budgets")
        {
            let limit = budget.as_u64().expect("budget") as usize;
            let bounded = prompt::build_block(&store, &id, &older, false, now, None, limit)
                .expect("bounded block");
            assert!(bounded.chars().count() <= limit, "{name} exceeded {limit}");
            let budget_key = limit.to_string();
            let expected_sections = fixture["prompt_blocks"]["expected_sections"][name]
                [budget_key.as_str()]
            .as_array()
            .expect("expected sections");
            if limit == 300 {
                let header = fixture["prompt_blocks"]["characters"][name]["full_header"]
                    .as_str()
                    .expect("full header");
                assert_eq!(bounded, header, "header-only budget for {name}");
            } else {
                for section in expected_sections {
                    assert!(
                        bounded.contains(section.as_str().expect("section")),
                        "missing {name} section at {limit}"
                    );
                }
            }
        }
        let tiny =
            prompt::build_block(&store, &id, &older, false, now, None, 1).expect("tiny block");
        assert!(tiny.is_empty());
        drop(store);
        let _ = fs::remove_dir_all(root);
    }
}

#[test]
fn summary_and_maintain_fixture_preserve_text_and_source_ids() {
    let fixture: serde_json::Value = serde_json::from_str(FIXTURE).expect("fixture JSON");
    let rows = history_from_fixture(&fixture["summaries"]["messages"]);
    assert_eq!(
        prompt::summarize(&rows),
        fixture["summaries"]["expected"]
            .as_str()
            .expect("summary expectation")
    );

    let maintain = &fixture["summaries"]["maintain"];
    let total = maintain["total_rows"].as_u64().expect("total rows") as usize;
    let window = maintain["window"].as_u64().expect("window") as usize;
    let root = root("maintain");
    let kira = character("kira");
    let store = MemoryStore::open(&root, &kira).expect("open store");
    let history = (0..total)
        .map(|index| HistoryMessage {
            id: format!("message-{index}"),
            role: "user".to_owned(),
            content: format!(
                "The user discussed a distinct subject number {index} and its practical details."
            ),
            state_labels: Vec::new(),
        })
        .collect::<Vec<_>>();
    assert!(lifecycle::needs_summary(&store, &kira, history.len(), window).expect("summary due"));
    assert!(lifecycle::maintain(
        &store,
        &kira,
        &history,
        window,
        fixture["lifecycle"]["now"].as_i64().expect("now")
    )
    .expect("maintain"));
    let summaries = store.list_summaries(&kira, 10).expect("summaries");
    assert_eq!(
        summaries.len(),
        maintain["expected_summary_count"].as_u64().expect("count") as usize
    );
    let expected_cursor = maintain["expected_cursor"]
        .as_u64()
        .expect("cursor")
        .to_string();
    assert_eq!(
        store
            .get_meta(&kira, "summarized")
            .expect("cursor")
            .as_deref(),
        Some(expected_cursor.as_str())
    );
    let ids: Vec<String> = serde_json::from_str(&summaries[0].source_ids).expect("source ids");
    assert_eq!(
        ids.len(),
        maintain["expected_source_ids"]
            .as_u64()
            .expect("source count") as usize
    );
    assert_eq!(ids[0], "message-0");
    assert_eq!(ids[ids.len() - 1], format!("message-{}", ids.len() - 1));
    drop(store);
    let _ = fs::remove_dir_all(root);
}

#[test]
fn lifecycle_archive_restore_and_editable_ids_are_stable() {
    let fixture: serde_json::Value = serde_json::from_str(FIXTURE).expect("fixture JSON");
    let lifecycle_fixture = &fixture["lifecycle"];
    let now = lifecycle_fixture["now"].as_i64().expect("now");
    let ttl = &lifecycle_fixture["legacy_ttl_days"];
    for (kind, key) in [("event", "event"), ("promise", "promise"), ("joke", "joke")] {
        let days = ttl[key].as_i64().expect("legacy TTL days");
        assert_eq!(
            extract::moment_ttl_seconds(kind),
            Some(days * 86_400),
            "TTL for {kind}"
        );
    }
    let root = root("lifecycle");
    let kira = character("kira");
    let store = MemoryStore::open(&root, &kira).expect("open store");
    let expired = store
        .create_fact(
            &kira,
            &draft(
                "event",
                "Expired exam",
                "Expired exam",
                "active",
                "event",
                Some(
                    lifecycle_fixture["expired_fact"]["valid_to"]
                        .as_i64()
                        .expect("expiry"),
                ),
            ),
            now - 100,
        )
        .expect("expired fact");
    let old_updated = lifecycle_fixture["superseded_fact"]["updated_at"]
        .as_i64()
        .expect("updated_at");
    let old_superseded = store
        .create_fact(
            &kira,
            &draft(
                "note",
                "Old preference",
                "Old preference",
                "superseded",
                "permanent",
                None,
            ),
            old_updated,
        )
        .expect("old superseded");
    let report = lifecycle::archive_expired(&store, &kira, now).expect("archive sweep");
    assert_eq!(report.archived_expired, 1);
    assert_eq!(report.archived_superseded, 1);
    let archived = store.list_facts(&kira, true, 100).expect("all facts");
    assert!(archived
        .iter()
        .any(|fact| fact.id == expired.id && fact.tier == "archive"));
    assert!(archived
        .iter()
        .any(|fact| fact.id == old_superseded.id && fact.tier == "archive"));
    let restored = lifecycle::restore_fact(&store, &kira, &expired.id, now).expect("restore fact");
    assert_eq!(restored.id, expired.id);
    assert_eq!(restored.valid_to, None);

    let editable = lifecycle::list_items(&store, &kira, true, 100, now).expect("editable list");
    let item = editable
        .iter()
        .find(|item| item.id == restored.id.as_str())
        .expect("stable fact id");
    assert_eq!(item.group, "moment");
    assert!(
        lifecycle::update_item(&store, &kira, &item.id, "Updated exam memory", now + 1)
            .expect("edit")
    );
    let after = lifecycle::list_items(&store, &kira, true, 100, now + 1).expect("edited list");
    assert!(after
        .iter()
        .any(|item| item.id == restored.id.as_str() && item.text == "Updated exam memory"));

    for legacy in fixture["editable_ids"]["legacy_persona_ids"]
        .as_array()
        .expect("legacy IDs")
    {
        assert_eq!(legacy["id"].as_str().expect("id").len(), 8);
        assert!(legacy["algorithm"]
            .as_str()
            .expect("algorithm")
            .contains("sha1"));
    }
    assert_eq!(
        fixture["editable_ids"]["legacy_evidence_id"]["example"]
            .as_str()
            .expect("ev id"),
        "ev:7376e5af93e1"
    );
    drop(store);
    let _ = fs::remove_dir_all(root);
}
