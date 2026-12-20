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

const DDL: [&str; 7] = [
    "CREATE TABLE IF NOT EXISTS conversations (id TEXT PRIMARY KEY, character_id TEXT NOT NULL, title TEXT NOT NULL DEFAULT '', metadata TEXT NOT NULL DEFAULT '{}', status TEXT NOT NULL DEFAULT 'active', created_at TEXT NOT NULL, updated_at TEXT NOT NULL)",
    "CREATE TABLE IF NOT EXISTS messages (id INTEGER PRIMARY KEY AUTOINCREMENT, role TEXT NOT NULL, content TEXT NOT NULL, created_at TIMESTAMP DEFAULT CURRENT_TIMESTAMP, character_id TEXT NOT NULL DEFAULT 'kira', conversation_id TEXT, metadata TEXT NOT NULL DEFAULT '{}', status TEXT NOT NULL DEFAULT 'complete')",
    "CREATE INDEX IF NOT EXISTS messages_character_order ON messages(character_id, id)",
    "CREATE INDEX IF NOT EXISTS messages_conversation_order ON messages(conversation_id, id)",
    "CREATE INDEX IF NOT EXISTS conversations_character_updated ON conversations(character_id, updated_at)",
    "CREATE TABLE IF NOT EXISTS persistence_schema (version INTEGER PRIMARY KEY, applied_at TEXT NOT NULL, description TEXT NOT NULL)",
    "CREATE TABLE IF NOT EXISTS persistence_receipts (token TEXT PRIMARY KEY NOT NULL)",
];


fn table_exists(con: &Connection, table: &str) -> Result<bool, String> {
    con.query_row(
        "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type='table' AND name=?)",
        [table],
        |row| row.get(0),
    )
    .map_err(e)
}

fn table_columns(con: &Connection, table: &str) -> Result<HashSet<String>, String> {
    let sql = format!("PRAGMA table_info({table})");
    let mut statement = con.prepare(&sql).map_err(e)?;
    let rows = statement
        .query_map([], |row| row.get::<_, String>(1))
        .map_err(e)?;
    let mut columns = HashSet::new();
    for row in rows {
        columns.insert(row.map_err(e)?.to_ascii_lowercase());
    }
    Ok(columns)
}

fn add_column_if_missing(
    con: &Connection,
    table: &str,
    columns: &mut HashSet<String>,
    name: &str,
    declaration: &str,
) -> Result<bool, String> {
    if columns.contains(name) {
        return Ok(false);
    }
    con.execute(
        &format!("ALTER TABLE {table} ADD COLUMN {name} {declaration}"),
        [],
    )
    .map_err(e)?;
    columns.insert(name.to_owned());
    Ok(true)
}

