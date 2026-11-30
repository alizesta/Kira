//! Versioned SQLite schema for one character's memory database.
use rusqlite::{Connection, OptionalExtension, TransactionBehavior};

use crate::{CharacterId, MemoryError};

pub const SCHEMA_VERSION: i64 = 1;

pub(crate) fn initialize(
    connection: &mut Connection,
    character_id: &CharacterId,
) -> Result<(), MemoryError> {
    let transaction = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let found: i64 = transaction.query_row("PRAGMA user_version", [], |row| row.get(0))?;
    if found > SCHEMA_VERSION {
        return Err(MemoryError::SchemaVersion { found, supported: SCHEMA_VERSION });
    }

    transaction.execute_batch(
        "
        CREATE TABLE IF NOT EXISTS meta (
            key TEXT PRIMARY KEY NOT NULL,
            value TEXT NOT NULL
        );

        CREATE TABLE IF NOT EXISTS facts (
            id TEXT PRIMARY KEY NOT NULL,
            character_id TEXT NOT NULL CHECK(character_id IN ('kira','ren','mika')),
            subject TEXT NOT NULL DEFAULT '',
            predicate TEXT NOT NULL,
            value TEXT NOT NULL DEFAULT '',
            text TEXT NOT NULL,
            category TEXT NOT NULL CHECK(category IN ('permanent','temporary','event','unverified')),
            status TEXT NOT NULL CHECK(status IN ('active','superseded','uncertain','retracted')),
            tier TEXT NOT NULL DEFAULT 'active' CHECK(tier IN ('active','archive')),
            source_kind TEXT NOT NULL DEFAULT 'conversation',
            valid_from INTEGER,
            valid_to INTEGER,
            supersedes TEXT REFERENCES facts(id),
            legacy INTEGER NOT NULL DEFAULT 0 CHECK(legacy IN (0,1)),
            origin_key TEXT,
            created_at INTEGER NOT NULL,
            updated_at INTEGER NOT NULL,
            CHECK(valid_to IS NULL OR valid_from IS NULL OR valid_to >= valid_from)
        );
        CREATE UNIQUE INDEX IF NOT EXISTS facts_origin_key
            ON facts(character_id, origin_key) WHERE origin_key IS NOT NULL;
        CREATE INDEX IF NOT EXISTS facts_character_status
            ON facts(character_id, status, tier, updated_at DESC);
        CREATE INDEX IF NOT EXISTS facts_predicate
            ON facts(character_id, predicate, status);

        CREATE TABLE IF NOT EXISTS evidence (
            fact_id TEXT NOT NULL REFERENCES facts(id) ON DELETE CASCADE,
            message_id TEXT NOT NULL,
            speaker TEXT NOT NULL,
            quote TEXT NOT NULL,
            created_at INTEGER NOT NULL,
            UNIQUE(fact_id, quote)
        );
        CREATE INDEX IF NOT EXISTS evidence_message ON evidence(message_id);

        CREATE TABLE IF NOT EXISTS summaries (
            id TEXT PRIMARY KEY NOT NULL,
            character_id TEXT NOT NULL CHECK(character_id IN ('kira','ren','mika')),
            text TEXT NOT NULL,
            ts INTEGER NOT NULL,
            count INTEGER NOT NULL CHECK(count >= 0),
            source_ids TEXT NOT NULL DEFAULT '[]'
        );
        CREATE INDEX IF NOT EXISTS summaries_character_ts
            ON summaries(character_id, ts DESC);

        CREATE TABLE IF NOT EXISTS voice_samples (
            id TEXT PRIMARY KEY NOT NULL,
            character_id TEXT NOT NULL CHECK(character_id IN ('kira','ren','mika')),
            text TEXT NOT NULL,
            ts INTEGER NOT NULL
        );
        CREATE INDEX IF NOT EXISTS voice_samples_character_ts
            ON voice_samples(character_id, ts DESC);

        CREATE TABLE IF NOT EXISTS habits (
            character_id TEXT PRIMARY KEY NOT NULL CHECK(character_id IN ('kira','ren','mika')),
            hour_buckets TEXT NOT NULL DEFAULT '[0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0]',
            messages INTEGER NOT NULL DEFAULT 0 CHECK(messages >= 0),
            chars INTEGER NOT NULL DEFAULT 0 CHECK(chars >= 0),
            first_seen INTEGER,
            distinct_days INTEGER NOT NULL DEFAULT 0 CHECK(distinct_days >= 0)
        );

        CREATE TABLE IF NOT EXISTS processed_messages (
            message_id TEXT PRIMARY KEY NOT NULL,
            character_id TEXT NOT NULL CHECK(character_id IN ('kira','ren','mika')),
            processed_at INTEGER NOT NULL
        );

        CREATE TABLE IF NOT EXISTS quarantine (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            character_id TEXT NOT NULL CHECK(character_id IN ('kira','ren','mika')),
            reason TEXT NOT NULL,
            payload TEXT NOT NULL,
            created_at INTEGER NOT NULL
        );
        CREATE INDEX IF NOT EXISTS quarantine_character_created
            ON quarantine(character_id, created_at DESC);

        -- Derived, rebuildable retrieval structures; never the source of truth.
        CREATE TABLE IF NOT EXISTS postings (
            term TEXT NOT NULL,
            fact_id TEXT NOT NULL REFERENCES facts(id) ON DELETE CASCADE,
            tf REAL NOT NULL CHECK(tf > 0),
            PRIMARY KEY(term, fact_id)
        );
        CREATE INDEX IF NOT EXISTS postings_fact ON postings(fact_id);
        CREATE TABLE IF NOT EXISTS doc_stats (
            fact_id TEXT PRIMARY KEY NOT NULL REFERENCES facts(id) ON DELETE CASCADE,
            len INTEGER NOT NULL CHECK(len >= 0)
        );
        CREATE TABLE IF NOT EXISTS term_stats (
            term TEXT PRIMARY KEY NOT NULL,
            df INTEGER NOT NULL CHECK(df >= 0)
        );
        CREATE TABLE IF NOT EXISTS vectors (
            fact_id TEXT NOT NULL REFERENCES facts(id) ON DELETE CASCADE,
            model_tag TEXT NOT NULL,
            dim INTEGER NOT NULL CHECK(dim > 0),
            blob BLOB NOT NULL,
            PRIMARY KEY(fact_id, model_tag)
        );
        CREATE TABLE IF NOT EXISTS embedding_indexes (
            model_tag TEXT PRIMARY KEY NOT NULL,
            version INTEGER NOT NULL,
            dims INTEGER NOT NULL CHECK(dims > 0),
            metadata TEXT NOT NULL DEFAULT '{}'
        );
        CREATE TABLE IF NOT EXISTS pending_vectors (
            fact_id TEXT NOT NULL REFERENCES facts(id) ON DELETE CASCADE,
            model_tag TEXT NOT NULL,
            queued_at INTEGER NOT NULL,
            PRIMARY KEY(fact_id, model_tag)
        );
        "
    )?;

    let stored_character: Option<String> = transaction
        .query_row("SELECT value FROM meta WHERE key='character_id'", [], |row| row.get(0))
        .optional()?;
    match stored_character {
        Some(actual) if actual != character_id.as_str() => {
            return Err(MemoryError::CharacterMismatch {
                expected: character_id.to_string(),
                actual,
            });
        }
        None if found == 0 => {
            let has_rows: bool = transaction.query_row(
                "SELECT EXISTS(
                    SELECT 1 FROM facts UNION ALL
                    SELECT 1 FROM evidence UNION ALL
                    SELECT 1 FROM summaries UNION ALL
                    SELECT 1 FROM voice_samples UNION ALL
                    SELECT 1 FROM habits UNION ALL
                    SELECT 1 FROM processed_messages UNION ALL
                    SELECT 1 FROM quarantine
                )",
                [],
                |row| row.get(0),
            )?;
            if has_rows {
                return Err(MemoryError::InvalidInput(
                    "unidentified memory database contains records and cannot be claimed",
                ));
            }
            transaction.execute(
                "INSERT INTO meta(key,value) VALUES('character_id',?1)",
                [character_id.as_str()],
            )?;
        }
        None => {
            return Err(MemoryError::InvalidInput(
                "initialized memory database is missing its character identity",
            ));
        }
        _ => {}
    }
    let stored_schema: Option<String> = transaction
        .query_row("SELECT value FROM meta WHERE key='schema_version'", [], |row| row.get(0))
        .optional()?;
    if let Some(value) = stored_schema {
        let version = value.parse::<i64>()
            .map_err(|_| MemoryError::InvalidInput("stored memory schema version is invalid"))?;
        if version > SCHEMA_VERSION {
            return Err(MemoryError::SchemaVersion { found: version, supported: SCHEMA_VERSION });
        }
        if version < SCHEMA_VERSION {
            transaction.execute(
                "UPDATE meta SET value=?1 WHERE key='schema_version'",
                [SCHEMA_VERSION.to_string()],
            )?;
        }
    } else {
        transaction.execute(
            "INSERT INTO meta(key,value) VALUES('schema_version',?1)",
            [SCHEMA_VERSION.to_string()],
        )?;
    }
    transaction.pragma_update(None, "user_version", SCHEMA_VERSION)?;
    transaction.commit()?;
    Ok(())
}
