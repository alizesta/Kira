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

pub(super) fn verify_integrity(connection: &Connection) -> Result<(), MemoryError> {
    kira_core::sqlite::verify_integrity(connection)?;
    Ok(())
}

pub(super) fn verify_identity(connection: &Connection, character_id: &CharacterId) -> Result<(), MemoryError> {
    kira_core::sqlite::verify_character_scope(connection, character_id)?;
    let contract = kira_core::sqlite::SchemaContract {
        supported_version: SCHEMA_VERSION,
        required_tables_at_current: &[
            "postings",
            "doc_stats",
            "term_stats",
            "vectors",
            "embedding_indexes",
            "pending_vectors",
        ],
        non_negative_meta_keys_at_current: &["doc_count", "total_doc_len", "vector_count"],
    };
    let version = kira_core::sqlite::verify_schema_contract(connection, &contract)?;
    if version == SCHEMA_VERSION {
        let actual_doc_count: i64 = connection.query_row(
            "SELECT COUNT(*) FROM doc_stats WHERE character_id=?1",
            params![character_id.as_str()],
            |row| row.get(0),
        )?;
        let actual_total_doc_len: i64 = connection.query_row(
            "SELECT COALESCE(SUM(len),0) FROM doc_stats WHERE character_id=?1",
            params![character_id.as_str()],
            |row| row.get(0),
        )?;
        let actual_vector_count: i64 = connection.query_row(
            "SELECT COUNT(*) FROM vectors WHERE character_id=?1",
            params![character_id.as_str()],
            |row| row.get(0),
        )?;
        let stored_doc_count: i64 = connection.query_row(
            "SELECT value FROM meta WHERE key='doc_count'",
            [],
            |row| row.get::<_, String>(0),
        )?.parse().map_err(|_| MemoryError::CorruptDatabase("invalid document count metadata".to_owned()))?;
        let stored_total_doc_len: i64 = connection.query_row(
            "SELECT value FROM meta WHERE key='total_doc_len'",
            [],
            |row| row.get::<_, String>(0),
        )?.parse().map_err(|_| MemoryError::CorruptDatabase("invalid document length metadata".to_owned()))?;
        let stored_vector_count: i64 = connection.query_row(
            "SELECT value FROM meta WHERE key='vector_count'",
            [],
            |row| row.get::<_, String>(0),
        )?.parse().map_err(|_| MemoryError::CorruptDatabase("invalid vector count metadata".to_owned()))?;
        if stored_doc_count != actual_doc_count
            || stored_total_doc_len != actual_total_doc_len
            || stored_vector_count != actual_vector_count
        {
            return Err(MemoryError::CorruptDatabase(
                "retrieval counters do not match their derived index rows".to_owned(),
            ));
        }
    }
    Ok(())
}

pub(super) fn map_fact(row: &rusqlite::Row<'_>) -> rusqlite::Result<FactRecord> {
    let id: String = row.get(0)?;
    let character_id: String = row.get(1)?;
    let scoped_character = CharacterId::new(character_id.clone())
        .map_err(|_| rusqlite::Error::InvalidQuery)?;
    let legacy: i64 = row.get(13)?;
    let encoded_supersedes: String = row.get(12)?;
    let superseded_ids: Vec<String> = serde_json::from_str(&encoded_supersedes)
        .map_err(|_| rusqlite::Error::InvalidQuery)?;
    let supersedes = superseded_ids.into_iter()
        .map(|value| FactId::parse(&scoped_character, value)
            .map(|fact_id| fact_id.to_string())
            .map_err(|_| rusqlite::Error::InvalidQuery))
        .collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(FactRecord {
        id: FactId::parse(&scoped_character, id)
            .map_err(|_| rusqlite::Error::InvalidQuery)?,
        character_id,
        subject: row.get(2)?,
        predicate: row.get(3)?,
        value: row.get(4)?,
        text: row.get(5)?,
        category: row.get(6)?,
        status: row.get(7)?,
        tier: row.get(8)?,
        source_kind: row.get(9)?,
        valid_from: row.get(10)?,
        valid_to: row.get(11)?,
        supersedes,
        legacy: legacy != 0,
        origin_key: row.get(14)?,
        created_at: row.get(15)?,
        updated_at: row.get(16)?,
    })
}

const FACT_SELECT: &str = "SELECT id, character_id, subject, predicate, value, text, category, status, tier, source_kind, valid_from, valid_to, supersedes, legacy, origin_key, created_at, updated_at FROM facts";

pub(crate) fn query_fact(
    connection: &Connection,
    character_id: &CharacterId,
    fact_id: &FactId,
) -> Result<Option<FactRecord>, MemoryError> {
    Ok(connection.query_row(
        &format!("{FACT_SELECT} WHERE character_id=?1 AND id=?2"),
        params![character_id.as_str(), fact_id.as_str()],
        map_fact,
    ).optional()?)
}

pub(crate) fn query_fact_by_origin(
    connection: &Connection,
    character_id: &CharacterId,
    origin_key: &str,
) -> Result<Option<FactRecord>, MemoryError> {
    Ok(connection.query_row(
        &format!("{FACT_SELECT} WHERE character_id=?1 AND origin_key=?2"),
        params![character_id.as_str(), origin_key],
        map_fact,
    ).optional()?)
}

