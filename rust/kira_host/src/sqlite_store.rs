//! SQLite chat history adapter, byte-compatible with the legacy Python schema (version 2).
//! Compatible legacy/version-1 schemas are upgraded transactionally without deleting rows or
//! unknown columns. Unknown layouts and newer schemas fail closed; legacy and current database
//! files are never silently merged.
use crate::chat::ChatStore;
use kira_chat::context::Message;
use rusqlite::{params, Connection, OptionalExtension};
use serde_json::{json, Value};
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard};

pub const SCHEMA_VERSION: i64 = 2;

pub struct SqliteChatStore {
    con: Mutex<Connection>,
}

/// One committed row from the character-wide Chat history stream.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ChatHistoryRow {
    pub id: u64,
    pub role: String,
    pub content: String,
    pub timestamp: i64,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct TranscriptExport {
    pub transcript: String,
    pub exported_messages: usize,
    pub total_messages: usize,
    pub truncated: bool,
}

fn e(err: rusqlite::Error) -> String {
    err.to_string()
}

/// Expose only the small, UI-relevant subset of a message's stored metadata. The UI needs the
/// turn id to offer edit/regenerate actions; other keys stay private to the store.
fn public_metadata(raw: Option<String>) -> Value {
    let parsed: Value = raw
        .and_then(|text| serde_json::from_str(&text).ok())
        .unwrap_or(Value::Null);
    let mut out = serde_json::Map::new();
    if let Some(object) = parsed.as_object() {
        for key in ["turn_id", "request_id", "kind", "attachment_count", "has_attachments"] {
            if let Some(value) = object.get(key) {
                out.insert(key.to_owned(), value.clone());
            }
        }
    }
    Value::Object(out)
}

mod schema;
mod conversations;
mod messages;
#[allow(unused_imports)]
use schema::*;


/// Upper bound for one message page; larger or wrapped limits would read whole transcripts (BUG-056).
pub const MAX_MESSAGE_PAGE: usize = 2000;

impl SqliteChatStore {
    /// Resolve the existing transcript database without hiding user history behind a new file.
    /// Prefer the legacy Python-compatible name when both stores exist; retain chat.db as the
    /// fallback for installations created by the earlier Tauri host. If both exist, legacy wins
    /// and chat.db is left untouched; the files are never silently merged or deleted.
    pub fn preferred_path(data_dir: &Path) -> PathBuf {
        let legacy = data_dir.join("kira_memory.sqlite3");
        if legacy.is_file() {
            return legacy;
        }
        let tauri = data_dir.join("chat.db");
        if tauri.is_file() {
            return tauri;
        }
        legacy
    }

    /// True when both historical transcript databases exist and the legacy file will win.
    pub fn has_dual_database_conflict(data_dir: &Path) -> bool {
        data_dir.join("kira_memory.sqlite3").is_file() && data_dir.join("chat.db").is_file()
    }

    pub fn open(path: &Path) -> Result<Self, String> {
        let existed = path.exists();
        let con = Connection::open(path).map_err(e)?;
        con.busy_timeout(std::time::Duration::from_secs(5))
            .map_err(e)?;
        let version: i64 = con
            .query_row("PRAGMA user_version", [], |r| r.get(0))
            .map_err(e)?;
        if version > SCHEMA_VERSION {
            return Err(format!("unsupported chat schema version {version}"));
        }
        let tables: i64 = con
            .query_row(
                "SELECT count(*) FROM sqlite_master WHERE type='table' AND name NOT LIKE 'sqlite_%'",
                [],
                |r| r.get(0),
            )
            .map_err(e)?;
        if version == 1 || (version == 0 && existed && tables > 0) {
            migrate_chat_schema(&con)?;
        } else if version == 0 {
            let tx = con.unchecked_transaction().map_err(e)?;
            for sql in DDL {
                tx.execute(sql, []).map_err(e)?;
            }
            for (v, d) in [
                (1, "conversation ids, message metadata and stream status"),
                (2, "idempotent durable pending-message replay receipts"),
            ] {
                tx.execute("INSERT OR IGNORE INTO persistence_schema(version, applied_at, description) VALUES (?, datetime('now'), ?)", params![v, d]).map_err(e)?;
            }
            tx.execute(&format!("PRAGMA user_version = {SCHEMA_VERSION}"), [])
                .map_err(e)?;
            tx.commit().map_err(e)?;
        }
        Ok(Self {
            con: Mutex::new(con),
        })
    }

