use kira_harness_core::durable::{Effects, ImportOutcome, Scope, CHECKPOINT_LIMIT};
use kira_harness_core::store::{RunStore, StoreError};
use rusqlite::Connection;
use std::path::PathBuf;
use std::sync::Arc;

fn tmp(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("kira_durable_{}_{}", std::process::id(), name));
    let _ = std::fs::remove_file(&d);
    d
}

fn scope() -> Scope {
    Scope {
        session: "s".into(),
        conversation: "c".into(),
        profile: "chat".into(),
        policy_version: "p1".into(),
        turns_left: 3,
        remaining_ms: 9_000,
    }
}

fn live_run(store: &RunStore, id: &str) -> u64 {
    store.create(id, "kira", 1).unwrap();
    let r = store.apply(id, "admitted", 0, 2).unwrap();
    let r = store.apply(id, "context_ready", r.sequence, 3).unwrap();
    store
        .apply(id, "model_turn", r.sequence, 4)
        .unwrap()
        .sequence
}

#[test]
fn v3_database_upgrades_in_place_without_touching_existing_rows() {
    let path = tmp("v3");
    {
        let c = Connection::open(&path).unwrap();
        c.execute_batch(
            "CREATE TABLE runs (run_id TEXT PRIMARY KEY, character TEXT NOT NULL, status TEXT NOT NULL, sequence INTEGER NOT NULL, updated_at INTEGER NOT NULL);
             CREATE TABLE pending (run_id TEXT PRIMARY KEY REFERENCES runs(run_id), payload TEXT NOT NULL);
             CREATE TABLE steps (run_id TEXT NOT NULL, step_id TEXT NOT NULL, status TEXT NOT NULL, updated_at INTEGER NOT NULL, PRIMARY KEY (run_id, step_id));
             CREATE TABLE leases (resource TEXT PRIMARY KEY, run_id TEXT NOT NULL, expires_at INTEGER NOT NULL);
             CREATE TABLE idempotency (key TEXT PRIMARY KEY, run_id TEXT NOT NULL, result TEXT);
             CREATE TABLE docs (name TEXT PRIMARY KEY, body TEXT NOT NULL, updated_at INTEGER NOT NULL);
             INSERT INTO runs VALUES ('old','ren','completed',9,5);
             INSERT INTO docs VALUES ('tasks','{\"a\":1}',5);
             PRAGMA user_version = 3;",
        )
        .unwrap();
    }
    let store = RunStore::open(&path).unwrap();
    assert_eq!(store.get("old").unwrap().status, "completed");
    assert_eq!(
        store.get_doc("tasks").unwrap().as_deref(),
        Some("{\"a\":1}")
    );
    let v: i64 = Connection::open(&path)
        .unwrap()
        .query_row("PRAGMA user_version", [], |r| r.get(0))
        .unwrap();
    assert_eq!(v, 4);
    drop(store);
    assert!(RunStore::open(&path).is_ok(), "reopening is idempotent");
}

#[test]
fn a_newer_schema_is_refused_not_guessed() {
    let path = tmp("future");
    drop(RunStore::open(&path).unwrap());
    Connection::open(&path)
        .unwrap()
        .pragma_update(None, "user_version", 99)
        .unwrap();
    assert!(matches!(RunStore::open(&path), Err(StoreError::Db(_))));
}

#[test]
fn transition_and_related_records_commit_together_or_not_at_all() {
    let store = RunStore::in_memory().unwrap();
    let seq = live_run(&store, "r1");
    let fx = Effects {
        step: Some(("0001", "needs_confirm")),
        pending: Some("ticket"),
        checkpoint: Some(("approval", "{}")),
        scope: Some(&scope()),
        ..Default::default()
    };
    // an illegal transition must leave every side record untouched
    assert!(matches!(
        store.transact("r1", "completed", seq, 5, &fx),
        Err(StoreError::Illegal(_))
    ));
    assert!(store.steps("r1").unwrap().is_empty());
    assert!(store.pending_all().unwrap().is_empty());
    assert_eq!(store.checkpoint("r1", "approval").unwrap(), None);
    assert_eq!(store.scope("r1").unwrap(), None);
    // a stale sequence is refused the same way
    assert!(store
        .transact("r1", "action_pending", seq + 7, 5, &fx)
        .is_err());
    assert!(store.pending_all().unwrap().is_empty());
    // the legal transition lands everything
    let r = store.transact("r1", "action_pending", seq, 5, &fx).unwrap();
    assert_eq!(r.sequence, seq + 1);
    assert_eq!(
        store.steps("r1").unwrap(),
        [("0001".to_string(), "needs_confirm".to_string())]
    );
    assert_eq!(store.pending_all().unwrap().len(), 1);
    assert_eq!(
        store.checkpoint("r1", "approval").unwrap().as_deref(),
        Some("{}")
    );
    assert_eq!(store.scope("r1").unwrap(), Some(scope()));
}