/// Upgrade a compatible legacy transcript schema in place, transactionally and without deleting
/// rows or unknown columns. Unknown layouts fail closed and remain byte-for-byte untouched.
fn migrate_chat_schema(con: &Connection) -> Result<(), String> {
    if !table_exists(con, "messages")? {
        return Err("legacy chat database has no messages table".into());
    }
    let mut message_columns = table_columns(con, "messages")?;
    for required in ["id", "role", "content"] {
        if !message_columns.contains(required) {
            return Err(format!("legacy chat database is missing required messages.{required}"));
        }
    }
    let (id_type, id_primary_key): (String, i64) = con
        .query_row(
            "SELECT type, pk FROM pragma_table_info('messages') WHERE lower(name)='id'",
            [],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .map_err(e)?;
    if !id_type.to_ascii_uppercase().contains("INT") || id_primary_key != 1 {
        return Err("legacy chat message IDs are not integer primary keys".into());
    }

    let has_legacy_character = message_columns.contains("character");
    let has_legacy_timestamp = message_columns.contains("timestamp");
    let tx = con.unchecked_transaction().map_err(e)?;

    let message_character_added = add_column_if_missing(
        &tx,
        "messages",
        &mut message_columns,
        "character_id",
        "TEXT NOT NULL DEFAULT 'kira'",
    )?;
    add_column_if_missing(&tx, "messages", &mut message_columns, "conversation_id", "TEXT")?;
    add_column_if_missing(
        &tx,
        "messages",
        &mut message_columns,
        "metadata",
        "TEXT NOT NULL DEFAULT '{}'",
    )?;
    add_column_if_missing(
        &tx,
        "messages",
        &mut message_columns,
        "status",
        "TEXT NOT NULL DEFAULT 'complete'",
    )?;
    add_column_if_missing(
        &tx,
        "messages",
        &mut message_columns,
        "created_at",
        "TEXT NOT NULL DEFAULT ''",
    )?;
    if message_character_added && has_legacy_character {
        tx.execute(
            "UPDATE messages SET character_id=CAST(character AS TEXT) WHERE character IS NOT NULL AND trim(CAST(character AS TEXT))<>''",
            [],
        )
        .map_err(e)?;
    }
    tx.execute(
        "UPDATE messages SET character_id='kira' WHERE character_id IS NULL OR trim(character_id)=''",
        [],
    )
    .map_err(e)?;
    if has_legacy_timestamp {
        tx.execute(
            "UPDATE messages SET created_at=CAST(timestamp AS TEXT) WHERE timestamp IS NOT NULL AND (created_at IS NULL OR trim(created_at)='')",
            [],
        )
        .map_err(e)?;
    }
    tx.execute(
        "UPDATE messages SET created_at=datetime('now') WHERE created_at IS NULL OR trim(created_at)=''",
        [],
    )
    .map_err(e)?;

    if !table_exists(&tx, "conversations")? {
        tx.execute(DDL[0], []).map_err(e)?;
    }
    let mut conversation_columns = table_columns(&tx, "conversations")?;
    if !conversation_columns.contains("id") {
        return Err("legacy chat database is missing conversations.id".into());
    }
    let (conversation_id_type, conversation_id_primary_key): (String, i64) = tx
        .query_row(
            "SELECT type, pk FROM pragma_table_info('conversations') WHERE lower(name)='id'",
            [],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .map_err(e)?;
    if !conversation_id_type.to_ascii_uppercase().contains("TEXT") || conversation_id_primary_key != 1 {
        return Err("legacy conversation IDs are not text primary keys".into());
    }
    let has_legacy_conversation_character = conversation_columns.contains("character");
    let conversation_character_added = add_column_if_missing(
        &tx,
        "conversations",
        &mut conversation_columns,
        "character_id",
        "TEXT NOT NULL DEFAULT 'kira'",
    )?;
    let has_legacy_conversation_timestamp = conversation_columns.contains("timestamp");
    add_column_if_missing(
        &tx,
        "conversations",
        &mut conversation_columns,
        "title",
        "TEXT NOT NULL DEFAULT ''",
    )?;
    add_column_if_missing(
        &tx,
        "conversations",
        &mut conversation_columns,
        "metadata",
        "TEXT NOT NULL DEFAULT '{}'",
    )?;
    add_column_if_missing(
        &tx,
        "conversations",
        &mut conversation_columns,
        "status",
        "TEXT NOT NULL DEFAULT 'active'",
    )?;
    add_column_if_missing(
        &tx,
        "conversations",
        &mut conversation_columns,
        "created_at",
        "TEXT NOT NULL DEFAULT ''",
    )?;
    add_column_if_missing(
        &tx,
        "conversations",
        &mut conversation_columns,
        "updated_at",
        "TEXT NOT NULL DEFAULT ''",
    )?;
    if conversation_character_added && has_legacy_conversation_character {
        tx.execute(
            "UPDATE conversations SET character_id=CAST(character AS TEXT) WHERE character IS NOT NULL AND trim(CAST(character AS TEXT))<>''",
            [],
        )
        .map_err(e)?;
    }
    tx.execute(
        "UPDATE conversations SET character_id='kira' WHERE character_id IS NULL OR trim(character_id)=''",
        [],
    )
    .map_err(e)?;
    if has_legacy_conversation_timestamp {
        tx.execute(
            "UPDATE conversations SET created_at=CAST(timestamp AS TEXT) WHERE timestamp IS NOT NULL AND (created_at IS NULL OR trim(created_at)='')",
            [],
        )
        .map_err(e)?;
        tx.execute(
            "UPDATE conversations SET updated_at=CAST(timestamp AS TEXT) WHERE timestamp IS NOT NULL AND (updated_at IS NULL OR trim(updated_at)='')",
            [],
        )
        .map_err(e)?;
    }
    tx.execute(
        "UPDATE conversations SET created_at=datetime('now') WHERE created_at IS NULL OR trim(created_at)=''",
        [],
    )
    .map_err(e)?;
    tx.execute(
        "UPDATE conversations SET updated_at=created_at WHERE updated_at IS NULL OR trim(updated_at)=''",
        [],
    )
    .map_err(e)?;

    // Materialize any conversation IDs already referenced by messages but missing in the
    // conversation table. A cross-character ID collision is ambiguous and therefore rejected.
    let referenced: Vec<(String, String)> = {
        let mut statement = tx
            .prepare("SELECT DISTINCT character_id, conversation_id FROM messages WHERE conversation_id IS NOT NULL AND trim(conversation_id)<>''")
            .map_err(e)?;
        let rows = statement
            .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))
            .map_err(e)?;
        rows.collect::<Result<Vec<_>, _>>().map_err(e)?
    };
    for (character, conversation) in referenced {
        let owner: Option<String> = tx
            .query_row(
                "SELECT character_id FROM conversations WHERE id=?",
                [&conversation],
                |row| row.get(0),
            )
            .optional()
            .map_err(e)?;
        match owner {
            Some(owner) if owner != character => {
                return Err("legacy chat database contains a cross-character conversation collision".into());
            }
            Some(_) => {}
            None => {
                tx.execute(
                    "INSERT INTO conversations(id, character_id, title, metadata, status, created_at, updated_at) VALUES (?, ?, '', '{}', 'active', datetime('now'), datetime('now'))",
                    rusqlite::params![conversation, character],
                )
                .map_err(e)?;
            }
        }
    }

    let orphaned_characters: Vec<String> = {
        let mut statement = tx
            .prepare("SELECT DISTINCT character_id FROM messages WHERE conversation_id IS NULL OR trim(conversation_id)=''")
            .map_err(e)?;
        let rows = statement.query_map([], |row| row.get(0)).map_err(e)?;
        rows.collect::<Result<Vec<_>, _>>().map_err(e)?
    };
    for character in orphaned_characters {
        let mut conversation = format!("legacy-import-{character}");
        let mut owner: Option<String> = tx
            .query_row(
                "SELECT character_id FROM conversations WHERE id=?",
                [&conversation],
                |row| row.get(0),
            )
            .optional()
            .map_err(e)?;
        if owner.as_deref().is_some_and(|existing| existing != character) {
            conversation.push_str("-migrated");
            owner = tx
                .query_row(
                    "SELECT character_id FROM conversations WHERE id=?",
                    [&conversation],
                    |row| row.get(0),
                )
                .optional()
                .map_err(e)?;
        }
        if owner.as_deref().is_some_and(|existing| existing != character) {
            return Err("legacy chat database contains an ambiguous imported conversation ID".into());
        }
        tx.execute(
            "INSERT OR IGNORE INTO conversations(id, character_id, title, metadata, status, created_at, updated_at) VALUES (?, ?, 'Imported history', '{}', 'active', datetime('now'), datetime('now'))",
            rusqlite::params![conversation, character],
        )
        .map_err(e)?;
        tx.execute(
            "UPDATE messages SET conversation_id=? WHERE character_id=? AND (conversation_id IS NULL OR trim(conversation_id)='')",
            rusqlite::params![conversation, character],
        )
        .map_err(e)?;
    }

    for sql in [DDL[2], DDL[3], DDL[4], DDL[5], DDL[6]] {
        tx.execute(sql, []).map_err(e)?;
    }
    tx.execute(
        "INSERT OR IGNORE INTO persistence_schema(version, applied_at, description) VALUES (1, datetime('now'), 'legacy transcript and conversation compatibility')",
        [],
    )
    .map_err(e)?;
    tx.execute(
        "INSERT OR IGNORE INTO persistence_schema(version, applied_at, description) VALUES (2, datetime('now'), 'idempotent durable pending-message replay receipts')",
        [],
    )
    .map_err(e)?;
    tx.execute("PRAGMA user_version = 2", []).map_err(e)?;
    tx.commit().map_err(e)
}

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

    /// Create (or fetch, when `id` is given and owned by the character) a conversation.
    pub fn create_conversation(
        &self,
        character: &str,
        id: &str,
        title: &str,
        metadata: &Value,
    ) -> Result<String, String> {
        let con = self.con();
        let owner: Option<String> = con
            .query_row(
                "SELECT character_id FROM conversations WHERE id=?",
                [id],
                |r| r.get(0),
            )
            .optional()
            .map_err(e)?;
        match owner {
            Some(o) if o != character => Err("conversation belongs to another character".into()),
            Some(_) => Ok(id.to_string()),
            None => {
                con.execute(
                    "INSERT INTO conversations(id, character_id, title, metadata, status, created_at, updated_at) VALUES (?, ?, ?, ?, 'active', datetime('now'), datetime('now'))",
                    params![id, character, title, metadata.to_string()],
                )
                .map_err(e)?;
                Ok(id.to_string())
            }
        }
    }

    pub fn list_conversations(
        &self,
        character: &str,
        statuses: &[String],
    ) -> Result<Vec<Value>, String> {
        let con = self.con();
        let mut st = con.prepare("SELECT id, title, status, created_at, updated_at FROM conversations WHERE character_id=? ORDER BY updated_at DESC, rowid DESC").map_err(e)?;
        let rows = st
            .query_map([character], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, String>(2)?,
                    r.get::<_, String>(3)?,
                    r.get::<_, String>(4)?,
                ))
            })
            .map_err(e)?;
        let mut out = Vec::new();
        for row in rows {
            let (id, title, status, created, updated) = row.map_err(e)?;
            if statuses.is_empty() && status != "active"
                || !statuses.is_empty() && !statuses.contains(&status)
            {
                continue;
            }
            out.push(json!({"id": id, "title": title, "status": status, "created_at": created, "updated_at": updated}));
        }
        Ok(out)
    }

    /// Highest message id for a character (0 when none): the history watermark for forget-all.
    /// Status-only change (active/archived/trashed); no message is ever deleted here.
    pub fn set_status(
        &self,
        character: &str,
        conversation: &str,
        status: &str,
    ) -> Result<(), String> {
        if !["active", "archived", "trashed"].contains(&status)
            || !self.owns(character, conversation)?
        {
            return Err("unknown conversation".into());
        }
        self.con()
            .execute(
                "UPDATE conversations SET status=?, updated_at=datetime('now') WHERE id=? AND character_id=?",
                params![status, conversation, character],
            )
            .map(|_| ())
            .map_err(e)
    }

    pub fn update_conversation(
        &self,
        character: &str,
        conversation: &str,
        title: Option<&str>,
        pinned: Option<bool>,
    ) -> Result<(), String> {
        if !self.owns(character, conversation)? {
            return Err("unknown conversation".into());
        }
        let con = self.con();
        if let Some(t) = title {
            con.execute(
                "UPDATE conversations SET title=?, updated_at=datetime('now') WHERE id=?",
                params![t, conversation],
            )
            .map_err(e)?;
        }
        if let Some(p) = pinned {
            con.execute(
                "UPDATE conversations SET metadata=json_set(CASE WHEN json_valid(metadata) THEN metadata ELSE '{}' END,'$.pinned',json(?)), updated_at=datetime('now') WHERE id=?",
                params![if p { "true" } else { "false" }, conversation],
            )
            .map_err(e)?;
        }
        Ok(())
    }

    pub fn max_message_id(&self, character: &str) -> Result<i64, String> {
        self.con()
            .query_row(
                "SELECT COALESCE(MAX(id),0) FROM messages WHERE character_id=?",
                [character],
                |r| r.get(0),
            )
            .map_err(e)
    }

    /// Read a bounded, globally ordered page across every conversation owned by a character.
    /// Only committed messages are eligible for Memory observation.
    /// Build a bounded transcript without loading the full conversation into memory.
    /// Rows are scanned newest-first, so the most recent messages survive when the byte or
    /// message cap is reached; the returned transcript is restored to chronological order.
    pub fn export_transcript(
        &self,
        character: &str,
        conversation: &str,
        max_bytes: usize,
        max_messages: usize,
    ) -> Result<TranscriptExport, String> {
        if !self.owns(character, conversation)? {
            return Err("unknown conversation".into());
        }
        let byte_limit = max_bytes.clamp(1, 8 * 1024 * 1024);
        let message_limit = max_messages.clamp(1, 100_000);
        let con = self.con();
        let total_messages: i64 = con
            .query_row(
                "SELECT COUNT(*) FROM messages WHERE character_id=? AND conversation_id=?",
                params![character, conversation],
                |row| row.get(0),
            )
            .map_err(e)?;
        let mut statement = con
            .prepare(
                "SELECT role,
                        CAST(substr(CAST(content AS BLOB), 1, ?) AS BLOB),
                        length(CAST(content AS BLOB))
                 FROM messages
                 WHERE character_id=? AND conversation_id=?
                 ORDER BY id DESC LIMIT ?",
            )
            .map_err(e)?;
        let rows = statement
            .query_map(
                params![byte_limit as i64, character, conversation, message_limit as i64],
                |row| {
                    Ok((
                        row.get::<_, String>(0)?,
                        row.get::<_, Vec<u8>>(1)?,
                        row.get::<_, i64>(2)?,
                    ))
                },
            )
            .map_err(e)?;

        let mut lines = Vec::new();
        let mut used_bytes = 0usize;
        let mut truncated = false;
        for row in rows {
            let (role, content_bytes, full_content_bytes) = row.map_err(e)?;
            let remaining = byte_limit.saturating_sub(used_bytes);
            let prefix = format!("{role}: ");
            if remaining <= prefix.len() + 1 {
                truncated = true;
                break;
            }
            let content_limit = remaining - prefix.len() - 1;
            let mut content = String::from_utf8_lossy(&content_bytes).into_owned();
            let source_truncated = usize::try_from(full_content_bytes)
                .map(|length| length > content_bytes.len())
                .unwrap_or(true);
            let line_truncated = source_truncated || content.len() > content_limit;
            // Only clip the newest message when it alone exceeds the cap. If older messages
            // no longer fit, stop instead of returning a fragment of stale history.
            if line_truncated && !lines.is_empty() {
                truncated = true;
                break;
            }
            if line_truncated {
                const MARKER: &str = "\n[message truncated]";
                let content_budget = content_limit.saturating_sub(MARKER.len());
                let mut boundary = content_budget.min(content.len());
                while !content.is_char_boundary(boundary) {
                    boundary = boundary.saturating_sub(1);
                }
                content.truncate(boundary);
                if content_limit >= MARKER.len() {
                    content.push_str(MARKER);
                }
            }
            let line = format!("{prefix}{content}\n");
            if line.len() > remaining {
                truncated = true;
                break;
            }
            used_bytes += line.len();
            lines.push(line);
            if line_truncated {
                truncated = true;
                break;
            }
        }
        let exported_messages = lines.len();
        if i64::try_from(exported_messages).unwrap_or(i64::MAX) < total_messages {
            truncated = true;
        }
        lines.reverse();
        let transcript = lines.concat();
        Ok(TranscriptExport {
            transcript,
            exported_messages,
            total_messages: usize::try_from(total_messages).unwrap_or(usize::MAX),
            truncated,
        })
    }

    pub fn history_after_id(
        &self,
        character: &str,
        after_id: u64,
        limit: usize,
    ) -> Result<Vec<ChatHistoryRow>, String> {
        let after_id = i64::try_from(after_id)
            .map_err(|_| "history cursor is outside the supported range".to_owned())?;
        let limit = limit.clamp(1, 501) as i64;
        let con = self.con();
        let mut statement = con
            .prepare(
                "SELECT id, role, content, CAST(strftime('%s', created_at) AS INTEGER)
                 FROM messages
                 WHERE character_id=? AND id>? AND status='complete'
                   AND role IN ('user','assistant','system','tool')
                 ORDER BY id ASC LIMIT ?",
            )
            .map_err(e)?;
        let rows = statement
            .query_map(params![character, after_id, limit], |row| {
                Ok((
                    row.get::<_, i64>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, String>(2)?,
                    row.get::<_, Option<i64>>(3)?,
                ))
            })
            .map_err(e)?;
        let mut page = Vec::new();
        for row in rows {
            let (id, role, content, timestamp) = row.map_err(e)?;
            let id = u64::try_from(id)
                .map_err(|_| "chat history contains an invalid message ID".to_owned())?;
            let timestamp = timestamp.ok_or_else(|| {
                "chat history contains a message with an invalid timestamp".to_owned()
            })?;
            page.push(ChatHistoryRow {
                id,
                role,
                content,
                timestamp,
            });
        }
        Ok(page)
    }

    pub fn owns(&self, character: &str, conversation: &str) -> Result<bool, String> {
        let owner: Option<String> = self
            .con()
            .query_row(
                "SELECT character_id FROM conversations WHERE id=?",
                [conversation],
                |r| r.get(0),
            )
            .optional()
            .map_err(e)?;
        Ok(owner.as_deref() == Some(character))
    }

    pub fn messages(
        &self,
        character: &str,
        conversation: &str,
        limit: usize,
        after_id: i64,
    ) -> Result<Vec<Value>, String> {
        if !self.owns(character, conversation)? {
            return Err("unknown conversation".into());
        }
        let con = self.con();
        let mut st = con
            .prepare("SELECT id, role, content, status, created_at, metadata FROM (SELECT * FROM messages WHERE character_id=? AND conversation_id=? AND id>? ORDER BY id DESC LIMIT ?) ORDER BY id ASC")
            .map_err(e)?;
        let rows = st
            .query_map(params![character, conversation, after_id, limit.clamp(1, MAX_MESSAGE_PAGE) as i64], |r| {
                Ok(json!({"id": r.get::<_, i64>(0)?, "role": r.get::<_, String>(1)?, "content": r.get::<_, String>(2)?, "status": r.get::<_, String>(3)?, "created_at": r.get::<_, Option<String>>(4)?, "metadata": public_metadata(r.get::<_, Option<String>>(5)?)}))
            })
            .map_err(e)?;
        rows.collect::<Result<Vec<_>, _>>().map_err(e)
    }
}