    fn con(&self) -> MutexGuard<'_, Connection> {
        self.con.lock().unwrap_or_else(|p| p.into_inner())
    }

}



#[cfg(test)]
mod path_selection_tests {
    use super::SqliteChatStore;
    use crate::chat::ChatStore;
    use std::fs;
    use std::time::{SystemTime, UNIX_EPOCH};

    #[test]
    fn recent_history_uses_latest_compaction_checkpoint_but_transcript_keeps_original_rows() {
        use serde_json::json;

        let nonce = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
        let root = std::env::temp_dir().join(format!("kira-chat-compact-{}-{nonce}", std::process::id()));
        fs::create_dir_all(&root).unwrap();
        let path = root.join("chat.db");
        let store = SqliteChatStore::open(&path).unwrap();
        store.create_conversation("kira", "conv-compact", "", &json!({})).unwrap();
        store.append_turn("kira", "conv-compact", "user", "old question", "turn-1").unwrap();
        store.append_turn("kira", "conv-compact", "assistant", "old answer", "turn-1").unwrap();
        store.append_compaction("kira", "conv-compact", "Goals: continue the project.", 1200, 80).unwrap();
        store.append_turn("kira", "conv-compact", "user", "new question", "turn-2").unwrap();
        store.append_turn("kira", "conv-compact", "assistant", "new answer", "turn-2").unwrap();

        let effective = store.recent("kira", "conv-compact", 50).unwrap();
        assert_eq!(effective.len(), 3);
        assert_eq!(effective[0].role, "assistant");
        assert_eq!(effective[0].content, "Goals: continue the project.");
        assert_eq!(effective[1].content, "new question");
        assert_eq!(effective[2].content, "new answer");

        let transcript = store.messages("kira", "conv-compact", 50, 0).unwrap();
        assert_eq!(transcript.len(), 5);
        assert!(transcript[2]["content"].as_str().unwrap().starts_with("[KIRA_SESSION_COMPACTED "));

        drop(store);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn replace_turn_rewinds_and_appends_atomically_and_preserves_regenerate_text() {
        use serde_json::json;

        let nonce = SystemTime::now().duration_since(UNIX_EPOCH).expect("system clock").as_nanos();
        let root = std::env::temp_dir().join(format!("kira-chat-replace-{}-{nonce}", std::process::id()));
        fs::create_dir_all(&root).expect("temporary data directory");
        let path = root.join("chat.db");
        let store = SqliteChatStore::open(&path).expect("open test database");
        store.create_conversation("kira", "conv-1", "", &json!({})).unwrap();
        store.append_turn("kira", "conv-1", "user", "original prompt", "turn-1").unwrap();
        store.append_turn("kira", "conv-1", "assistant", "original answer", "turn-1").unwrap();
        store.append_turn("kira", "conv-1", "user", "later prompt", "turn-2").unwrap();

        let (edited, _) = store.replace_turn("kira", "conv-1", "turn-1", "edited prompt", "turn-3", false).unwrap();
        assert_eq!(edited, "edited prompt");
        let messages = store.messages("kira", "conv-1", 20, 0).unwrap();
        assert_eq!(messages.len(), 1);
        assert_eq!(messages[0]["role"], "user");
        assert_eq!(messages[0]["content"], "edited prompt");

        // Regenerate with empty text reuses the original user content.
        store.append_turn("kira", "conv-1", "assistant", "generated answer", "turn-3").unwrap();
        let (regenerated, _) = store.replace_turn("kira", "conv-1", "turn-3", "", "turn-4", false).unwrap();
        assert_eq!(regenerated, "edited prompt");

        // The ids a rewind would delete are reported so Memory can be invalidated.
        let doomed = store.rewind_message_ids("kira", "conv-1", "turn-4").unwrap();
        assert_eq!(doomed.len(), 1);
        assert!(store.rewind_message_ids("kira", "conv-1", "missing").is_err());

        // A missing turn fails before deletion; the previous transcript is unchanged.
        assert!(store.replace_turn("kira", "conv-1", "missing", "must not replace", "turn-5", false).is_err());
        let after = store.messages("kira", "conv-1", 20, 0).unwrap();
        assert_eq!(after.len(), 1);
        assert_eq!(after[0]["content"], "edited prompt");

        // An empty-text turn with no attachments cannot be replaced; the transaction
        // must roll back without deleting that turn or later messages.
        store.append_turn("kira", "conv-1", "user", "", "image-only-turn").unwrap();
        store.append_turn("kira", "conv-1", "assistant", "image answer", "image-only-turn").unwrap();
        assert!(store.replace_turn("kira", "conv-1", "image-only-turn", "", "turn-6", false).is_err());
        let unchanged = store.messages("kira", "conv-1", 20, 0).unwrap();
        assert_eq!(unchanged.len(), 3);
        assert_eq!(unchanged[1]["content"], "");
        assert_eq!(unchanged[2]["content"], "image answer");

        drop(store);
        fs::remove_dir_all(root).expect("remove temporary data directory");
    }

    #[test]
    fn messages_expose_turn_id_metadata_for_ui_edit_actions() {
        use serde_json::json;

        let nonce = SystemTime::now().duration_since(UNIX_EPOCH).expect("system clock").as_nanos();
        let root = std::env::temp_dir().join(format!("kira-chat-meta-{}-{nonce}", std::process::id()));
        fs::create_dir_all(&root).expect("temporary data directory");
        let store = SqliteChatStore::open(&root.join("chat.db")).expect("open test database");
        store.create_conversation("kira", "conv-meta", "", &json!({})).unwrap();
        store.append_turn("kira", "conv-meta", "user", "hello", "turn-1").unwrap();
        store.append_turn("kira", "conv-meta", "assistant", "hi", "turn-1").unwrap();
        store.append("kira", "conv-meta", "assistant", "no turn").unwrap();

        let page = store.messages("kira", "conv-meta", 20, 0).unwrap();
        assert_eq!(page[0]["metadata"]["turn_id"], "turn-1");
        assert_eq!(page[1]["metadata"]["turn_id"], "turn-1");
        assert!(page[2]["metadata"].get("turn_id").is_none());

        let cursor = page[2]["id"].as_i64().unwrap();
        let older = store.messages_before("kira", "conv-meta", 20, cursor).unwrap();
        assert_eq!(older[0]["metadata"]["turn_id"], "turn-1");

        drop(store);
        fs::remove_dir_all(root).expect("remove temporary data directory");
    }

    #[test]
    fn conversation_and_turn_mutations_are_character_scoped() {
        use serde_json::json;

        let nonce = SystemTime::now().duration_since(UNIX_EPOCH).expect("system clock").as_nanos();
        let root = std::env::temp_dir().join(format!("kira-chat-scope-{}-{nonce}", std::process::id()));
        fs::create_dir_all(&root).expect("temporary data directory");
        let path = root.join("chat.db");
        let store = SqliteChatStore::open(&path).expect("open test database");
        store.create_conversation("kira", "kira-conv", "", &json!({})).unwrap();
        store.create_conversation("ren", "ren-conv", "", &json!({})).unwrap();
        store.append_turn("kira", "kira-conv", "user", "private Kira message", "turn-1").unwrap();
        store.append_turn("ren", "ren-conv", "user", "private Ren message", "turn-1").unwrap();

        assert!(store.messages("ren", "kira-conv", 20, 0).is_err());
        assert!(store.replace_turn("ren", "kira-conv", "turn-1", "cross-scope", "turn-2", false).is_err());
        assert_eq!(store.messages("kira", "kira-conv", 20, 0).unwrap()[0]["content"], "private Kira message");
        assert_eq!(store.messages("ren", "ren-conv", 20, 0).unwrap()[0]["content"], "private Ren message");

        drop(store);
        fs::remove_dir_all(root).expect("remove temporary data directory");
    }

    #[test]
    fn messages_before_cursor_pages_older_history_without_overlap() {
        use serde_json::json;

        let nonce = SystemTime::now().duration_since(UNIX_EPOCH).expect("system clock").as_nanos();
        let root = std::env::temp_dir().join(format!("kira-chat-cursor-{}-{nonce}", std::process::id()));
        fs::create_dir_all(&root).expect("temporary data directory");
        let store = SqliteChatStore::open(&root.join("chat.db")).expect("open test database");
        store.create_conversation("kira", "conv-1", "", &json!({})).unwrap();
        for index in 1..=5 {
            store.append_turn("kira", "conv-1", "user", &format!("message-{index}"), &format!("turn-{index}")).unwrap();
        }
        let newest = store.messages("kira", "conv-1", 2, 0).unwrap();
        assert_eq!(newest[0]["content"], "message-4");
        assert_eq!(newest[1]["content"], "message-5");
        let cursor = newest[0]["id"].as_i64().unwrap();
        let older = store.messages_before("kira", "conv-1", 2, cursor).unwrap();
        assert_eq!(older[0]["content"], "message-2");
        assert_eq!(older[1]["content"], "message-3");
        let older_cursor = older[0]["id"].as_i64().unwrap();
        let oldest = store.messages_before("kira", "conv-1", 2, older_cursor).unwrap();
        assert_eq!(oldest.len(), 1);
        assert_eq!(oldest[0]["content"], "message-1");
        assert!(store.messages_before("ren", "conv-1", 2, cursor).is_err());
        drop(store);
        fs::remove_dir_all(root).expect("remove temporary data directory");
    }


    #[test]
    fn migrates_legacy_python_messages_transactionally_and_idempotently() {
        use rusqlite::Connection;

        let nonce = SystemTime::now().duration_since(UNIX_EPOCH).expect("system clock").as_nanos();
        let root = std::env::temp_dir().join(format!("kira-chat-legacy-{}-{nonce}", std::process::id()));
        fs::create_dir_all(&root).expect("temporary data directory");
        let path = root.join("kira_memory.sqlite3");
        {
            let legacy = Connection::open(&path).expect("legacy database");
            legacy.execute_batch(
                "CREATE TABLE messages (
                    id INTEGER PRIMARY KEY AUTOINCREMENT,
                    role TEXT NOT NULL,
                    content TEXT NOT NULL,
                    timestamp TEXT,
                    character TEXT
                );
                INSERT INTO messages(role, content, timestamp, character)
                VALUES ('user', 'legacy Ren transcript', '2026-12-12T10:00:00Z', 'ren');
                PRAGMA user_version=0;"
            ).expect("create legacy Python schema");
        }

        let store = SqliteChatStore::open(&path).expect("migrate compatible legacy database");
        drop(store);
        {
            let migrated = Connection::open(&path).expect("reopen migrated database");
            let version: i64 = migrated.query_row("PRAGMA user_version", [], |row| row.get(0)).unwrap();
            let (character, conversation, content, created_at): (String, String, String, String) =
                migrated.query_row(
                    "SELECT character_id, conversation_id, content, created_at FROM messages",
                    [],
                    |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
                ).expect("read migrated message");
            assert_eq!(version, 2);
            assert_eq!(character, "ren");
            assert_eq!(conversation, "legacy-import-ren");
            assert_eq!(content, "legacy Ren transcript");
            assert_eq!(created_at, "2026-12-12T10:00:00Z");
            let conversations: i64 = migrated.query_row("SELECT count(*) FROM conversations", [], |row| row.get(0)).unwrap();
            assert_eq!(conversations, 1);
        }

        let reopened = SqliteChatStore::open(&path).expect("reopen migrated database idempotently");
        drop(reopened);
        let migrated = Connection::open(&path).expect("inspect idempotent migration");
        let messages: i64 = migrated.query_row("SELECT count(*) FROM messages", [], |row| row.get(0)).unwrap();
        let conversations: i64 = migrated.query_row("SELECT count(*) FROM conversations", [], |row| row.get(0)).unwrap();
        assert_eq!((messages, conversations), (1, 1));
        drop(migrated);
        fs::remove_dir_all(root).expect("remove temporary data directory");
    }