#[test]
fn terminal_transition_drops_the_pending_approval_in_the_same_transaction() {
    let store = RunStore::in_memory().unwrap();
    let seq = live_run(&store, "r1");
    store.save_pending("r1", "x").unwrap();
    store
        .transact("r1", "cancelled", seq, 9, &Effects::default())
        .unwrap();
    assert!(store.pending_all().unwrap().is_empty());
}

#[test]
fn checkpoints_are_bounded_and_oversized_ones_change_nothing() {
    let store = RunStore::in_memory().unwrap();
    let seq = live_run(&store, "r1");
    let big = "x".repeat(CHECKPOINT_LIMIT + 1);
    let fx = Effects {
        checkpoint: Some(("b", &big)),
        ..Default::default()
    };
    assert!(matches!(
        store.transact("r1", "finalizing", seq, 5, &fx),
        Err(StoreError::TooLarge(_))
    ));
    assert_eq!(store.get("r1").unwrap().sequence, seq);
}

#[test]
fn legacy_json_import_is_idempotent_preserves_the_copy_and_records_failures() {
    let store = RunStore::in_memory().unwrap();
    assert_eq!(
        store.import_document("tasks", "{\"v\":1}", 10).unwrap(),
        ImportOutcome::Imported
    );
    assert_eq!(
        store.import_document("tasks", "{\"v\":1}", 11).unwrap(),
        ImportOutcome::AlreadyImported
    );
    assert_eq!(
        store.import_document("tasks", "{\"v\":2}", 12).unwrap(),
        ImportOutcome::SourceChanged
    );
    assert_eq!(
        store.get_doc("tasks").unwrap().as_deref(),
        Some("{\"v\":1}"),
        "imported copy is never overwritten"
    );
    assert_eq!(
        store.import_document("broken", "{not json", 13).unwrap(),
        ImportOutcome::Rejected
    );
    assert_eq!(store.get_doc("broken").unwrap(), None);
    assert_eq!(
        store
            .import_document("broken", "{\"ok\":true}", 14)
            .unwrap(),
        ImportOutcome::Imported
    );
}

#[test]
fn a_verified_backup_restores_every_record() {
    let (src, dst) = (tmp("src"), tmp("bak"));
    let store = RunStore::open(&src).unwrap();
    let seq = live_run(&store, "r1");
    store
        .transact(
            "r1",
            "action_pending",
            seq,
            5,
            &Effects {
                pending: Some("t"),
                scope: Some(&scope()),
                ..Default::default()
            },
        )
        .unwrap();
    store.backup_to(&dst).unwrap();
    assert!(
        matches!(store.backup_to(&dst), Err(StoreError::Exists(_))),
        "never overwrites an existing backup"
    );
    drop(store);
    let restored = RunStore::open(&dst).unwrap();
    assert_eq!(
        restored.get("r1").unwrap().status,
        "action_pending"
            .to_string()
            .replace("action_pending", "recovery_required")
    );
    assert_eq!(restored.scope("r1").unwrap(), Some(scope()));
}

#[test]
fn concurrent_claims_have_exactly_one_winner() {
    let path = tmp("claims");
    let store = Arc::new(RunStore::open(&path).unwrap());
    store.create("r1", "kira", 1).unwrap();
    let winners: usize = (0..8)
        .map(|_| {
            let s = store.clone();
            std::thread::spawn(move || s.claim_idempotent("effect-1", "r1").unwrap())
        })
        .collect::<Vec<_>>()
        .into_iter()
        .map(|h| usize::from(h.join().unwrap()))
        .sum();
    assert_eq!(winners, 1);
}

#[test]
fn a_crash_between_boundaries_leaves_unknown_outcomes_for_the_owner() {
    let path = tmp("crash");
    {
        let store = RunStore::open(&path).unwrap();
        let seq = live_run(&store, "mid");
        store
            .transact(
                "mid",
                "action_pending",
                seq,
                5,
                &Effects {
                    scope: Some(&scope()),
                    ..Default::default()
                },
            )
            .unwrap();
        // process dies here: no terminal state, no pending approval
    }
    let reopened = RunStore::open(&path).unwrap();
    assert_eq!(reopened.get("mid").unwrap().status, "recovery_required");
    assert_eq!(
        reopened.scope("mid").unwrap().map(|s| s.turns_left),
        Some(3),
        "budget survives the restart"
    );
}
