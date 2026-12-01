use super::*;

pub(super) fn open_writer(path: &Path, character_id: &CharacterId) -> Result<Connection, MemoryError> {
    let mut connection = kira_core::sqlite::open_read_write_create(path)?;

    let version: i64 = connection.query_row("PRAGMA user_version", [], |row| row.get(0))?;
    if version > SCHEMA_VERSION {
        return Err(MemoryError::SchemaVersion { found: version, supported: SCHEMA_VERSION });
    }
    if version > 0 {
        // Verify identity before changing journal mode or otherwise mutating an
        // existing database. A valid database for another character is untouched.
        verify_integrity(&connection)?;
        verify_identity(&connection, character_id)?;
    } else {
        let existing_tables: i64 = connection.query_row(
            "SELECT COUNT(*) FROM sqlite_master WHERE type='table' AND name NOT LIKE 'sqlite_%'",
            [],
            |row| row.get(0),
        )?;
        if existing_tables != 0 {
            return Err(MemoryError::CorruptDatabase("unversioned database contains application tables".to_owned()));
        }
    }

    kira_core::sqlite::configure_wal(&connection)?;
    initialize_or_verify_schema(&mut connection, character_id)?;
    if version == 0 {
        verify_integrity(&connection)?;
    }
    verify_identity(&connection, character_id)?;
    Ok(connection)
}