    #[test]
    fn upgrades_version_one_receipts_without_rewriting_messages() {
        use rusqlite::Connection;

        let nonce = SystemTime::now().duration_since(UNIX_EPOCH).expect("system clock").as_nanos();
        let root = std::env::temp_dir().join(format!("kira-chat-v1-{}-{nonce}", std::process::id()));
        fs::create_dir_all(&root).expect("temporary data directory");
        let path = root.join("chat.db");
        {
            let old = Connection::open(&path).expect("version one database");
            for sql in super::DDL {
                old.execute(sql, []).expect("create version one schema");
            }
            old.execute(
                "INSERT INTO messages(role, content, character_id, conversation_id) VALUES ('user', 'v1 message', 'kira', 'conv-v1')",
                [],
            ).unwrap();
            old.execute(
                "INSERT INTO conversations(id, character_id, title, created_at, updated_at) VALUES ('conv-v1', 'kira', '', datetime('now'), datetime('now'))",
                [],
            ).unwrap();
            old.execute("DROP TABLE persistence_receipts", []).unwrap();
            old.execute("PRAGMA user_version=1", []).unwrap();
        }
        let store = SqliteChatStore::open(&path).expect("upgrade version one");
        drop(store);
        let upgraded = Connection::open(&path).expect("inspect upgraded database");
        let version: i64 = upgraded.query_row("PRAGMA user_version", [], |row| row.get(0)).unwrap();
        let receipt_table: i64 = upgraded.query_row(
            "SELECT count(*) FROM sqlite_master WHERE type='table' AND name='persistence_receipts'",
            [],
            |row| row.get(0),
        ).unwrap();
        let content: String = upgraded.query_row("SELECT content FROM messages", [], |row| row.get(0)).unwrap();
        assert_eq!(version, 2);
        assert_eq!(receipt_table, 1);
        assert_eq!(content, "v1 message");
        drop(upgraded);
        fs::remove_dir_all(root).expect("remove temporary data directory");
    }