impl SqliteChatStore {
    /// Return the page immediately older than `before_id`, preserving chronological display order.
    pub fn messages_before(
        &self,
        character: &str,
        conversation: &str,
        limit: usize,
        before_id: i64,
    ) -> Result<Vec<Value>, String> {
        if before_id <= 0 || !self.owns(character, conversation)? {
            return Err("unknown conversation or invalid cursor".into());
        }
        let con = self.con();
        let mut statement = con
            .prepare("SELECT id, role, content, status, created_at, metadata FROM (SELECT * FROM messages WHERE character_id=? AND conversation_id=? AND id<? ORDER BY id DESC LIMIT ?) ORDER BY id ASC")
            .map_err(e)?;
        let rows = statement
            .query_map(params![character, conversation, before_id, limit.clamp(1, MAX_MESSAGE_PAGE) as i64], |row| {
                Ok(json!({
                    "id": row.get::<_, i64>(0)?,
                    "role": row.get::<_, String>(1)?,
                    "content": row.get::<_, String>(2)?,
                    "status": row.get::<_, String>(3)?,
                    "created_at": row.get::<_, Option<String>>(4)?,
                    "metadata": public_metadata(row.get::<_, Option<String>>(5)?)
                }))
            })
            .map_err(e)?;
        rows.collect::<Result<Vec<_>, _>>().map_err(e)
    }