pub(crate) fn insert_fact(
    transaction: &Transaction<'_>,
    character_id: &CharacterId,
    id: &FactId,
    draft: &FactDraft,
    now: i64,
) -> Result<(), MemoryError> {
    let supersedes = serde_json::to_string(&draft.supersedes)?;
    transaction.execute(
        "INSERT INTO facts(id, character_id, subject, predicate, value, text, category, status, tier, source_kind, valid_from, valid_to, supersedes, legacy, origin_key, created_at, updated_at) VALUES(?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?16)",
        params![
            id.as_str(), character_id.as_str(), draft.subject, draft.predicate,
            draft.value, draft.text, draft.category, draft.status, draft.tier,
            draft.source_kind, draft.valid_from, draft.valid_to,
            supersedes,
            if draft.legacy { 1_i64 } else { 0_i64 }, draft.origin_key, now
        ],
    )?;
    crate::index::refresh_fact(transaction, character_id, id.as_str())?;
    Ok(())
}

pub(crate) fn validate_supersedes(
    connection: &Connection,
    character_id: &CharacterId,
    supersedes: &[FactId],
    current_fact: Option<&FactId>,
) -> Result<(), MemoryError> {
    let mut seen = HashSet::new();
    for superseded in supersedes {
        if current_fact.is_some_and(|current| current == superseded)
            || !seen.insert(superseded.as_str())
        {
            return Err(MemoryError::InvalidInput("supersession references must be unique and non-self"));
        }
        let exists: bool = connection.query_row(
            "SELECT EXISTS(SELECT 1 FROM facts WHERE character_id=?1 AND id=?2)",
            params![character_id.as_str(), superseded.as_str()],
            |row| row.get(0),
        )?;
        if !exists {
            return Err(MemoryError::FactNotFound(superseded.to_string()));
        }
    }
    Ok(())
}

pub(super) fn valid_day_key(value: &str) -> bool {
    let bytes = value.as_bytes();
    bytes.len() == 10
        && bytes[4] == b'-'
        && bytes[7] == b'-'
        && bytes.iter().enumerate().all(|(index, byte)| {
            index == 4 || index == 7 || byte.is_ascii_digit()
        })
}

pub(super) fn validate_fact_draft(draft: &FactDraft) -> Result<(), MemoryError> {
    if draft.subject.trim().is_empty()
        || draft.predicate.trim().is_empty()
        || draft.value.trim().is_empty()
        || draft.text.trim().is_empty()
        || draft.source_kind.trim().is_empty()
    {
        return Err(MemoryError::InvalidInput("fact fields must be non-empty"));
    }
    if !matches!(draft.category.as_str(), "permanent" | "temporary" | "event" | "unverified") {
        return Err(MemoryError::InvalidInput("unsupported fact category"));
    }
    if !matches!(draft.status.as_str(), "active" | "superseded" | "uncertain" | "retracted") {
        return Err(MemoryError::InvalidInput("unsupported fact status"));
    }
    if !matches!(draft.tier.as_str(), "active" | "archive") {
        return Err(MemoryError::InvalidInput("unsupported fact tier"));
    }
    if draft.valid_from < 0 || draft.valid_to.is_some_and(|end| end < 0) {
        return Err(MemoryError::InvalidInput("fact validity timestamps must be non-negative"));
    }
    if draft.origin_key.as_ref().is_some_and(|key| key.trim().is_empty()) {
        return Err(MemoryError::InvalidInput("origin key must be non-empty when supplied"));
    }
    Ok(())
}

pub(super) fn is_corruption(error: &MemoryError) -> bool {
    match error {
        MemoryError::CorruptDatabase(_) => true,
        MemoryError::Sqlite(rusqlite::Error::SqliteFailure(code, _)) => {
            matches!(
                code.code,
                rusqlite::ErrorCode::DatabaseCorrupt | rusqlite::ErrorCode::NotADatabase
            )
        }
        _ => false,
    }
}

pub(super) fn preserve_damaged_database(path: &Path) -> Result<(), MemoryError> {
    kira_core::sqlite::preserve_corrupt_file(path)?;
    Ok(())
}

pub(super) fn memory_error_to_core(error: MemoryError) -> kira_core::CoreError {
    match error {
        MemoryError::CharacterMismatch { expected, actual } => {
            kira_core::CoreError::CharacterMismatch { expected, actual }
        }
        MemoryError::SchemaVersion { found, supported } => {
            kira_core::CoreError::SchemaVersion { found, supported }
        }
        MemoryError::CorruptDatabase(message) => kira_core::CoreError::Integrity(message),
        MemoryError::Sqlite(error) => kira_core::CoreError::Sqlite(error),
        MemoryError::Io(error) => kira_core::CoreError::Io(error),
        other => kira_core::CoreError::Integrity(other.to_string()),
    }
}

pub(super) fn validate_memory_database(
    connection: &Connection,
    character_id: &CharacterId,
) -> Result<(), kira_core::CoreError> {
    verify_integrity(connection).map_err(memory_error_to_core)?;
    verify_identity(connection, character_id).map_err(memory_error_to_core)
}

pub(super) fn restore_backup_file(
    directory: &Path,
    database_path: &Path,
    character_id: &CharacterId,
) -> Result<(), MemoryError> {
    kira_core::sqlite::restore_latest_backup(
        directory,
        database_path,
        "memory.backup.",
        ".sqlite3",
        |connection| validate_memory_database(connection, character_id),
    )
    .map(|_| ())
    .map_err(|error| match error {
        kira_core::CoreError::Integrity(message)
            if message == "no verified backup is available" =>
        {
            MemoryError::RecoveryUnavailable(message)
        }
        other => MemoryError::from(other),
    })
}

pub(super) fn create_verified_backup(
    source: &Connection,
    directory: &Path,
    character_id: &CharacterId,
) -> Result<PathBuf, MemoryError> {
    Ok(kira_core::sqlite::create_rotating_backup(
        source,
        directory,
        "memory.backup.",
        ".sqlite3",
        BACKUP_RETENTION,
        |connection| validate_memory_database(connection, character_id),
    )?)
}

pub(super) fn unique_stamp() -> String {
    kira_core::sqlite::unique_file_stamp()
}