    #[test]
    fn rejects_unknown_legacy_schema_without_mutating_it() {
        use rusqlite::Connection;

        let nonce = SystemTime::now().duration_since(UNIX_EPOCH).expect("system clock").as_nanos();
        let root = std::env::temp_dir().join(format!("kira-chat-unknown-{}-{nonce}", std::process::id()));
        fs::create_dir_all(&root).expect("temporary data directory");
        let path = root.join("kira_memory.sqlite3");
        {
            let unknown = Connection::open(&path).expect("unknown database");
            unknown.execute_batch("CREATE TABLE messages (id INTEGER PRIMARY KEY, content TEXT); PRAGMA user_version=0;").unwrap();
        }
        let error = match SqliteChatStore::open(&path) {
            Ok(_) => panic!("unknown schema must fail closed"),
            Err(error) => error,
        };
        assert!(error.contains("messages.role"));
        let unchanged = Connection::open(&path).expect("reopen untouched database");
        let columns: i64 = unchanged.query_row("SELECT count(*) FROM pragma_table_info('messages')", [], |row| row.get(0)).unwrap();
        let version: i64 = unchanged.query_row("PRAGMA user_version", [], |row| row.get(0)).unwrap();
        assert_eq!(columns, 2);
        assert_eq!(version, 0);
        drop(unchanged);
        fs::remove_dir_all(root).expect("remove temporary data directory");
    }