    fn insert(
        &self,
        character: &str,
        conversation: &str,
        role: &str,
        text: &str,
        turn: Option<&str>,
    ) -> Result<u64, String> {
        if !["user", "assistant", "system"].contains(&role) {
            return Err("invalid role".into());
        }
        self.create_conversation(character, conversation, "", &json!({}))?;
        let con = self.con();
        con.execute(
            "INSERT INTO messages(role, content, created_at, character_id, conversation_id, metadata, status) VALUES (?, ?, datetime('now'), ?, ?, ?, 'complete')",
            params![
                role,
                text,
                character,
                conversation,
                turn.map_or_else(|| "{}".to_owned(), |t| json!({"turn_id": t}).to_string())
            ],
        )
        .map_err(e)?;
        con.execute(
            "UPDATE conversations SET updated_at=datetime('now') WHERE id=?",
            [conversation],
        )
        .map_err(e)?;
        Ok(con.last_insert_rowid() as u64)
    }


}

impl ChatStore for SqliteChatStore {
    fn append(
        &self,
        character: &str,
        conversation: &str,
        role: &str,
        text: &str,
    ) -> Result<u64, String> {
        kira_app::telemetry_runtime::measure_result("chat_store", "append", None, Vec::new(), || {
            self.insert(character, conversation, role, text, None)
        })
    }

