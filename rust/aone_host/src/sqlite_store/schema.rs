//! Schema DDL and transactional legacy/version migrations.
#[allow(unused_imports)]
use super::*;

pub(super) const DDL: [&str; 7] = [
    "CREATE TABLE IF NOT EXISTS conversations (id TEXT PRIMARY KEY, character_id TEXT NOT NULL, title TEXT NOT NULL DEFAULT '', metadata TEXT NOT NULL DEFAULT '{}', status TEXT NOT NULL DEFAULT 'active', created_at TEXT NOT NULL, updated_at TEXT NOT NULL)",
    "CREATE TABLE IF NOT EXISTS messages (id INTEGER PRIMARY KEY AUTOINCREMENT, role TEXT NOT NULL, content TEXT NOT NULL, created_at TIMESTAMP DEFAULT CURRENT_TIMESTAMP, character_id TEXT NOT NULL DEFAULT 'kira', conversation_id TEXT, metadata TEXT NOT NULL DEFAULT '{}', status TEXT NOT NULL DEFAULT 'complete')",
    "CREATE INDEX IF NOT EXISTS messages_character_order ON messages(character_id, id)",
    "CREATE INDEX IF NOT EXISTS messages_conversation_order ON messages(conversation_id, id)",
    "CREATE INDEX IF NOT EXISTS conversations_character_updated ON conversations(character_id, updated_at)",
    "CREATE TABLE IF NOT EXISTS persistence_schema (version INTEGER PRIMARY KEY, applied_at TEXT NOT NULL, description TEXT NOT NULL)",
    "CREATE TABLE IF NOT EXISTS persistence_receipts (token TEXT PRIMARY KEY NOT NULL)",
];


pub(super) fn table_exists(con: &Connection, table: &str) -> Result<bool, String> {
    con.query_row(
        "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type='table' AND name=?)",
        [table],
        |row| row.get(0),
    )
    .map_err(e)
}

pub(super) fn table_columns(con: &Connection, table: &str) -> Result<HashSet<String>, String> {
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

pub(super) fn add_column_if_missing(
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
pub(super) fn migrate_chat_schema(con: &Connection) -> Result<(), String> {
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