    #[test]
    fn prefers_legacy_database_then_existing_tauri_database_without_creating_files() {
        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("system clock")
            .as_nanos();
        let root = std::env::temp_dir().join(format!(
            "kira-chat-path-{}-{nonce}",
            std::process::id()
        ));
        fs::create_dir_all(&root).expect("temporary data directory");

        let legacy = root.join("kira_memory.sqlite3");
        let tauri = root.join("chat.db");

        // A fresh install selects the legacy-compatible path but does not create it.
        assert_eq!(SqliteChatStore::preferred_path(&root), legacy);
        assert!(!legacy.exists());
        assert!(!SqliteChatStore::has_dual_database_conflict(&root));

        // Existing Tauri-only installations retain their transcript database.
        fs::write(&tauri, b"existing Tauri database").expect("write Tauri database");
        assert_eq!(SqliteChatStore::preferred_path(&root), tauri);
        assert!(!SqliteChatStore::has_dual_database_conflict(&root));

        // When both are present, retain the legacy database as the canonical transcript store.
        fs::write(&legacy, b"legacy Python database").expect("write legacy database");
        assert_eq!(SqliteChatStore::preferred_path(&root), legacy);
        assert!(SqliteChatStore::has_dual_database_conflict(&root));

        fs::remove_dir_all(root).expect("remove temporary data directory");
    }
    #[test]
    fn transcript_export_streams_with_a_hard_byte_cap_and_keeps_newest_messages() {
        use serde_json::json;

        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("system clock")
            .as_nanos();
        let root = std::env::temp_dir().join(format!(
            "kira-chat-export-bound-{}-{nonce}",
            std::process::id()
        ));
        fs::create_dir_all(&root).expect("temporary data directory");
        let store = SqliteChatStore::open(&root.join("chat.db")).expect("open test database");
        store
            .create_conversation("kira", "export-1", "", &json!({}))
            .unwrap();
        store
            .append_turn("kira", "export-1", "user", &"old ".repeat(80), "turn-1")
            .unwrap();
        store
            .append_turn("kira", "export-1", "assistant", "recent-one", "turn-2")
            .unwrap();
        store
            .append_turn("kira", "export-1", "assistant", "recent-two", "turn-3")
            .unwrap();

        let export = store.export_transcript("kira", "export-1", 96, 100).unwrap();
        assert!(export.transcript.len() <= 96);
        assert_eq!(export.total_messages, 3);
        assert!(export.truncated);
        assert!(export.transcript.contains("recent-two"));
        assert!(export.transcript.contains("recent-one"));
        assert!(!export.transcript.contains("old "));

        let empty = store.export_transcript("ren", "export-1", 96, 100);
        assert!(empty.is_err(), "another character must not export this transcript");
        drop(store);
        fs::remove_dir_all(root).expect("remove temporary data directory");
    }