    fn append_turn(
        &self,
        character: &str,
        conversation: &str,
        role: &str,
        text: &str,
        turn: &str,
    ) -> Result<u64, String> {
        kira_app::telemetry_runtime::measure_result("chat_store", "append_turn", None, Vec::new(), || {
            self.insert(character, conversation, role, text, Some(turn))
        })
    }

    fn rewind_turn(
        &self,
        character: &str,
        conversation: &str,
        turn: &str,
    ) -> Result<Option<String>, String> {
        let (original, _) = self.rewind_turn_with_deleted_ids(character, conversation, turn)?;
        Ok(original)
    }

    fn rewind_turn_with_deleted_ids(
        &self,
        character: &str,
        conversation: &str,
        turn: &str,
    ) -> Result<(Option<String>, Vec<u64>), String> {
        let mut con = self.con();
        let tx = con.transaction().map_err(e)?;
        let owner: Option<String> = tx
            .query_row(
                "SELECT character_id FROM conversations WHERE id=?",
                [conversation],
                |row| row.get(0),
            )
            .optional()
            .map_err(e)?;
        if owner.as_deref() != Some(character) {
            return Err("unknown conversation".into());
        }
        let first: Option<i64> = tx
            .query_row(
                "SELECT MIN(id) FROM messages WHERE character_id=? AND conversation_id=? AND json_valid(metadata) AND json_extract(metadata,'$.turn_id')=?",
                params![character, conversation, turn],
                |row| row.get(0),
            )
            .map_err(e)?;
        let Some(first) = first else {
            return Err("unknown turn".into());
        };
        let original: Option<String> = tx
            .query_row(
                "SELECT content FROM messages WHERE character_id=? AND conversation_id=? AND role='user' AND json_valid(metadata) AND json_extract(metadata,'$.turn_id')=? ORDER BY id ASC LIMIT 1",
                params![character, conversation, turn],
                |row| row.get(0),
            )
            .optional()
            .map_err(e)?;
        let deleted_ids = {
            let mut statement = tx
                .prepare("SELECT id FROM messages WHERE character_id=? AND conversation_id=? AND id>=? ORDER BY id")
                .map_err(e)?;
            let rows = statement
                .query_map(params![character, conversation, first], |row| row.get::<_, i64>(0))
                .map_err(e)?;
            rows.collect::<Result<Vec<_>, _>>()
                .map_err(e)?
                .into_iter()
                .map(|id| u64::try_from(id).map_err(|_| "invalid chat message ID".to_owned()))
                .collect::<Result<Vec<_>, _>>()?
        };
        let deleted_count = tx
            .execute(
                "DELETE FROM messages WHERE character_id=? AND conversation_id=? AND id>=?",
                params![character, conversation, first],
            )
            .map_err(e)?;
        if deleted_count != deleted_ids.len() {
            return Err("chat rewind deleted-message count changed inside transaction".into());
        }
        tx.commit().map_err(e)?;
        Ok((original, deleted_ids))
    }

