//! Desktop app alias memory regression tests.
use super::*;
use kira_app::memory_emotion::MemoryEmotionServices;
use kira_core::kernel::SystemClock;
use kira_emotional_engine::CharacterProfile;
use std::collections::BTreeMap;
use std::sync::Arc;

#[test]
fn alias_notes_are_normalized_exact_and_misses_are_narrow() {
    let note = format!("{DESKTOP_APP_ALIAS_NOTE_PREFIX}پينت => Paint");
    let (alias, canonical) =
        parse_desktop_app_alias_note(&note).expect("valid persisted alias note");
    assert_eq!(normalize_desktop_app_alias(alias), "پینت");
    assert_eq!(canonical, "Paint");
    assert!(parse_desktop_app_alias_note("ordinary note").is_none());
    assert!(!valid_desktop_app_alias("اون برنامه"));
    assert!(valid_desktop_app_alias("اون برنامه نقاشی رو باز کن"));
    assert!(!valid_desktop_app_alias(r"C:\Windows\System32\mspaint.exe"));
    assert!(is_desktop_app_resolution_miss(
        "AppNotAllowed: no trusted installed application matched that name"
    ));
    assert!(!is_desktop_app_resolution_miss("the owner did not approve this action"));
    assert!(!is_desktop_app_resolution_miss("ambiguous target (2 matches)"));
    assert_eq!(canonical_desktop_app_name("mspaint.exe").as_deref(), Some("Paint"));
}

#[test]
fn alias_learning_requires_a_later_fresh_process_or_window_identity_match() {
    let launch = ToolExchange {
        call: ToolCall {
            id: "launch".to_owned(),
            name: "desktop_open_app".to_owned(),
            arguments: serde_json::json!({"app": "Paint"}),
        },
        result: "launched Paint".to_owned(),
        is_error: false,
    };
    let process_proof = ToolExchange {
        call: ToolCall {
            id: "verify-process".to_owned(),
            name: "desktop_processes".to_owned(),
            arguments: serde_json::json!({}),
        },
        result: "processes: target_id|pid|name\nprocess#4-1|1234|mspaint.exe".to_owned(),
        is_error: false,
    };
    assert_eq!(
        successful_desktop_app_target(&[launch.clone(), process_proof.clone()]),
        Some("Paint")
    );

    let window_proof = ToolExchange {
        call: ToolCall {
            id: "verify-window".to_owned(),
            name: "desktop_windows".to_owned(),
            arguments: serde_json::json!({}),
        },
        result: "windows: target_id|pid|visible|title\nwindow#5-1|1234|true|Untitled - Paint".to_owned(),
        is_error: false,
    };
    assert_eq!(
        successful_desktop_app_target(&[launch.clone(), window_proof]),
        Some("Paint")
    );

    let no_proof = ToolExchange {
        call: ToolCall {
            id: "verify".to_owned(),
            name: "desktop_processes".to_owned(),
            arguments: serde_json::json!({}),
        },
        result: "processes: target_id|pid|name\nprocess#4-1|1234|notepad.exe".to_owned(),
        is_error: false,
    };
    assert_eq!(successful_desktop_app_target(&[launch.clone(), no_proof]), None);

    let before_launch = ToolExchange {
        call: ToolCall {
            id: "old-observation".to_owned(),
            name: "desktop_processes".to_owned(),
            arguments: serde_json::json!({}),
        },
        result: "processes: target_id|pid|name\nprocess#3-1|1234|mspaint.exe".to_owned(),
        is_error: false,
    };
    assert_eq!(successful_desktop_app_target(&[before_launch, launch.clone()]), None);

    let mut duplicate_launches = vec![launch.clone(), process_proof, launch];
    assert_eq!(successful_desktop_app_target(&duplicate_launches), None);
    duplicate_launches.clear();
}

#[test]
fn learned_app_alias_is_persisted_in_the_existing_character_memory() {
    let directory = tempfile::tempdir().expect("memory test directory");
    let profile = CharacterProfile {
        id: CharacterId::new("kira").expect("AOne character id"),
        display_name: "AOne".to_owned(),
        identity_version: 1,
        baseline_traits: BTreeMap::new(),
    };
    let ren_profile = CharacterProfile {
        id: CharacterId::new("ren").expect("Ren character id"),
        display_name: "Ren".to_owned(),
        identity_version: 1,
        baseline_traits: BTreeMap::new(),
    };
    let emotion_directory = directory.path().join("emotion");
    let checkpoint_store = Arc::new(
        crate::emotion_sqlite_store::EmotionSqliteCheckpointStore::new(
            emotion_directory.clone(),
        ),
    );
    let services = MemoryEmotionServices::new(
        checkpoint_store,
        emotion_directory,
        directory.path().join("memory"),
        vec![profile, ren_profile],
        Arc::new(SystemClock),
    )
    .expect("memory services");
    let (builder, _emotion, memory) =
        services.register_into(kira_app::RuntimeBuilder::new());
    let mut runtime = builder.build().expect("memory runtime");
    runtime.start().expect("start memory runtime");

    let character = CharacterId::new("kira").expect("AOne character id");
    let note = format!("{DESKTOP_APP_ALIAS_NOTE_PREFIX}پینت => Paint");
    memory.add_note(&character, &note, None).expect("persist alias");
    let recalled = memory
        .retrieve(&character, "پینت", 16)
        .expect("retrieve learned alias");
    assert!(
        recalled.iter().any(|fact| {
            fact.predicate == "note"
                && fact.status == "active"
                && parse_desktop_app_alias_note(&fact.value)
                    .is_some_and(|(alias, app)| alias == "پینت" && app == "Paint")
        }),
        "the learned alias must be available to the next Fast Path turn"
    );

    // The same natural-language alias may have a different meaning for another character.
    // Retrieval must remain scoped to the active character, never leak aliases across profiles.
    let ren = CharacterId::new("ren").expect("Ren character id");
    let ren_note = format!("{DESKTOP_APP_ALIAS_NOTE_PREFIX}پینت => RenPaint");
    memory.add_note(&ren, &ren_note, None).expect("persist Ren alias");
    let kira_facts = memory.retrieve(&character, "پینت", 16).expect("AOne alias lookup");
    let ren_facts = memory.retrieve(&ren, "پینت", 16).expect("Ren alias lookup");
    assert!(kira_facts.iter().any(|fact| parse_desktop_app_alias_note(&fact.value)
        .is_some_and(|(alias, app)| alias == "پینت" && app == "Paint")));
    assert!(ren_facts.iter().any(|fact| parse_desktop_app_alias_note(&fact.value)
        .is_some_and(|(alias, app)| alias == "پینت" && app == "RenPaint")));
    assert!(!kira_facts.iter().any(|fact| parse_desktop_app_alias_note(&fact.value)
        .is_some_and(|(_, app)| app == "RenPaint")));
    assert!(!ren_facts.iter().any(|fact| parse_desktop_app_alias_note(&fact.value)
        .is_some_and(|(_, app)| app == "Paint")));

    runtime.shutdown();
}