    #[test]
    fn history_after_id_is_bounded_character_scoped_and_chronological() {
        use serde_json::json;

        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("system clock")
            .as_nanos();
        let root = std::env::temp_dir().join(format!(
            "kira-chat-history-page-{}-{nonce}",
            std::process::id()
        ));
        fs::create_dir_all(&root).expect("temporary data directory");
        let store = SqliteChatStore::open(&root.join("chat.db")).expect("open test database");
        store
            .create_conversation("kira", "kira-one", "", &json!({}))
            .unwrap();
        store
            .create_conversation("kira", "kira-two", "", &json!({}))
            .unwrap();
        store
            .create_conversation("ren", "ren-one", "", &json!({}))
            .unwrap();

        let first = store
            .append_turn("kira", "kira-one", "user", "first", "turn-1")
            .unwrap();
        let second = store
            .append_turn("kira", "kira-two", "assistant", "second", "turn-2")
            .unwrap();
        store
            .append_turn("ren", "ren-one", "user", "other character", "turn-3")
            .unwrap();

        let first_page = store.history_after_id("kira", 0, 1).unwrap();
        assert_eq!(first_page.len(), 1);
        assert_eq!(first_page[0].id, first);
        assert_eq!(first_page[0].content, "first");
        assert!(first_page[0].timestamp > 0);

        let second_page = store.history_after_id("kira", first_page[0].id, 10).unwrap();
        assert_eq!(second_page.len(), 1);
        assert_eq!(second_page[0].id, second);
        assert_eq!(second_page[0].content, "second");

        drop(store);
        fs::remove_dir_all(root).expect("remove temporary data directory");
    }