    fn rewind_message_ids(
        &self,
        character: &str,
        conversation: &str,
        turn: &str,
    ) -> Result<Vec<u64>, String> {
        if !self.owns(character, conversation)? {
            return Err("unknown conversation".into());
        }
        let con = self.con();
        let first: Option<i64> = con
            .query_row(
                "SELECT MIN(id) FROM messages WHERE character_id=? AND conversation_id=? AND json_valid(metadata) AND json_extract(metadata,'$.turn_id')=?",
                params![character, conversation, turn],
                |r| r.get(0),
            )
            .map_err(e)?;
        let Some(first) = first else {
            return Err("unknown turn".into());
        };
        let mut statement = con
            .prepare("SELECT id FROM messages WHERE character_id=? AND conversation_id=? AND id>=? ORDER BY id")
            .map_err(e)?;
        let ids = statement
            .query_map(params![character, conversation, first], |r| r.get::<_, i64>(0))
            .map_err(e)?
            .collect::<Result<Vec<_>, _>>()
            .map_err(e)?;
        Ok(ids.into_iter().filter_map(|id| u64::try_from(id).ok()).collect())
    }

    fn replace_turn(
        &self,
        character: &str,
        conversation: &str,
        turn: &str,
        new_text: &str,
        new_turn_id: &str,
        allow_empty: bool,
    ) -> Result<(String, u64), String> {
        let (replacement, id, _) = self.replace_turn_with_deleted_ids(
            character,
            conversation,
            turn,
            new_text,
            new_turn_id,
            allow_empty,
        )?;
        Ok((replacement, id))
    }