pub(super) fn initialize_or_verify_schema(
    connection: &mut Connection,
    character_id: &CharacterId,
) -> Result<(), MemoryError> {
    let version: i64 = connection.query_row("PRAGMA user_version", [], |row| row.get(0))?;
    if version > SCHEMA_VERSION {
        return Err(MemoryError::SchemaVersion { found: version, supported: SCHEMA_VERSION });
    }
    if version == 0 {
        let existing_tables: i64 = connection.query_row(
            "SELECT COUNT(*) FROM sqlite_master WHERE type='table' AND name NOT LIKE 'sqlite_%'",
            [],
            |row| row.get(0),
        )?;
        if existing_tables != 0 {
            return Err(MemoryError::CorruptDatabase("unversioned database contains application tables".to_owned()));
        }
        let transaction = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
        transaction.execute_batch(
            "CREATE TABLE meta(key TEXT PRIMARY KEY NOT NULL, value TEXT NOT NULL);
             CREATE TABLE characters(character_id TEXT PRIMARY KEY NOT NULL);
             CREATE TABLE facts(
                id TEXT PRIMARY KEY NOT NULL,
                character_id TEXT NOT NULL CHECK(length(character_id)>0),
                subject TEXT NOT NULL,
                predicate TEXT NOT NULL,
                value TEXT NOT NULL,
                text TEXT NOT NULL,
                category TEXT NOT NULL CHECK(category IN ('permanent','temporary','event','unverified')),
                status TEXT NOT NULL CHECK(status IN ('active','superseded','uncertain','retracted')),
                tier TEXT NOT NULL CHECK(tier IN ('active','archive')),
                source_kind TEXT NOT NULL,
                valid_from INTEGER NOT NULL,
                valid_to INTEGER,
                supersedes TEXT NOT NULL DEFAULT '[]',
                legacy INTEGER NOT NULL DEFAULT 0 CHECK(legacy IN (0,1)),
                origin_key TEXT,
                created_at INTEGER NOT NULL,
                updated_at INTEGER NOT NULL,
                UNIQUE(character_id, id),
                UNIQUE(character_id, origin_key),
                FOREIGN KEY(character_id) REFERENCES characters(character_id)
             );
             CREATE INDEX facts_character_tier_updated ON facts(character_id, tier, updated_at DESC);
             CREATE INDEX facts_character_status ON facts(character_id, status);
             CREATE INDEX facts_character_predicate_status_created ON facts(character_id,predicate,status,created_at DESC);
             CREATE INDEX facts_character_subject_predicate_status_updated ON facts(character_id,subject,predicate,status,updated_at DESC);
             CREATE TABLE evidence(
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                character_id TEXT NOT NULL,
                fact_id TEXT NOT NULL,
                message_id TEXT,
                speaker TEXT NOT NULL,
                quote TEXT NOT NULL,
                created_at INTEGER NOT NULL,
                UNIQUE(character_id, fact_id, quote),
                FOREIGN KEY(character_id, fact_id) REFERENCES facts(character_id, id) ON DELETE CASCADE
             );
             CREATE INDEX evidence_character_message ON evidence(character_id, message_id);
             CREATE TABLE summaries(
                id TEXT PRIMARY KEY NOT NULL,
                character_id TEXT NOT NULL,
                text TEXT NOT NULL,
                ts INTEGER NOT NULL,
                count INTEGER NOT NULL CHECK(count>=0),
                source_ids TEXT NOT NULL,
                FOREIGN KEY(character_id) REFERENCES characters(character_id)
             );
             CREATE INDEX summaries_character_ts ON summaries(character_id, ts DESC);
             CREATE TABLE voice_samples(
                id TEXT PRIMARY KEY NOT NULL,
                character_id TEXT NOT NULL,
                text TEXT NOT NULL,
                ts INTEGER NOT NULL,
                FOREIGN KEY(character_id) REFERENCES characters(character_id)
             );
             CREATE INDEX voice_samples_character_ts ON voice_samples(character_id, ts DESC);
             CREATE TABLE habits(
                character_id TEXT PRIMARY KEY NOT NULL,
                hour_counts TEXT NOT NULL,
                messages INTEGER NOT NULL DEFAULT 0 CHECK(messages>=0),
                chars INTEGER NOT NULL DEFAULT 0 CHECK(chars>=0),
                first_seen INTEGER,
                first_seen_date TEXT,
                days TEXT NOT NULL DEFAULT '[]',
                FOREIGN KEY(character_id) REFERENCES characters(character_id)
             );
             CREATE TABLE processed_messages(
                character_id TEXT NOT NULL,
                message_id TEXT NOT NULL,
                processed_at INTEGER NOT NULL,
                PRIMARY KEY(character_id, message_id),
                FOREIGN KEY(character_id) REFERENCES characters(character_id)
             );
             CREATE TABLE quarantine(
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                character_id TEXT NOT NULL,
                reason TEXT NOT NULL,
                payload TEXT NOT NULL,
                created_at INTEGER NOT NULL,
                FOREIGN KEY(character_id) REFERENCES characters(character_id)
             );
             CREATE INDEX quarantine_character_created ON quarantine(character_id, created_at DESC);
             CREATE TABLE postings(
                character_id TEXT NOT NULL,
                term TEXT NOT NULL,
                fact_id TEXT NOT NULL,
                tf INTEGER NOT NULL CHECK(tf>0),
                PRIMARY KEY(character_id,term,fact_id),
                FOREIGN KEY(character_id,fact_id) REFERENCES facts(character_id,id) ON DELETE CASCADE
             );
             CREATE INDEX postings_lookup ON postings(character_id,term,fact_id);
             CREATE TABLE doc_stats(
                character_id TEXT NOT NULL,
                fact_id TEXT NOT NULL,
                len INTEGER NOT NULL CHECK(len>0),
                PRIMARY KEY(character_id,fact_id),
                FOREIGN KEY(character_id,fact_id) REFERENCES facts(character_id,id) ON DELETE CASCADE
             );
             CREATE TABLE term_stats(
                character_id TEXT NOT NULL,
                term TEXT NOT NULL,
                df INTEGER NOT NULL CHECK(df>0),
                PRIMARY KEY(character_id,term)
             );
             CREATE TABLE vectors(
                character_id TEXT NOT NULL,
                fact_id TEXT NOT NULL,
                model_tag TEXT NOT NULL,
                dim INTEGER NOT NULL CHECK(dim>0),
                quantized BLOB NOT NULL,
                scale REAL NOT NULL CHECK(scale>0),
                PRIMARY KEY(character_id,fact_id),
                FOREIGN KEY(character_id,fact_id) REFERENCES facts(character_id,id) ON DELETE CASCADE
             );
             CREATE INDEX vectors_contract ON vectors(character_id,model_tag,dim);
             CREATE TABLE embedding_indexes(
                character_id TEXT PRIMARY KEY NOT NULL,
                model_tag TEXT NOT NULL,
                dim INTEGER NOT NULL CHECK(dim>0),
                version INTEGER NOT NULL
             );
             CREATE TABLE pending_vectors(
                character_id TEXT NOT NULL,
                fact_id TEXT NOT NULL,
                queued_at INTEGER NOT NULL,
                attempts INTEGER NOT NULL DEFAULT 0,
                PRIMARY KEY(character_id,fact_id),
                FOREIGN KEY(character_id,fact_id) REFERENCES facts(character_id,id) ON DELETE CASCADE
             );
             CREATE INDEX pending_vectors_order ON pending_vectors(character_id,queued_at,fact_id);
",
        )?;
        transaction.execute(
            "INSERT INTO characters(character_id) VALUES(?1)",
            params![character_id.as_str()],
        )?;
        transaction.execute(
            "INSERT INTO meta(key, value) VALUES('character_id', ?1), ('schema_version', ?2), ('history_watermark', '0'), ('writer_cursor', '0'), ('migrated_from', ''), ('doc_count', '0'), ('total_doc_len', '0'), ('vector_count', '0')",
            params![character_id.as_str(), SCHEMA_VERSION.to_string()],
        )?;
        transaction.pragma_update(None, "user_version", SCHEMA_VERSION)?;
        transaction.commit()?;
    } else if version == 1 {
        let transaction = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
        transaction.execute_batch(
            "CREATE TABLE postings(
                character_id TEXT NOT NULL, term TEXT NOT NULL, fact_id TEXT NOT NULL,
                tf INTEGER NOT NULL CHECK(tf>0), PRIMARY KEY(character_id,term,fact_id),
                FOREIGN KEY(character_id,fact_id) REFERENCES facts(character_id,id) ON DELETE CASCADE
             );
             CREATE INDEX postings_lookup ON postings(character_id,term,fact_id);
             CREATE TABLE doc_stats(
                character_id TEXT NOT NULL, fact_id TEXT NOT NULL, len INTEGER NOT NULL CHECK(len>0),
                PRIMARY KEY(character_id,fact_id),
                FOREIGN KEY(character_id,fact_id) REFERENCES facts(character_id,id) ON DELETE CASCADE
             );
             CREATE TABLE term_stats(
                character_id TEXT NOT NULL, term TEXT NOT NULL, df INTEGER NOT NULL CHECK(df>0),
                PRIMARY KEY(character_id,term)
             );
             CREATE TABLE vectors(
                character_id TEXT NOT NULL, fact_id TEXT NOT NULL, model_tag TEXT NOT NULL,
                dim INTEGER NOT NULL CHECK(dim>0), quantized BLOB NOT NULL,
                scale REAL NOT NULL CHECK(scale>0), PRIMARY KEY(character_id,fact_id),
                FOREIGN KEY(character_id,fact_id) REFERENCES facts(character_id,id) ON DELETE CASCADE
             );
             CREATE INDEX vectors_contract ON vectors(character_id,model_tag,dim);
             CREATE TABLE embedding_indexes(
                character_id TEXT PRIMARY KEY NOT NULL, model_tag TEXT NOT NULL,
                dim INTEGER NOT NULL CHECK(dim>0), version INTEGER NOT NULL
             );
             CREATE TABLE pending_vectors(
                character_id TEXT NOT NULL, fact_id TEXT NOT NULL, queued_at INTEGER NOT NULL,
                attempts INTEGER NOT NULL DEFAULT 0, PRIMARY KEY(character_id,fact_id),
                FOREIGN KEY(character_id,fact_id) REFERENCES facts(character_id,id) ON DELETE CASCADE
             );
             CREATE INDEX pending_vectors_order ON pending_vectors(character_id,queued_at,fact_id);"
        )?;
        transaction.execute(
            "INSERT OR IGNORE INTO meta(key,value) VALUES
             ('doc_count','0'),('total_doc_len','0'),('vector_count','0')",
            [],
        )?;
        // Build the derived retrieval index before committing the schema version.
        // If rebuilding fails, SQLite rolls back both the schema change and metadata,
        // so the next open can safely retry the complete migration.
        crate::index::rebuild_index_tx(&transaction, character_id)?;
        transaction.execute(
            "UPDATE meta SET value=?1 WHERE key='schema_version'",
            params![SCHEMA_VERSION.to_string()],
        )?;
        transaction.pragma_update(None, "user_version", SCHEMA_VERSION)?;
        transaction.commit()?;
    } else if version < SCHEMA_VERSION {
        return Err(MemoryError::SchemaVersion { found: version, supported: SCHEMA_VERSION });
    }
    Ok(())
}