    #[test]
    fn failed_replacement_insert_rolls_back_the_entire_rewind_transaction() {
        use serde_json::json;

        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("system clock")
            .as_nanos();
        let root = std::env::temp_dir().join(format!(
            "kira-chat-replace-rollback-{}-{nonce}",
            std::process::id()
        ));
        fs::create_dir_all(&root).expect("temporary data directory");
        let store = SqliteChatStore::open(&root.join("chat.db")).expect("open test database");
        store
            .create_conversation("kira", "conv-rollback", "", &json!({}))
            .unwrap();
        store
            .append_turn("kira", "conv-rollback", "user", "original prompt", "turn-1")
            .unwrap();
        store
            .append_turn("kira", "conv-rollback", "assistant", "original answer", "turn-1")
            .unwrap();
        store
            .append_turn("kira", "conv-rollback", "user", "later prompt", "turn-2")
            .unwrap();

        let before = store
            .messages("kira", "conv-rollback", 20, 0)
            .expect("read original history");
        {
            let connection = store.con();
            connection
                .execute_batch(
                    "CREATE TRIGGER reject_replacement
                     BEFORE INSERT ON messages
                     WHEN NEW.content='replacement-fails'
                     BEGIN
                       SELECT RAISE(ABORT, 'injected replacement failure');
                     END;",
                )
                .expect("install failure injection trigger");
        }

        let error = store
            .replace_turn(
                "kira",
                "conv-rollback",
                "turn-1",
                "replacement-fails",
                "turn-3",
                false,
            )
            .expect_err("replacement insert must fail");
        assert!(error.contains("injected replacement failure"));

        let after = store
            .messages("kira", "conv-rollback", 20, 0)
            .expect("read history after failed replacement");
        assert_eq!(
            after, before,
            "the original turn and all following messages must survive rollback"
        );

        drop(store);
        fs::remove_dir_all(root).expect("remove temporary data directory");
    }

    #[test]
    fn rewind_and_replace_return_exact_ids_removed_by_their_transactions() {
        use serde_json::json;

        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("system clock")
            .as_nanos();
        let root = std::env::temp_dir().join(format!(
            "kira-chat-rewind-ids-{}-{nonce}",
            std::process::id()
        ));
        fs::create_dir_all(&root).expect("temporary data directory");
        let store = SqliteChatStore::open(&root.join("chat.db")).expect("open test database");
        store
            .create_conversation("kira", "conv-1", "", &json!({}))
            .unwrap();
        store
            .append_turn("kira", "conv-1", "user", "original prompt", "turn-1")
            .unwrap();
        store
            .append_turn("kira", "conv-1", "assistant", "original answer", "turn-1")
            .unwrap();
        store
            .append_turn("kira", "conv-1", "user", "later prompt", "turn-2")
            .unwrap();

        let before_replace = store.messages("kira", "conv-1", 20, 0).unwrap();
        let expected_replace_ids: Vec<u64> = before_replace
            .iter()
            .map(|message| {
                u64::try_from(message["id"].as_i64().expect("message ID"))
                    .expect("non-negative message ID")
            })
            .collect();
        let (replacement, replacement_id, deleted_by_replace) = store
            .replace_turn_with_deleted_ids(
                "kira",
                "conv-1",
                "turn-1",
                "edited prompt",
                "turn-3",
                false,
            )
            .unwrap();
        assert_eq!(replacement, "edited prompt");
        assert_eq!(deleted_by_replace, expected_replace_ids);
        let after_replace = store.messages("kira", "conv-1", 20, 0).unwrap();
        assert_eq!(after_replace.len(), 1);
        assert_eq!(after_replace[0]["content"], "edited prompt");
        assert_eq!(after_replace[0]["id"].as_i64(), Some(replacement_id as i64));

        store
            .append_turn(
                "kira",
                "conv-1",
                "assistant",
                "edited answer",
                "turn-3",
            )
            .unwrap();
        let before_rewind = store.messages("kira", "conv-1", 20, 0).unwrap();
        let expected_rewind_ids: Vec<u64> = before_rewind
            .iter()
            .map(|message| {
                u64::try_from(message["id"].as_i64().expect("message ID"))
                    .expect("non-negative message ID")
            })
            .collect();
        let (original, deleted_by_rewind) = store
            .rewind_turn_with_deleted_ids("kira", "conv-1", "turn-3")
            .unwrap();
        assert_eq!(original.as_deref(), Some("edited prompt"));
        assert_eq!(deleted_by_rewind, expected_rewind_ids);
        assert!(store.messages("kira", "conv-1", 20, 0).unwrap().is_empty());

        drop(store);
        fs::remove_dir_all(root).expect("remove temporary data directory");
    }

}