    fn replace_turn_with_deleted_ids(
        &self,
        character: &str,
        conversation: &str,
        turn: &str,
        new_text: &str,
        new_turn_id: &str,
        allow_empty: bool,
    ) -> Result<(String, u64, Vec<u64>), String> {
        // Rewind, exact deleted-ID capture and replacement append share one transaction.
        let mut con = self.con();
        let tx = con.transaction().map_err(e)?;
        let owner: Option<String> = tx
            .query_row(
                "SELECT character_id FROM conversations WHERE id=?",
                [conversation],
                |row| row.get(0),
            )
            .optional()
            .map_err(e)?;
        if owner.as_deref() != Some(character) {
            return Err("unknown conversation".into());
        }
        let first: Option<i64> = tx
            .query_row(
                "SELECT MIN(id) FROM messages WHERE character_id=? AND conversation_id=? AND json_valid(metadata) AND json_extract(metadata,'$.turn_id')=?",
                params![character, conversation, turn],
                |row| row.get(0),
            )
            .map_err(e)?;
        let Some(first) = first else {
            return Err("unknown turn".into());
        };
        let original: Option<String> = tx
            .query_row(
                "SELECT content FROM messages WHERE character_id=? AND conversation_id=? AND role='user' AND json_valid(metadata) AND json_extract(metadata,'$.turn_id')=? ORDER BY id ASC LIMIT 1",
                params![character, conversation, turn],
                |row| row.get(0),
            )
            .optional()
            .map_err(e)?;
        let replacement = if new_text.trim().is_empty() {
            original.unwrap_or_default()
        } else {
            new_text.to_owned()
        };
        if replacement.trim().is_empty() && !allow_empty {
            return Err("unknown turn".into());
        }
        let deleted_ids = {
            let mut statement = tx
                .prepare("SELECT id FROM messages WHERE character_id=? AND conversation_id=? AND id>=? ORDER BY id")
                .map_err(e)?;
            let rows = statement
                .query_map(params![character, conversation, first], |row| row.get::<_, i64>(0))
                .map_err(e)?;
            rows.collect::<Result<Vec<_>, _>>()
                .map_err(e)?
                .into_iter()
                .map(|id| u64::try_from(id).map_err(|_| "invalid chat message ID".to_owned()))
                .collect::<Result<Vec<_>, _>>()?
        };
        let deleted_count = tx
            .execute(
                "DELETE FROM messages WHERE character_id=? AND conversation_id=? AND id>=?",
                params![character, conversation, first],
            )
            .map_err(e)?;
        if deleted_count != deleted_ids.len() {
            return Err("chat replace deleted-message count changed inside transaction".into());
        }
        tx.execute(
            "INSERT INTO messages(role, content, created_at, character_id, conversation_id, metadata, status) VALUES ('user', ?, datetime('now'), ?, ?, ?, 'complete')",
            params![replacement, character, conversation, json!({"turn_id": new_turn_id}).to_string()],
        )
        .map_err(e)?;
        let id = u64::try_from(tx.last_insert_rowid()).map_err(|_| "invalid replacement message ID".to_owned())?;
        tx.execute(
            "UPDATE conversations SET updated_at=datetime('now') WHERE id=? AND character_id=?",
            params![conversation, character],
        )
        .map_err(e)?;
        tx.commit().map_err(e)?;
        Ok((replacement, id, deleted_ids))
    }

    fn recent(
        &self,
        character: &str,
        conversation: &str,
        limit: usize,
    ) -> Result<Vec<Message>, String> {
        let v = kira_app::telemetry_runtime::measure_result("chat_store", "recent", None, Vec::new(), || -> Result<Vec<Value>, String> {
            if !self.owns(character, conversation)? {
                return Ok(Vec::new());
            }
            let con = self.con();
            let checkpoint: Option<(i64, String)> = con
                .query_row(
                    "SELECT id, content FROM messages WHERE character_id=? AND conversation_id=? AND role='system' AND content LIKE '[KIRA_SESSION_COMPACTED %' ORDER BY id DESC LIMIT 1",
                    params![character, conversation],
                    |row| Ok((row.get(0)?, row.get(1)?)),
                )
                .optional()
                .map_err(e)?;
            let (after_id, mut rows) = if let Some((id, content)) = checkpoint {
                let summary = content
                    .split_once('\n')
                    .map(|(_, summary)| summary.to_owned())
                    .unwrap_or_default();
                (id, vec![json!({"role":"assistant","content":summary})])
            } else {
                (0, Vec::new())
            };
            let mut statement = con
                .prepare("SELECT role, content FROM (SELECT id, role, content FROM messages WHERE character_id=? AND conversation_id=? AND id>? ORDER BY id DESC LIMIT ?) ORDER BY id ASC")
                .map_err(e)?;
            let message_rows = statement
                .query_map(
                    params![character, conversation, after_id, limit.clamp(1, 100_000) as i64],
                    |row| Ok(json!({"role": row.get::<_, String>(0)?, "content": row.get::<_, String>(1)?})),
                )
                .map_err(e)?;
            rows.extend(message_rows.collect::<Result<Vec<_>, _>>().map_err(e)?);
            Ok(rows)
        })?;
        Ok(v.iter()
            .filter_map(|m| Some(Message::new(m["role"].as_str()?, m["content"].as_str()?)))
            .collect())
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
