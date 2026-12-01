//! Character-scoped SQLite store, transactional primitives, and verified recovery.
use crate::{CharacterId, FactId, MemoryError};
use rusqlite::{
    backup::Backup,
    params, Connection, OpenFlags, OptionalExtension, Transaction, TransactionBehavior,
};
use std::{
    collections::HashSet,
    fs::{self, File},
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicU64, Ordering},
        Mutex,
    },
    ops::Deref,
    mem::ManuallyDrop,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

pub const SCHEMA_VERSION: i64 = 2;
const BUSY_TIMEOUT: Duration = Duration::from_secs(5);
const BACKUP_RETENTION: usize = 3;
const READ_CONNECTION_POOL_CAPACITY: usize = 4;
static FILE_SEQUENCE: AtomicU64 = AtomicU64::new(0);

#[derive(Clone, Debug)]
pub struct FactDraft {
    pub subject: String,
    pub predicate: String,
    pub value: String,
    pub text: String,
    pub category: String,
    pub status: String,
    pub tier: String,
    pub source_kind: String,
    pub valid_from: i64,
    pub valid_to: Option<i64>,
    pub supersedes: Vec<FactId>,
    pub legacy: bool,
    pub origin_key: Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct FactRecord {
    pub id: FactId,
    pub character_id: String,
    pub subject: String,
    pub predicate: String,
    pub value: String,
    pub text: String,
    pub category: String,
    pub status: String,
    pub tier: String,
    pub source_kind: String,
    pub valid_from: i64,
    pub valid_to: Option<i64>,
    pub supersedes: Vec<String>,
    pub legacy: bool,
    pub origin_key: Option<String>,
    pub created_at: i64,
    pub updated_at: i64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct SummaryRecord {
    pub id: String,
    pub text: String,
    pub ts: i64,
    pub count: i64,
    pub source_ids: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct VoiceSampleRecord {
    pub id: String,
    pub text: String,
    pub ts: i64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct HabitRecord {
    pub hour_counts: Vec<u64>,
    pub messages: u64,
    pub chars: u64,
    pub first_seen: Option<i64>,
    pub first_seen_date: Option<String>,
    pub days: Vec<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct EvidenceRecord {
    pub id: i64,
    pub fact_id: String,
    pub message_id: Option<String>,
    pub speaker: String,
    pub quote: String,
    pub created_at: i64,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct MemoryCounts {
    pub active_facts: usize,
    pub archived_facts: usize,
    pub superseded_facts: usize,
    pub uncertain_facts: usize,
    pub summaries: usize,
    pub voice_samples: usize,
    pub habits_messages: u64,
    pub quarantine_items: usize,
}

pub struct MemoryStore {
    character_id: CharacterId,
    directory: PathBuf,
    database_path: PathBuf,
    writer: Mutex<Connection>,
    readers: Mutex<Vec<Connection>>,
    vector_index: Mutex<Option<crate::vectors::FlatVectorIndex>>,
}

struct ReaderConnection<'a> {
    connection: ManuallyDrop<Connection>,
    pool: &'a Mutex<Vec<Connection>>,
}

impl Deref for ReaderConnection<'_> {
    type Target = Connection;
    fn deref(&self) -> &Self::Target {
        &*self.connection
    }
}

impl Drop for ReaderConnection<'_> {
    fn drop(&mut self) {
        // SAFETY: the lease owns exactly one initialized connection; ManuallyDrop
        // prevents automatic destruction, and Drop takes that ownership once.
        let connection = unsafe { ManuallyDrop::take(&mut self.connection) };
        if let Ok(mut pool) = self.pool.lock() {
            if pool.len() < READ_CONNECTION_POOL_CAPACITY {
                pool.push(connection);
            }
        }
    }
}

impl MemoryStore {
    /// Open one character's database. A database carrying another character's
    /// identity is always rejected; it is never moved or silently repaired.
    pub fn open(data_dir: impl AsRef<Path>, character_id: &CharacterId) -> Result<Self, MemoryError> {
        if !matches!(character_id.as_str(), "kira" | "ren" | "mika") {
            return Err(MemoryError::InvalidCharacterId(character_id.as_str().to_owned()));
        }
        let directory = data_dir.as_ref().join("memory_v2").join(character_id.as_str());
        fs::create_dir_all(&directory)?;
        let database_path = directory.join("memory.sqlite3");

        if database_path.exists() {
            match open_writer(&database_path, character_id) {
                Ok(connection) => {
                    return Ok(Self {
                        character_id: character_id.clone(),
                        directory,
                        database_path,
                        writer: Mutex::new(connection),
                        readers: Mutex::new(Vec::new()),
                        vector_index: Mutex::new(None),
                    });
                }
                Err(error) if is_corruption(&error) => {
                    preserve_damaged_database(&database_path)?;
                    restore_backup_file(&directory, &database_path, character_id)?;
                }
                Err(error) => return Err(error),
            }
        } else if !backup_candidates(&directory)?.is_empty() {
            // If backup files exist but none verify, fail closed instead of
            // silently creating an empty store and hiding recoverable data.
            restore_backup_file(&directory, &database_path, character_id)?;
        }

        let connection = open_writer(&database_path, character_id)?;
        Ok(Self {
            character_id: character_id.clone(),
            directory,
            database_path,
            writer: Mutex::new(connection),
            readers: Mutex::new(Vec::new()),
            vector_index: Mutex::new(None),
        })
    }

    pub fn database_path(&self, character_id: &CharacterId) -> Result<&Path, MemoryError> {
        self.ensure_scope(character_id)?;
        Ok(&self.database_path)
    }

    /// Insert a fact in one IMMEDIATE transaction. A repeated origin_key is
    /// idempotent and returns the already-imported row without changing its ID.
    pub fn create_fact(
        &self,
        character_id: &CharacterId,
        draft: &FactDraft,
        now: i64,
    ) -> Result<FactRecord, MemoryError> {
        self.ensure_scope(character_id)?;
        validate_fact_draft(draft)?;
        if now < 0 {
            return Err(MemoryError::InvalidInput("fact timestamp must be non-negative"));
        }
        let mut connection = self.lock_writer()?;
        let transaction = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
        if let Some(origin_key) = draft.origin_key.as_deref() {
            if let Some(existing) = query_fact_by_origin(&transaction, character_id, origin_key)? {
                transaction.commit()?;
                return Ok(existing);
            }
        }
        let id = FactId::generate(character_id);
        validate_supersedes(&transaction, character_id, &draft.supersedes, None)?;
        insert_fact(&transaction, character_id, &id, draft, now)?;
        let record = query_fact(&transaction, character_id, &id)?
            .ok_or_else(|| MemoryError::CorruptDatabase("inserted fact could not be read back".to_owned()))?;
        transaction.commit()?;
        Ok(record)
    }

    /// Read one fact through a verified, pooled read-only WAL connection.
    pub fn get_fact(
        &self,
        character_id: &CharacterId,
        fact_id: &FactId,
    ) -> Result<Option<FactRecord>, MemoryError> {
        self.ensure_scope(character_id)?;
        let connection = self.open_reader(character_id)?;
        query_fact(&connection, character_id, fact_id)
    }

    /// Return the current certain, non-expired value for a single-valued predicate.
    pub fn current_value(
        &self,
        character_id: &CharacterId,
        subject: &str,
        predicate: &str,
        now: i64,
    ) -> Result<Option<String>, MemoryError> {
        self.ensure_scope(character_id)?;
        if now < 0 || subject.trim().is_empty() || predicate.trim().is_empty() {
            return Err(MemoryError::InvalidInput("current-value lookup arguments are invalid"));
        }
        let connection = self.open_reader(character_id)?;
        Ok(connection.query_row(
            "SELECT value FROM facts WHERE character_id=?1 AND subject=?2 AND predicate=?3
             AND tier='active' AND status='active' AND valid_from<=?4 AND (valid_to IS NULL OR valid_to>?4)
             ORDER BY created_at DESC, id LIMIT 1",
            params![character_id.as_str(), subject, predicate, now],
            |row| row.get(0),
        ).optional()?)
    }

    pub fn list_facts(
        &self,
        character_id: &CharacterId,
        include_archived: bool,
        limit: usize,
    ) -> Result<Vec<FactRecord>, MemoryError> {
        self.ensure_scope(character_id)?;
        let connection = self.open_reader(character_id)?;
        let limit = limit.clamp(1, 10_000) as i64;
        let sql = if include_archived {
            "SELECT id, character_id, subject, predicate, value, text, category, status, tier, source_kind, valid_from, valid_to, supersedes, legacy, origin_key, created_at, updated_at FROM facts WHERE character_id=?1 ORDER BY updated_at DESC, id LIMIT ?2"
        } else {
            "SELECT id, character_id, subject, predicate, value, text, category, status, tier, source_kind, valid_from, valid_to, supersedes, legacy, origin_key, created_at, updated_at FROM facts WHERE character_id=?1 AND tier='active' ORDER BY updated_at DESC, id LIMIT ?2"
        };
        let mut statement = connection.prepare(sql)?;
        let rows = statement.query_map(params![character_id.as_str(), limit], map_fact)?;
        let mut facts = Vec::new();
        for row in rows {
            facts.push(row?);
        }
        Ok(facts)
    }

    /// Retrieve current facts using the persistent inverted index. No corpus scan occurs.
    pub fn retrieve(
        &self,
        character_id: &CharacterId,
        query: &str,
        limit: usize,
        now: i64,
        term_df_cap: usize,
    ) -> Result<Vec<crate::retrieve::RetrievedFact>, MemoryError> {
        self.ensure_scope(character_id)?;
        let connection = self.open_reader(character_id)?;
        crate::retrieve::retrieve_lexical(&connection, character_id, query, limit, now, term_df_cap)
    }

    /// Hybrid retrieval with candidate-restricted vector similarity and RRF.
    pub fn retrieve_hybrid(
        &self,
        character_id: &CharacterId,
        query: &str,
        query_vector: Option<&[f32]>,
        model_tag: Option<&str>,
        index_version: u32,
        limit: usize,
        now: i64,
        term_df_cap: usize,
        flat_index_cap: usize,
    ) -> Result<Vec<crate::retrieve::RetrievedFact>, MemoryError> {
        self.ensure_scope(character_id)?;
        if query_vector.is_none() {
            let connection = self.open_reader(character_id)?;
            let mut unused_cache = None;
            return crate::retrieve::retrieve_hybrid_cached(
                &connection, character_id, query, query_vector, model_tag, index_version,
                limit, now, term_df_cap, flat_index_cap, &mut unused_cache,
            );
        }
        let mut cached = self.vector_index.lock().map_err(|_| MemoryError::LockPoisoned)?;
        let connection = self.open_reader(character_id)?;
        crate::retrieve::retrieve_hybrid_cached(
            &connection, character_id, query, query_vector, model_tag, index_version,
            limit, now, term_df_cap, flat_index_cap, &mut cached,
        )
    }

    /// Rebuild disposable lexical postings from authoritative facts in one transaction.
    pub fn rebuild_index(&self, character_id: &CharacterId) -> Result<usize, MemoryError> {
        self.ensure_scope(character_id)?;
        let mut connection = self.lock_writer()?;
        let transaction = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let count = crate::index::rebuild_index_tx(&transaction, character_id)?;
        transaction.commit()?;
        Ok(count)
    }

    /// Return a bounded batch for Python-side embedding generation.
    pub fn pending_vector_batch(
        &self,
        character_id: &CharacterId,
        limit: usize,
    ) -> Result<Vec<crate::vectors::PendingVector>, MemoryError> {
        self.ensure_scope(character_id)?;
        let connection = self.open_reader(character_id)?;
        let mut statement = connection.prepare(
            "SELECT p.fact_id,f.text || ' ' || f.value FROM pending_vectors p
             JOIN facts f ON f.character_id=p.character_id AND f.id=p.fact_id
             WHERE p.character_id=?1 AND f.tier='active' AND f.status IN ('active','uncertain')
             ORDER BY p.queued_at,p.fact_id LIMIT ?2",
        )?;
        let rows = statement.query_map(
            params![character_id.as_str(), limit.clamp(1, 512) as i64],
            |row| Ok(crate::vectors::PendingVector { fact_id: row.get(0)?, text: row.get(1)? }),
        )?;
        let mut batch = Vec::new();
        for row in rows { batch.push(row?); }
        Ok(batch)
    }

    /// Persist one provider-generated vector. A contract change invalidates only
    /// derived vectors/index metadata and requeues active facts; facts/evidence stay intact.
    pub fn save_vector(
        &self,
        character_id: &CharacterId,
        fact_id: &FactId,
        model_tag: &str,
        index_version: u32,
        values: &[f32],
        now: i64,
    ) -> Result<(), MemoryError> {
        self.ensure_scope(character_id)?;
        if model_tag.trim().is_empty() || values.is_empty() || values.len() > 65_536
            || values.iter().any(|value| !value.is_finite()) || now < 0
        {
            return Err(MemoryError::InvalidInput("vector contract or values are invalid"));
        }
        let quantized = crate::vectors::QuantizedVector::from_f32(values)
            .ok_or(MemoryError::InvalidInput("vector cannot be quantized"))?;
        let dimensions = values.len() as i64;
        let mut connection = self.lock_writer()?;
        let transaction = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let existing: Option<(String, i64, i64)> = transaction.query_row(
            "SELECT model_tag,dim,version FROM embedding_indexes WHERE character_id=?1",
            params![character_id.as_str()],
            |row| Ok((row.get(0)?,row.get(1)?,row.get(2)?)),
        ).optional()?;
        let contract_changed = existing.as_ref().is_some_and(|(tag,dim,version)| {
            tag != model_tag || *dim != dimensions || *version != i64::from(index_version)
        });
        if contract_changed {
            transaction.execute("DELETE FROM vectors WHERE character_id=?1", params![character_id.as_str()])?;
            transaction.execute("UPDATE meta SET value='0' WHERE key='vector_count'", [])?;
            transaction.execute("DELETE FROM embedding_indexes WHERE character_id=?1", params![character_id.as_str()])?;
            transaction.execute(
                "INSERT OR IGNORE INTO pending_vectors(character_id,fact_id,queued_at,attempts)
                 SELECT character_id,id,?2,0 FROM facts
                 WHERE character_id=?1 AND tier='active' AND status IN ('active','uncertain')",
                params![character_id.as_str(), now],
            )?;
        }
        transaction.execute(
            "INSERT INTO embedding_indexes(character_id,model_tag,dim,version) VALUES(?1,?2,?3,?4)
             ON CONFLICT(character_id) DO UPDATE SET model_tag=excluded.model_tag,dim=excluded.dim,version=excluded.version",
            params![character_id.as_str(), model_tag, dimensions, i64::from(index_version)],
        )?;
        let exists: bool = transaction.query_row(
            "SELECT EXISTS(SELECT 1 FROM facts WHERE character_id=?1 AND id=?2 AND tier='active' AND status IN ('active','uncertain'))",
            params![character_id.as_str(), fact_id.as_str()],
            |row| row.get(0),
        )?;
        if !exists {
            return Err(MemoryError::FactNotFound(fact_id.to_string()));
        }
        let vector_exists: bool = transaction.query_row(
            "SELECT EXISTS(SELECT 1 FROM vectors WHERE character_id=?1 AND fact_id=?2)",
            params![character_id.as_str(), fact_id.as_str()],
            |row| row.get(0),
        )?;
        transaction.execute(
            "INSERT INTO vectors(character_id,fact_id,model_tag,dim,quantized,scale) VALUES(?1,?2,?3,?4,?5,?6)
             ON CONFLICT(character_id,fact_id) DO UPDATE SET model_tag=excluded.model_tag,dim=excluded.dim,quantized=excluded.quantized,scale=excluded.scale",
            params![character_id.as_str(), fact_id.as_str(), model_tag, dimensions, quantized.to_bytes(), f64::from(quantized.scale)],
        )?;
        if !vector_exists {
            crate::index::adjust_vector_count(&transaction, 1)?;
        }
        transaction.execute(
            "DELETE FROM pending_vectors WHERE character_id=?1 AND fact_id=?2",
            params![character_id.as_str(), fact_id.as_str()],
        )?;
        transaction.commit()?;
        *self.vector_index.lock().map_err(|_| MemoryError::LockPoisoned)? = None;
        Ok(())
    }

    /// Similarity is restricted to supplied lexical candidates when the corpus exceeds
    /// the in-memory flat-index cap; smaller corpora use a quantized in-process flat index.
    pub fn semantic_search(
        &self,
        character_id: &CharacterId,
        model_tag: &str,
        index_version: u32,
        query: &[f32],
        candidates: &[String],
        flat_index_cap: usize,
        limit: usize,
    ) -> Result<Vec<(String, f32)>, MemoryError> {
        self.ensure_scope(character_id)?;
        if query.is_empty() || query.iter().any(|value| !value.is_finite()) || candidates.is_empty() {
            return Ok(Vec::new());
        }
        let connection = self.open_reader(character_id)?;
        let contract: Option<(String,i64,i64)> = connection.query_row(
            "SELECT model_tag,dim,version FROM embedding_indexes WHERE character_id=?1",
            params![character_id.as_str()],
            |row| Ok((row.get(0)?,row.get(1)?,row.get(2)?)),
        ).optional()?;
        let Some((tag,dim,version)) = contract else { return Ok(Vec::new()); };
        if tag != model_tag || dim != query.len() as i64 || version != i64::from(index_version) {
            return Ok(Vec::new());
        }
        let count: i64 = connection.query_row(
            "SELECT value FROM meta WHERE key='vector_count'",
            [],
            |row| row.get::<_, String>(0),
        )?.parse().map_err(|_| MemoryError::CorruptDatabase("invalid vector count metadata".to_owned()))?;
        if count < 0 {
            return Err(MemoryError::CorruptDatabase("negative vector count metadata".to_owned()));
        }
        let allowed: HashSet<String> = candidates.iter().cloned().collect();
        if count as usize <= flat_index_cap.max(1) {
            let contract = crate::vectors::VectorContract {
                model_tag: tag,
                dimensions: dim as usize,
                index_version,
            };
            let mut cached = self.vector_index.lock().map_err(|_| MemoryError::LockPoisoned)?;
            if cached.as_ref().is_none_or(|index| index.contract() != &contract) {
                let mut index = crate::vectors::FlatVectorIndex::new(contract, flat_index_cap.max(1));
                let mut statement = connection.prepare(
                    "SELECT fact_id,quantized,scale FROM vectors WHERE character_id=?1 AND model_tag=?2 AND dim=?3",
                )?;
                let rows = statement.query_map(params![character_id.as_str(), model_tag, dim], |row| {
                    Ok((row.get::<_,String>(0)?,row.get::<_,Vec<u8>>(1)?,row.get::<_,f32>(2)?))
                })?;
                for row in rows {
                    let (id,bytes,scale)=row?;
                    if let Some(vector)=crate::vectors::QuantizedVector::from_bytes(&bytes,scale) {
                        let _ = index.insert(id,vector);
                    }
                }
                *cached = Some(index);
            }
            return Ok(cached.as_ref().map(|index| index.search(query,Some(&allowed),limit.max(1))).unwrap_or_default());
        }
        let mut scores = Vec::new();
        for chunk in candidates.chunks(400) {
            let placeholders = (0..chunk.len()).map(|index| format!("?{}", index + 4)).collect::<Vec<_>>().join(",");
            let sql = format!(
                "SELECT fact_id,quantized,scale FROM vectors
                 WHERE character_id=?1 AND model_tag=?2 AND dim=?3 AND fact_id IN ({placeholders})"
            );
            let mut values: Vec<rusqlite::types::Value> = Vec::with_capacity(chunk.len() + 3);
            values.push(character_id.as_str().into());
            values.push(model_tag.into());
            values.push(dim.into());
            values.extend(chunk.iter().cloned().map(Into::into));
            let mut statement = connection.prepare(&sql)?;
            let rows = statement.query_map(rusqlite::params_from_iter(values), |row| {
                Ok((row.get::<_,String>(0)?,row.get::<_,Vec<u8>>(1)?,row.get::<_,f32>(2)?))
            })?;
            for row in rows {
                let (id,bytes,scale)=row?;
                if let Some(vector)=crate::vectors::QuantizedVector::from_bytes(&bytes,scale) {
                    if let Some(score)=vector.cosine(query) { scores.push((id,score)); }
                }
            }
        }
        scores.sort_by(|left,right| right.1.total_cmp(&left.1).then_with(||left.0.cmp(&right.0)));
        scores.truncate(limit.max(1));
        Ok(scores)
    }

    /// Update mutable fact content while retaining the caller-supplied stable ID.
    pub fn update_fact(
        &self,
        character_id: &CharacterId,
        fact_id: &FactId,
        draft: &FactDraft,
        now: i64,
    ) -> Result<FactRecord, MemoryError> {
        self.ensure_scope(character_id)?;
        validate_fact_draft(draft)?;
        if now < 0 {
            return Err(MemoryError::InvalidInput("fact timestamp must be non-negative"));
        }
        let mut connection = self.lock_writer()?;
        let transaction = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
        validate_supersedes(&transaction, character_id, &draft.supersedes, Some(fact_id))?;
        let supersedes = serde_json::to_string(&draft.supersedes)?;
        let changed = transaction.execute(
            "UPDATE facts SET subject=?3, predicate=?4, value=?5, text=?6, category=?7, status=?8, tier=?9, source_kind=?10, valid_from=?11, valid_to=?12, supersedes=?13, legacy=?14, origin_key=?15, updated_at=?16 WHERE character_id=?1 AND id=?2",
            params![
                character_id.as_str(), fact_id.as_str(), draft.subject, draft.predicate,
                draft.value, draft.text, draft.category, draft.status, draft.tier,
                draft.source_kind, draft.valid_from, draft.valid_to,
                supersedes,
                if draft.legacy { 1_i64 } else { 0_i64 }, draft.origin_key, now
            ],
        )?;
        if changed == 0 {
            return Err(MemoryError::FactNotFound(fact_id.to_string()));
        }
        let record = query_fact(&transaction, character_id, fact_id)?
            .ok_or_else(|| MemoryError::FactNotFound(fact_id.to_string()))?;
        crate::index::refresh_fact(&transaction, character_id, fact_id.as_str())?;
        transaction.commit()?;
        *self.vector_index.lock().map_err(|_| MemoryError::LockPoisoned)? = None;
        Ok(record)
    }

    /// Edit a memory-window fact without changing its stable ID. Old citations are
    /// cleared because an edited claim must not retain provenance it no longer has.
    pub fn edit_fact_text(
        &self,
        character_id: &CharacterId,
        fact_id: &FactId,
        text: &str,
        now: i64,
    ) -> Result<FactRecord, MemoryError> {
        self.ensure_scope(character_id)?;
        let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
        if text.chars().count() < 2 || text.chars().count() > 200 || now < 0 {
            return Err(MemoryError::InvalidInput("edited memory text or timestamp is invalid"));
        }
        let mut connection = self.lock_writer()?;
        let transaction = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let changed = transaction.execute(
            "UPDATE facts SET text=?3,value=?3,source_kind='manual',updated_at=?4 WHERE character_id=?1 AND id=?2",
            params![character_id.as_str(), fact_id.as_str(), text, now],
        )?;
        if changed == 0 { return Err(MemoryError::FactNotFound(fact_id.to_string())); }
        transaction.execute(
            "DELETE FROM evidence WHERE character_id=?1 AND fact_id=?2",
            params![character_id.as_str(), fact_id.as_str()],
        )?;
        crate::index::refresh_fact(&transaction, character_id, fact_id.as_str())?;
        let record = query_fact(&transaction, character_id, fact_id)?
            .ok_or_else(|| MemoryError::FactNotFound(fact_id.to_string()))?;
        transaction.commit()?;
        *self.vector_index.lock().map_err(|_| MemoryError::LockPoisoned)? = None;
        Ok(record)
    }

    pub fn delete_fact(
        &self,
        character_id: &CharacterId,
        fact_id: &FactId,
    ) -> Result<bool, MemoryError> {
        self.ensure_scope(character_id)?;
        let mut connection = self.lock_writer()?;
        let transaction = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let mut statement = transaction.prepare(
            "SELECT id, supersedes FROM facts WHERE character_id=?1 AND id<>?2",
        )?;
        let rows = statement.query_map(
            params![character_id.as_str(), fact_id.as_str()],
            |row| Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?)),
        )?;
        let mut replacements = Vec::new();
        for row in rows {
            let (id, encoded) = row?;
            let mut ids: Vec<String> = serde_json::from_str(&encoded)?;
            let previous_len = ids.len();
            ids.retain(|saved| saved != fact_id.as_str());
            if ids.len() != previous_len {
                replacements.push((id, serde_json::to_string(&ids)?));
            }
        }
        drop(statement);
        for (id, encoded) in replacements {
            transaction.execute(
                "UPDATE facts SET supersedes=?3 WHERE character_id=?1 AND id=?2",
                params![character_id.as_str(), id, encoded],
            )?;
        }
        crate::index::remove_fact(&transaction, character_id, fact_id.as_str())?;
        let changed = transaction.execute(
            "DELETE FROM facts WHERE character_id=?1 AND id=?2",
            params![character_id.as_str(), fact_id.as_str()],
        )?;
        transaction.commit()?;
        *self.vector_index.lock().map_err(|_| MemoryError::LockPoisoned)? = None;
        Ok(changed != 0)
    }

    /// Add evidence for a fact. The caller (Task 2 ingestion policy) is
    /// responsible for quote-substring validation before invoking this primitive.
    pub fn add_evidence(
        &self,
        character_id: &CharacterId,
        fact_id: &FactId,
        message_id: Option<&str>,
        speaker: &str,
        quote: &str,
        created_at: i64,
    ) -> Result<bool, MemoryError> {
        self.ensure_scope(character_id)?;
        if message_id.is_some_and(|value| value.trim().is_empty())
            || speaker.trim().is_empty()
            || quote.trim().is_empty()
            || created_at < 0
        {
            return Err(MemoryError::InvalidInput("evidence fields and timestamp must be valid"));
        }
        let mut connection = self.lock_writer()?;
        let transaction = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let changed = transaction.execute(
            "INSERT OR IGNORE INTO evidence(character_id, fact_id, message_id, speaker, quote, created_at) VALUES(?1, ?2, ?3, ?4, ?5, ?6)",
            params![character_id.as_str(), fact_id.as_str(), message_id, speaker, quote, created_at],
        )?;
        if changed > 0 {
            crate::index::refresh_fact(&transaction, character_id, fact_id.as_str())?;
        }
        transaction.commit()?;
        Ok(changed != 0)
    }

    pub fn evidence_count(&self, character_id: &CharacterId) -> Result<usize, MemoryError> {
        self.ensure_scope(character_id)?;
        let connection = self.open_reader(character_id)?;
        let count: i64 = connection.query_row(
            "SELECT COUNT(*) FROM evidence WHERE character_id=?1",
            params![character_id.as_str()],
            |row| row.get(0),
        )?;
        if count < 0 {
            return Err(MemoryError::CorruptDatabase("negative evidence count".to_owned()));
        }
        Ok(count as usize)
    }

    pub fn evidence_for_fact(
        &self,
        character_id: &CharacterId,
        fact_id: &FactId,
    ) -> Result<Vec<EvidenceRecord>, MemoryError> {
        self.ensure_scope(character_id)?;
        let connection = self.open_reader(character_id)?;
        let mut statement = connection.prepare(
            "SELECT id, fact_id, message_id, speaker, quote, created_at FROM evidence WHERE character_id=?1 AND fact_id=?2 ORDER BY id",
        )?;
        let rows = statement.query_map(params![character_id.as_str(), fact_id.as_str()], |row| {
            Ok(EvidenceRecord {
                id: row.get(0)?,
                fact_id: row.get(1)?,
                message_id: row.get(2)?,
                speaker: row.get(3)?,
                quote: row.get(4)?,
                created_at: row.get(5)?,
            })
        })?;
        let mut records = Vec::new();
        for row in rows {
            records.push(row?);
        }
        Ok(records)
    }

    pub fn put_summary(
        &self,
        character_id: &CharacterId,
        summary: &SummaryRecord,
    ) -> Result<(), MemoryError> {
        self.ensure_scope(character_id)?;
        if summary.id.trim().is_empty() || summary.text.trim().is_empty() || summary.count < 0 || summary.ts < 0 {
            return Err(MemoryError::InvalidInput("summary fields are invalid"));
        }
        let source_ids: serde_json::Value = serde_json::from_str(&summary.source_ids)?;
        if !source_ids.is_array() {
            return Err(MemoryError::InvalidInput("summary source_ids must be a JSON array"));
        }
        let mut connection = self.lock_writer()?;
        let transaction = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let changed = transaction.execute(
            "INSERT INTO summaries(id, character_id, text, ts, count, source_ids) VALUES(?1, ?2, ?3, ?4, ?5, ?6) ON CONFLICT(id) DO UPDATE SET text=excluded.text, ts=excluded.ts, count=excluded.count, source_ids=excluded.source_ids WHERE summaries.character_id=excluded.character_id",
            params![summary.id, character_id.as_str(), summary.text, summary.ts, summary.count, summary.source_ids],
        )?;
        if changed == 0 {
            return Err(MemoryError::InvalidInput("summary ID belongs to another character"));
        }
        transaction.commit()?;
        Ok(())
    }

    pub fn list_summaries(
        &self,
        character_id: &CharacterId,
        limit: usize,
    ) -> Result<Vec<SummaryRecord>, MemoryError> {
        self.ensure_scope(character_id)?;
        let connection = self.open_reader(character_id)?;
        let mut statement = connection.prepare(
            "SELECT id, text, ts, count, source_ids FROM summaries WHERE character_id=?1 ORDER BY ts DESC, id LIMIT ?2",
        )?;
        let rows = statement.query_map(params![character_id.as_str(), limit.clamp(1, 10_000) as i64], |row| {
            Ok(SummaryRecord {
                id: row.get(0)?,
                text: row.get(1)?,
                ts: row.get(2)?,
                count: row.get(3)?,
                source_ids: row.get(4)?,
            })
        })?;
        let mut items = Vec::new();
        for row in rows { items.push(row?); }
        Ok(items)
    }

    pub fn delete_summary(
        &self,
        character_id: &CharacterId,
        summary_id: &str,
    ) -> Result<bool, MemoryError> {
        self.ensure_scope(character_id)?;
        let mut connection = self.lock_writer()?;
        let transaction = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let changed = transaction.execute(
            "DELETE FROM summaries WHERE character_id=?1 AND id=?2",
            params![character_id.as_str(), summary_id],
        )?;
        transaction.commit()?;
        Ok(changed != 0)
    }

    pub fn put_voice_sample(
        &self,
        character_id: &CharacterId,
        sample: &VoiceSampleRecord,
    ) -> Result<(), MemoryError> {
        self.ensure_scope(character_id)?;
        if sample.id.trim().is_empty() || sample.text.trim().is_empty() || sample.ts < 0 {
            return Err(MemoryError::InvalidInput("voice sample fields are required"));
        }
        let mut connection = self.lock_writer()?;
        let transaction = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let changed = transaction.execute(
            "INSERT INTO voice_samples(id, character_id, text, ts) VALUES(?1, ?2, ?3, ?4) ON CONFLICT(id) DO UPDATE SET text=excluded.text, ts=excluded.ts WHERE voice_samples.character_id=excluded.character_id",
            params![sample.id, character_id.as_str(), sample.text, sample.ts],
        )?;
        if changed == 0 {
            return Err(MemoryError::InvalidInput("voice sample ID belongs to another character"));
        }
        transaction.commit()?;
        Ok(())
    }

    pub fn list_voice_samples(
        &self,
        character_id: &CharacterId,
        limit: usize,
    ) -> Result<Vec<VoiceSampleRecord>, MemoryError> {
        self.ensure_scope(character_id)?;
        let connection = self.open_reader(character_id)?;
        let mut statement = connection.prepare(
            "SELECT id, text, ts FROM voice_samples WHERE character_id=?1 ORDER BY ts DESC, id LIMIT ?2",
        )?;
        let rows = statement.query_map(params![character_id.as_str(), limit.clamp(1, 10_000) as i64], |row| {
            Ok(VoiceSampleRecord { id: row.get(0)?, text: row.get(1)?, ts: row.get(2)? })
        })?;
        let mut items = Vec::new();
        for row in rows { items.push(row?); }
        Ok(items)
    }

    pub fn delete_voice_sample(
        &self,
        character_id: &CharacterId,
        sample_id: &str,
    ) -> Result<bool, MemoryError> {
        self.ensure_scope(character_id)?;
        let mut connection = self.lock_writer()?;
        let transaction = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let changed = transaction.execute(
            "DELETE FROM voice_samples WHERE character_id=?1 AND id=?2",
            params![character_id.as_str(), sample_id],
        )?;
        transaction.commit()?;
        Ok(changed != 0)
    }

    pub fn set_habits(
        &self,
        character_id: &CharacterId,
        habits: &HabitRecord,
    ) -> Result<(), MemoryError> {
        self.ensure_scope(character_id)?;
        if habits.hour_counts.len() != 24
            || habits.messages > i64::MAX as u64
            || habits.chars > i64::MAX as u64
            || habits.days.len() > 400
            || habits.first_seen.is_some_and(|timestamp| timestamp < 0)
            || habits.first_seen_date.as_ref().is_some_and(|day| !valid_day_key(day))
            || habits.days.iter().any(|day| !valid_day_key(day))
            || habits.days.iter().collect::<HashSet<_>>().len() != habits.days.len()
        {
            return Err(MemoryError::InvalidInput("habit counters or day keys are outside the supported range"));
        }
        let encoded_hours = serde_json::to_string(&habits.hour_counts)?;
        let encoded_days = serde_json::to_string(&habits.days)?;
        let mut connection = self.lock_writer()?;
        let transaction = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
        transaction.execute(
            "INSERT INTO habits(character_id, hour_counts, messages, chars, first_seen, first_seen_date, days) VALUES(?1, ?2, ?3, ?4, ?5, ?6, ?7) ON CONFLICT(character_id) DO UPDATE SET hour_counts=excluded.hour_counts, messages=excluded.messages, chars=excluded.chars, first_seen=excluded.first_seen, first_seen_date=excluded.first_seen_date, days=excluded.days",
            params![
                character_id.as_str(), encoded_hours, habits.messages as i64, habits.chars as i64,
                habits.first_seen, habits.first_seen_date, encoded_days
            ],
        )?;
        transaction.commit()?;
        Ok(())
    }

    pub fn get_habits(
        &self,
        character_id: &CharacterId,
    ) -> Result<Option<HabitRecord>, MemoryError> {
        self.ensure_scope(character_id)?;
        let connection = self.open_reader(character_id)?;
        let row: Option<(String, i64, i64, Option<i64>, Option<String>, String)> = connection.query_row(
            "SELECT hour_counts, messages, chars, first_seen, first_seen_date, days FROM habits WHERE character_id=?1",
            params![character_id.as_str()],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?, row.get(4)?, row.get(5)?)),
        ).optional()?;
        row.map(|(encoded_hours, messages, chars, first_seen, first_seen_date, encoded_days)| {
            let hour_counts: Vec<u64> = serde_json::from_str(&encoded_hours)?;
            let days: Vec<String> = serde_json::from_str(&encoded_days)?;
            if hour_counts.len() != 24 || days.len() > 400 || messages < 0 || chars < 0
                || days.iter().any(|day| !valid_day_key(day))
                || days.iter().collect::<HashSet<_>>().len() != days.len()
                || first_seen_date.as_ref().is_some_and(|day| !valid_day_key(day))
            {
                return Err(MemoryError::CorruptDatabase("stored habit counters are invalid".to_owned()));
            }
            Ok(HabitRecord {
                hour_counts,
                messages: messages as u64,
                chars: chars as u64,
                first_seen,
                first_seen_date,
                days,
            })
        }).transpose()
    }

    /// Quarantine payloads are retained for inspection; callers must avoid
    /// placing raw memory text in ordinary application logs.
    pub fn quarantine(
        &self,
        character_id: &CharacterId,
        reason: &str,
        payload: &str,
        created_at: i64,
    ) -> Result<i64, MemoryError> {
        self.ensure_scope(character_id)?;
        if reason.trim().is_empty() || payload.is_empty() || created_at < 0 {
            return Err(MemoryError::InvalidInput("quarantine reason, payload, and timestamp must be valid"));
        }
        let mut connection = self.lock_writer()?;
        let transaction = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let inserted = transaction.execute(
            "INSERT INTO quarantine(character_id, reason, payload, created_at)
             SELECT ?1, ?2, ?3, ?4
             WHERE NOT EXISTS (
                 SELECT 1 FROM quarantine
                 WHERE character_id=?1 AND reason=?2 AND payload=?3 AND created_at=?4
             )",
            params![character_id.as_str(), reason, payload, created_at],
        )?;
        let id = if inserted > 0 { transaction.last_insert_rowid() } else { 0 };
        transaction.commit()?;
        Ok(id)
    }

    /// Run a caller-supplied write and mark its message processed in the same
    /// transaction. A replay returns None and never invokes the closure.
    pub(crate) fn run_idempotent<T>(
        &self,
        character_id: &CharacterId,
        message_id: &str,
        now: i64,
        operation: impl FnOnce(&Transaction<'_>) -> Result<T, MemoryError>,
    ) -> Result<Option<T>, MemoryError> {
        self.ensure_scope(character_id)?;
        if message_id.trim().is_empty() || now < 0 {
            return Err(MemoryError::InvalidInput("message id and timestamp must be valid"));
        }
        let mut connection = self.lock_writer()?;
        let transaction = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let processed: bool = transaction.query_row(
            "SELECT EXISTS(SELECT 1 FROM processed_messages WHERE character_id=?1 AND message_id=?2)",
            params![character_id.as_str(), message_id],
            |row| row.get(0),
        )?;
        if processed {
            transaction.commit()?;
            return Ok(None);
        }
        let result = operation(&transaction)?;
        transaction.execute(
            "INSERT INTO processed_messages(character_id, message_id, processed_at) VALUES(?1, ?2, ?3)",
            params![character_id.as_str(), message_id, now],
        )?;
        transaction.commit()?;
        Ok(Some(result))
    }

    pub fn is_message_processed(
        &self,
        character_id: &CharacterId,
        message_id: &str,
    ) -> Result<bool, MemoryError> {
        self.ensure_scope(character_id)?;
        let connection = self.open_reader(character_id)?;
        let processed = connection.query_row(
            "SELECT EXISTS(SELECT 1 FROM processed_messages WHERE character_id=?1 AND message_id=?2)",
            params![character_id.as_str(), message_id],
            |row| row.get(0),
        )?;
        Ok(processed)
    }

    pub fn get_meta(
        &self,
        character_id: &CharacterId,
        key: &str,
    ) -> Result<Option<String>, MemoryError> {
        self.ensure_scope(character_id)?;
        let connection = self.open_reader(character_id)?;
        Ok(connection.query_row(
            "SELECT value FROM meta WHERE key=?1",
            params![key],
            |row| row.get(0),
        ).optional()?)
    }

    pub fn set_meta(
        &self,
        character_id: &CharacterId,
        key: &str,
        value: &str,
    ) -> Result<(), MemoryError> {
        self.ensure_scope(character_id)?;
        if key.trim().is_empty() || key == "character_id" || key == "schema_version" {
            return Err(MemoryError::InvalidInput("reserved or empty metadata key"));
        }
        if key == "history_watermark" {
            let watermark = value.parse::<i64>()
                .map_err(|_| MemoryError::InvalidInput("history watermark must be a non-negative integer"))?;
            if watermark < 0 {
                return Err(MemoryError::InvalidInput("history watermark must be a non-negative integer"));
            }
        }
        let mut connection = self.lock_writer()?;
        let transaction = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
        if key == "history_watermark" {
            transaction.execute(
                "INSERT INTO meta(key, value) VALUES(?1, ?2)
                 ON CONFLICT(key) DO UPDATE SET value=CAST(MAX(CAST(meta.value AS INTEGER), CAST(excluded.value AS INTEGER)) AS TEXT)",
                params![key, value],
            )?;
        } else {
            transaction.execute(
                "INSERT INTO meta(key, value) VALUES(?1, ?2) ON CONFLICT(key) DO UPDATE SET value=excluded.value",
                params![key, value],
            )?;
        }
        transaction.commit()?;
        Ok(())
    }

    pub fn integrity_check(&self, character_id: &CharacterId) -> Result<(), MemoryError> {
        self.ensure_scope(character_id)?;
        let connection = self.lock_writer()?;
        verify_integrity(&connection)?;
        verify_identity(&connection, character_id)?;
        Ok(())
    }

    /// Create a verified online backup and retain the newest three generations.
    pub fn checkpoint_and_backup(&self, character_id: &CharacterId) -> Result<PathBuf, MemoryError> {
        self.ensure_scope(character_id)?;
        let connection = self.lock_writer()?;
        connection.execute_batch("PRAGMA wal_checkpoint(TRUNCATE);")?;
        create_verified_backup(&connection, &self.directory, character_id)
    }

    /// Restore the newest verified backup through SQLite's online backup API.
    /// The damaged source file is preserved by open-time recovery before this
    /// method is needed; this method is intended for an explicit owner restore.
    pub fn restore_latest_backup(&self, character_id: &CharacterId) -> Result<(), MemoryError> {
        self.ensure_scope(character_id)?;
        let backup_path = latest_valid_backup(&self.directory, character_id)?
            .ok_or_else(|| MemoryError::RecoveryUnavailable("no verified backup exists".to_owned()))?;
        let mut destination = self.lock_writer()?;
        create_verified_backup(&destination, &self.directory, character_id)?;
        let source = open_verified_backup(&backup_path, character_id)?;
        {
            let mut backup = Backup::new(&source, &mut destination)?;
            backup.run_to_completion(16, Duration::from_millis(10), None)?;
        }
        verify_integrity(&destination)?;
        verify_identity(&destination, character_id)?;
        destination.execute_batch("PRAGMA journal_mode=WAL; PRAGMA synchronous=NORMAL; PRAGMA foreign_keys=ON;")?;
        let journal_mode: String =
            destination.query_row("PRAGMA journal_mode", [], |row| row.get(0))?;
        if !journal_mode.eq_ignore_ascii_case("wal") {
            return Err(MemoryError::JournalMode { expected: "wal".to_owned(), actual: journal_mode });
        }
        Ok(())
    }

    /// Count all character-owned memory rows without a display/list limit.
    pub fn memory_counts(&self, character_id: &CharacterId) -> Result<MemoryCounts, MemoryError> {
        self.ensure_scope(character_id)?;
        let connection = self.open_reader(character_id)?;
        let counts: (i64,i64,i64,i64,i64,i64,i64,i64) = connection.query_row(
            "SELECT
                (SELECT COUNT(*) FROM facts WHERE character_id=?1 AND tier='active'),
                (SELECT COUNT(*) FROM facts WHERE character_id=?1 AND tier='archive'),
                (SELECT COUNT(*) FROM facts WHERE character_id=?1 AND status='superseded'),
                (SELECT COUNT(*) FROM facts WHERE character_id=?1 AND status='uncertain'),
                (SELECT COUNT(*) FROM summaries WHERE character_id=?1),
                (SELECT COUNT(*) FROM voice_samples WHERE character_id=?1),
                COALESCE((SELECT messages FROM habits WHERE character_id=?1),0),
                (SELECT COUNT(*) FROM quarantine WHERE character_id=?1)",
            params![character_id.as_str()],
            |row| Ok((row.get(0)?,row.get(1)?,row.get(2)?,row.get(3)?,row.get(4)?,row.get(5)?,row.get(6)?,row.get(7)?)),
        )?;
        Ok(MemoryCounts {
            active_facts: counts.0.max(0) as usize, archived_facts: counts.1.max(0) as usize,
            superseded_facts: counts.2.max(0) as usize, uncertain_facts: counts.3.max(0) as usize,
            summaries: counts.4.max(0) as usize, voice_samples: counts.5.max(0) as usize,
            habits_messages: counts.6.max(0) as u64, quarantine_items: counts.7.max(0) as usize,
        })
    }

    /// Archive every expired or long-superseded fact in one transaction and refresh its derived index rows.
    pub fn archive_due_facts(
        &self,
        character_id: &CharacterId,
        now: i64,
        superseded_before: i64,
    ) -> Result<(usize, usize), MemoryError> {
        self.ensure_scope(character_id)?;
        if now < 0 || superseded_before < 0 {
            return Err(MemoryError::InvalidInput("archive timestamps must be non-negative"));
        }
        let mut connection = self.lock_writer()?;
        let transaction = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let mut statement = transaction.prepare(
            "SELECT id, CASE WHEN valid_to IS NOT NULL AND valid_to<=?2 THEN 1 ELSE 0 END
             FROM facts WHERE character_id=?1 AND tier='active'
             AND ((valid_to IS NOT NULL AND valid_to<=?2) OR (status='superseded' AND updated_at<=?3))
             ORDER BY id",
        )?;
        let rows = statement.query_map(params![character_id.as_str(), now, superseded_before], |row| {
            Ok((row.get::<_,String>(0)?,row.get::<_,i64>(1)? != 0))
        })?;
        let mut due = Vec::new();
        for row in rows { due.push(row?); }
        drop(statement);
        let mut expired = 0usize;
        let mut superseded = 0usize;
        for (id, is_expired) in due {
            transaction.execute(
                "UPDATE facts SET tier='archive',updated_at=?3 WHERE character_id=?1 AND id=?2",
                params![character_id.as_str(), id, now],
            )?;
            crate::index::refresh_fact(&transaction, character_id, &id)?;
            if is_expired { expired += 1; } else { superseded += 1; }
        }
        transaction.execute(
            "INSERT INTO meta(key,value) VALUES('last_archive_sweep',?1),('last_archive_count',?2)
             ON CONFLICT(key) DO UPDATE SET value=excluded.value",
            params![now.to_string(), (expired + superseded).to_string()],
        )?;
        transaction.commit()?;
        if expired + superseded > 0 {
            *self.vector_index.lock().map_err(|_| MemoryError::LockPoisoned)? = None;
        }
        Ok((expired, superseded))
    }

    /// Add a user-authored note and its optional source quote atomically.
    pub fn add_note(
        &self,
        character_id: &CharacterId,
        text: &str,
        quote: Option<&str>,
        now: i64,
    ) -> Result<FactRecord, MemoryError> {
        self.ensure_scope(character_id)?;
        let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
        if text.chars().count() < 3 || text.chars().count() > 200 || now < 0 {
            return Err(MemoryError::InvalidInput("note text or timestamp is invalid"));
        }
        if let Some(source) = quote {
            if !crate::text::quote_in(source, &text) {
                return Err(MemoryError::InvalidInput("note quote must occur in the supplied source text"));
            }
        }
        let label = format!("He asked her to remember: {text}");
        let draft = FactDraft {
            subject: "user".to_owned(), predicate: "note".to_owned(), value: text,
            text: label, category: "permanent".to_owned(), status: "active".to_owned(),
            tier: "active".to_owned(), source_kind: "manual".to_owned(), valid_from: now,
            valid_to: None, supersedes: Vec::new(), legacy: false, origin_key: None,
        };
        let mut connection = self.lock_writer()?;
        let transaction = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let id = FactId::generate(character_id);
        insert_fact(&transaction, character_id, &id, &draft, now)?;
        if let Some(source) = quote {
            transaction.execute(
                "INSERT INTO evidence(character_id,fact_id,message_id,speaker,quote,created_at) VALUES(?1,?2,NULL,'user',?3,?4)",
                params![character_id.as_str(), id.as_str(), source, now],
            )?;
        }
        crate::index::refresh_fact(&transaction, character_id, id.as_str())?;
        let record = query_fact(&transaction, character_id, &id)?
            .ok_or_else(|| MemoryError::CorruptDatabase("note insert could not be read back".to_owned()))?;
        transaction.commit()?;
        Ok(record)
    }

    /// Reset summaries and their cursor after chat-history replacement, without touching voice or facts.
    pub fn reset_summaries(&self, character_id: &CharacterId) -> Result<(), MemoryError> {
        self.ensure_scope(character_id)?;
        let mut connection = self.lock_writer()?;
        let transaction = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
        transaction.execute("DELETE FROM summaries WHERE character_id=?1", params![character_id.as_str()])?;
        transaction.execute("INSERT INTO meta(key,value) VALUES('summarized','0') ON CONFLICT(key) DO UPDATE SET value='0'", [])?;
        transaction.commit()?;
        Ok(())
    }

    /// Forget the current conversation's voice samples and summaries in one transaction.
    pub fn clear_conversation_memory(&self, character_id: &CharacterId) -> Result<usize, MemoryError> {
        self.ensure_scope(character_id)?;
        let mut connection = self.lock_writer()?;
        let transaction = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let summaries = transaction.execute("DELETE FROM summaries WHERE character_id=?1", params![character_id.as_str()])?;
        let voices = transaction.execute("DELETE FROM voice_samples WHERE character_id=?1", params![character_id.as_str()])?;
        transaction.execute("INSERT INTO meta(key,value) VALUES('summarized','0'),('last_reply','') ON CONFLICT(key) DO UPDATE SET value=excluded.value", [])?;
        transaction.commit()?;
        Ok(summaries + voices)
    }

    /// Clear all memory-owned data atomically and advance the backfill watermark.
    pub fn clear_all_memory(&self, character_id: &CharacterId, history_watermark: &str) -> Result<(), MemoryError> {
        self.ensure_scope(character_id)?;
        let watermark = history_watermark.trim().parse::<i64>()
            .map_err(|_| MemoryError::InvalidInput("history watermark must be a non-negative chat message ID"))?;
        if watermark < 0 {
            return Err(MemoryError::InvalidInput("history watermark must be a non-negative chat message ID"));
        }
        let mut connection = self.lock_writer()?;
        let transaction = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
        transaction.execute("DELETE FROM facts WHERE character_id=?1", params![character_id.as_str()])?;
        transaction.execute("DELETE FROM summaries WHERE character_id=?1", params![character_id.as_str()])?;
        transaction.execute("DELETE FROM voice_samples WHERE character_id=?1", params![character_id.as_str()])?;
        transaction.execute("DELETE FROM habits WHERE character_id=?1", params![character_id.as_str()])?;
        transaction.execute("DELETE FROM processed_messages WHERE character_id=?1", params![character_id.as_str()])?;
        transaction.execute("DELETE FROM quarantine WHERE character_id=?1", params![character_id.as_str()])?;
        transaction.execute("DELETE FROM term_stats WHERE character_id=?1", params![character_id.as_str()])?;
        transaction.execute("DELETE FROM embedding_indexes WHERE character_id=?1", params![character_id.as_str()])?;
        transaction.execute(
            "UPDATE meta SET value='0' WHERE key IN ('doc_count','total_doc_len','vector_count')",
            [],
        )?;
        transaction.execute(
            "INSERT INTO meta(key,value) VALUES('history_watermark',?1),('writer_cursor',?1),('summarized','0'),('last_archive_count','0'),('last_reply','')
             ON CONFLICT(key) DO UPDATE SET value=excluded.value",
            params![watermark.to_string()],
        )?;
        transaction.commit()?;
        *self.vector_index.lock().map_err(|_| MemoryError::LockPoisoned)? = None;

        // The user explicitly requested a full forget: compact deleted pages and
        // remove every recovery snapshot that could otherwise restore old memory.
        connection.execute_batch("PRAGMA wal_checkpoint(TRUNCATE); VACUUM;")?;
        for entry in fs::read_dir(&self.directory)? {
            let entry = entry?;
            let name = entry.file_name();
            let name = name.to_string_lossy();
            let is_memory_backup = name.starts_with("memory.backup.") && name.ends_with(".sqlite3");
            let is_corrupt_snapshot = name.starts_with("memory.sqlite3.corrupt.")
                || (name.starts_with("memory.sqlite3-") && name.ends_with(".corrupt"));
            if is_memory_backup || is_corrupt_snapshot {
                match fs::remove_file(entry.path()) {
                    Ok(()) => {}
                    Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
                    Err(error) => return Err(error.into()),
                }
            }
        }
        Ok(())
    }

    fn ensure_scope(&self, character_id: &CharacterId) -> Result<(), MemoryError> {
        if character_id != &self.character_id {
            return Err(MemoryError::CharacterMismatch {
                expected: self.character_id.to_string(),
                actual: character_id.to_string(),
            });
        }
        Ok(())
    }

    fn lock_writer(&self) -> Result<std::sync::MutexGuard<'_, Connection>, MemoryError> {
        self.writer.lock().map_err(|_| MemoryError::LockPoisoned)
    }

    fn open_reader(&self, character_id: &CharacterId) -> Result<ReaderConnection<'_>, MemoryError> {
        self.ensure_scope(character_id)?;
        let pooled = self.readers.lock().map_err(|_| MemoryError::LockPoisoned)?.pop();
        let connection = match pooled {
            Some(connection) => connection,
            None => {
                let connection = Connection::open_with_flags(
                    &self.database_path,
                    OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
                )?;
                connection.busy_timeout(BUSY_TIMEOUT)?;
                connection
            }
        };
        verify_identity(&connection, character_id)?;
        Ok(ReaderConnection { connection: ManuallyDrop::new(connection), pool: &self.readers })
    }
}

fn open_writer(path: &Path, character_id: &CharacterId) -> Result<Connection, MemoryError> {
    let mut connection = Connection::open_with_flags(
        path,
        OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_CREATE | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )?;
    connection.busy_timeout(BUSY_TIMEOUT)?;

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

    connection.execute_batch("PRAGMA foreign_keys=ON; PRAGMA synchronous=NORMAL; PRAGMA journal_mode=WAL;")?;
    let journal_mode: String =
        connection.query_row("PRAGMA journal_mode", [], |row| row.get(0))?;
    if !journal_mode.eq_ignore_ascii_case("wal") {
        return Err(MemoryError::JournalMode { expected: "wal".to_owned(), actual: journal_mode });
    }
    let foreign_keys: i64 =
        connection.query_row("PRAGMA foreign_keys", [], |row| row.get(0))?;
    if foreign_keys != 1 {
        return Err(MemoryError::InvalidInput("SQLite foreign-key enforcement is unavailable"));
    }
    initialize_or_verify_schema(&mut connection, character_id)?;
    if version == 0 {
        verify_integrity(&connection)?;
    }
    verify_identity(&connection, character_id)?;
    Ok(connection)
}

fn initialize_or_verify_schema(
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

fn verify_integrity(connection: &Connection) -> Result<(), MemoryError> {
    let result: String = connection.query_row("PRAGMA integrity_check", [], |row| row.get(0))?;
    if result != "ok" {
        return Err(MemoryError::CorruptDatabase(result));
    }
    let mut statement = connection.prepare("PRAGMA foreign_key_check")?;
    let mut violations = statement.query([])?;
    if violations.next()?.is_some() {
        return Err(MemoryError::CorruptDatabase("foreign-key integrity check failed".to_owned()));
    }
    Ok(())
}

fn verify_identity(connection: &Connection, character_id: &CharacterId) -> Result<(), MemoryError> {
    let required_tables: i64 = connection.query_row(
        "SELECT COUNT(*) FROM sqlite_master WHERE type='table' AND name IN ('meta','characters')",
        [],
        |row| row.get(0),
    )?;
    if required_tables != 2 {
        return Err(MemoryError::CorruptDatabase("required identity tables are missing".to_owned()));
    }
    let actual: Option<String> = connection.query_row(
        "SELECT value FROM meta WHERE key='character_id'",
        [],
        |row| row.get(0),
    ).optional()?;
    let actual = actual.ok_or_else(|| MemoryError::CorruptDatabase("database character identity is missing".to_owned()))?;
    if actual != character_id.as_str() {
        return Err(MemoryError::CharacterMismatch {
            expected: character_id.to_string(),
            actual,
        });
    }
    let version: i64 = connection.query_row("PRAGMA user_version", [], |row| row.get(0))?;
    if version > SCHEMA_VERSION {
        return Err(MemoryError::SchemaVersion { found: version, supported: SCHEMA_VERSION });
    }
    let metadata_version: Option<String> = connection.query_row(
        "SELECT value FROM meta WHERE key='schema_version'",
        [],
        |row| row.get(0),
    ).optional()?;
    let expected_metadata_version = version.to_string();
    if metadata_version.as_deref() != Some(expected_metadata_version.as_str()) {
        return Err(MemoryError::CorruptDatabase("schema metadata does not match SQLite user_version".to_owned()));
    }
    let character_row: bool = connection.query_row(
        "SELECT EXISTS(SELECT 1 FROM characters WHERE character_id=?1)",
        params![character_id.as_str()],
        |row| row.get(0),
    )?;
    if !character_row {
        return Err(MemoryError::CorruptDatabase("character identity row is missing".to_owned()));
    }
    if version == SCHEMA_VERSION {
        let retrieval_tables: i64 = connection.query_row(
            "SELECT COUNT(*) FROM sqlite_master WHERE type='table'
             AND name IN ('postings','doc_stats','term_stats','vectors','embedding_indexes','pending_vectors')",
            [],
            |row| row.get(0),
        )?;
        if retrieval_tables != 6 {
            return Err(MemoryError::CorruptDatabase("retrieval schema tables are incomplete".to_owned()));
        }
        for key in ["doc_count", "total_doc_len", "vector_count"] {
            let raw: String = connection.query_row(
                "SELECT value FROM meta WHERE key=?1",
                params![key],
                |row| row.get(0),
            ).optional()?.ok_or_else(|| {
                MemoryError::CorruptDatabase(format!("required metadata key '{key}' is missing"))
            })?;
            let value = raw.parse::<i64>().map_err(|_| {
                MemoryError::CorruptDatabase(format!("metadata key '{key}' is not an integer"))
            })?;
            if value < 0 {
                return Err(MemoryError::CorruptDatabase(format!("metadata key '{key}' is negative")));
            }
        }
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

fn map_fact(row: &rusqlite::Row<'_>) -> rusqlite::Result<FactRecord> {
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

fn valid_day_key(value: &str) -> bool {
    let bytes = value.as_bytes();
    bytes.len() == 10
        && bytes[4] == b'-'
        && bytes[7] == b'-'
        && bytes.iter().enumerate().all(|(index, byte)| {
            index == 4 || index == 7 || byte.is_ascii_digit()
        })
}

fn validate_fact_draft(draft: &FactDraft) -> Result<(), MemoryError> {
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

fn is_corruption(error: &MemoryError) -> bool {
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

fn preserve_damaged_database(path: &Path) -> Result<(), MemoryError> {
    if !path.exists() {
        return Ok(());
    }
    let stamp = unique_stamp();
    let damaged = path.with_file_name(format!("memory.sqlite3.corrupt.{stamp}"));
    fs::rename(path, damaged)?;
    for suffix in ["-wal", "-shm"] {
        let sidecar = PathBuf::from(format!("{}{suffix}", path.display()));
        if sidecar.exists() {
            let preserved = PathBuf::from(format!("{}.{stamp}.corrupt", sidecar.display()));
            fs::rename(sidecar, preserved)?;
        }
    }
    Ok(())
}

fn backup_candidates(directory: &Path) -> Result<Vec<PathBuf>, MemoryError> {
    let mut candidates = Vec::new();
    for entry in fs::read_dir(directory)? {
        let entry = entry?;
        let name = entry.file_name();
        let name = name.to_string_lossy();
        if name.starts_with("memory.backup.") && name.ends_with(".sqlite3") {
            candidates.push(entry.path());
        }
    }
    candidates.sort_by_key(|path| {
        fs::metadata(path).and_then(|metadata| metadata.modified())
            .unwrap_or(UNIX_EPOCH)
    });
    candidates.reverse();
    Ok(candidates)
}

fn latest_valid_backup(
    directory: &Path,
    character_id: &CharacterId,
) -> Result<Option<PathBuf>, MemoryError> {
    for path in backup_candidates(directory)? {
        match open_verified_backup(&path, character_id) {
            Ok(_) => return Ok(Some(path)),
            Err(error @ MemoryError::CharacterMismatch { .. }) => return Err(error),
            Err(error @ MemoryError::SchemaVersion { .. }) => return Err(error),
            Err(_) => continue,
        }
    }
    Ok(None)
}

fn open_verified_backup(path: &Path, character_id: &CharacterId) -> Result<Connection, MemoryError> {
    let connection = open_read_only_file(path)?;
    verify_integrity(&connection)?;
    verify_identity(&connection, character_id)?;
    Ok(connection)
}

fn open_read_only_file(path: &Path) -> Result<Connection, MemoryError> {
    let connection = Connection::open_with_flags(
        path,
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )?;
    connection.busy_timeout(BUSY_TIMEOUT)?;
    Ok(connection)
}

fn restore_backup_file(
    directory: &Path,
    database_path: &Path,
    character_id: &CharacterId,
) -> Result<(), MemoryError> {
    let backup_path = latest_valid_backup(directory, character_id)?
        .ok_or_else(|| MemoryError::RecoveryUnavailable("no verified backup is available".to_owned()))?;
    let temporary = directory.join(format!("memory.restore.{}.tmp", unique_stamp()));
    fs::copy(&backup_path, &temporary)?;
    {
        let restored = open_read_only_file(&temporary)?;
        verify_integrity(&restored)?;
        verify_identity(&restored, character_id)?;
    }
    File::open(&temporary)?.sync_all()?;
    fs::rename(&temporary, database_path)?;
    Ok(())
}

fn create_verified_backup(
    source: &Connection,
    directory: &Path,
    character_id: &CharacterId,
) -> Result<PathBuf, MemoryError> {
    let stamp = unique_stamp();
    let temporary = directory.join(format!("memory.backup.{stamp}.tmp"));
    let destination_path = directory.join(format!("memory.backup.{stamp}.sqlite3"));
    if temporary.exists() {
        fs::remove_file(&temporary)?;
    }
    {
        let mut destination = Connection::open(&temporary)?;
        destination.busy_timeout(BUSY_TIMEOUT)?;
        {
            let mut backup = Backup::new(source, &mut destination)?;
            backup.run_to_completion(16, Duration::from_millis(10), None)?;
        }
        destination.execute_batch("PRAGMA journal_mode=DELETE;")?;
        let journal_mode: String =
            destination.query_row("PRAGMA journal_mode", [], |row| row.get(0))?;
        if !journal_mode.eq_ignore_ascii_case("delete") {
            return Err(MemoryError::JournalMode { expected: "delete".to_owned(), actual: journal_mode });
        }
        verify_integrity(&destination)?;
        verify_identity(&destination, character_id)?;
    }
    File::open(&temporary)?.sync_all()?;
    fs::rename(&temporary, &destination_path)?;
    let candidates = backup_candidates(directory)?;
    let mut verified = Vec::new();
    for candidate in candidates {
        match open_verified_backup(&candidate, character_id) {
            Ok(_) => verified.push(candidate),
            Err(error @ MemoryError::CharacterMismatch { .. }) => return Err(error),
            Err(error @ MemoryError::SchemaVersion { .. }) => return Err(error),
            Err(_) => continue,
        }
    }
    for old in verified.into_iter().skip(BACKUP_RETENTION) {
        fs::remove_file(old)?;
    }
    Ok(destination_path)
}

fn unique_stamp() -> String {
    let nanos = SystemTime::now().duration_since(UNIX_EPOCH)
        .map_or(0, |duration| duration.as_nanos());
    let sequence = FILE_SEQUENCE.fetch_add(1, Ordering::Relaxed);
    format!("{nanos:032x}-{sequence:08x}")
}


#[cfg(test)]
mod tests {
    use super::*;

    fn fact_draft(value: &str) -> FactDraft {
        FactDraft {
            subject: "user".to_owned(),
            predicate: "pref".to_owned(),
            value: value.to_owned(),
            text: value.to_owned(),
            category: "permanent".to_owned(),
            status: "active".to_owned(),
            tier: "active".to_owned(),
            source_kind: "user_message".to_owned(),
            valid_from: 1,
            valid_to: None,
            supersedes: Vec::new(),
            legacy: false,
            origin_key: None,
        }
    }

    #[test]
    fn editing_fact_content_keeps_its_stable_character_scoped_id() {
        let nonce = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
        let root = std::env::temp_dir().join(format!("kira-memory-fact-id-{nonce}"));
        let character = CharacterId::new("kira").unwrap();
        let store = MemoryStore::open(&root, &character).unwrap();

        let created = store.create_fact(&character, &fact_draft("tea"), 10).unwrap();
        let mut edited = fact_draft("coffee");
        edited.origin_key = Some("fixture:stable-id".to_owned());
        let updated = store.update_fact(&character, &created.id, &edited, 11).unwrap();

        assert_eq!(created.id, updated.id);
        assert_eq!(updated.value, "coffee");
        drop(store);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn supersession_tracks_multiple_ids_and_optional_evidence_message_ids() {
        let nonce = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
        let root = std::env::temp_dir().join(format!("kira-memory-supersession-{nonce}"));
        let character = CharacterId::new("ren").unwrap();
        let store = MemoryStore::open(&root, &character).unwrap();

        let first = store.create_fact(&character, &fact_draft("old"), 10).unwrap();
        let mut replacement = fact_draft("new");
        replacement.supersedes.push(first.id.clone());
        let second = store.create_fact(&character, &replacement, 11).unwrap();
        assert_eq!(second.supersedes, vec![first.id.to_string()]);

        assert!(store.add_evidence(
            &character, &second.id, None, "user", "I said the new value", 11
        ).unwrap());
        let evidence = store.evidence_for_fact(&character, &second.id).unwrap();
        assert_eq!(evidence[0].message_id, None);

        assert!(store.delete_fact(&character, &first.id).unwrap());
        let updated = store.get_fact(&character, &second.id).unwrap().unwrap();
        assert!(updated.supersedes.is_empty());

        drop(store);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn opening_a_copied_database_for_another_character_is_refused_without_mutation() {
        let nonce = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
        let root = std::env::temp_dir().join(format!("kira-memory-isolation-{nonce}"));
        let character = CharacterId::new("kira").unwrap();
        let store = MemoryStore::open(&root, &character).unwrap();
        let source = store.database_path(&character).unwrap().to_path_buf();
        drop(store);

        let other_root = root.join("other");
        let target = other_root.join("memory_v2").join("ren").join("memory.sqlite3");
        fs::create_dir_all(target.parent().ok_or("missing test parent").unwrap()).unwrap();
        fs::copy(&source, &target).unwrap();
        let before = fs::read(&target).unwrap();
        let other_character = CharacterId::new("ren").unwrap();

        let result = MemoryStore::open(&other_root, &other_character);
        assert!(matches!(result, Err(MemoryError::CharacterMismatch { .. })));
        assert_eq!(fs::read(&target).unwrap(), before);

        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn corrupt_primary_is_preserved_and_restored_from_verified_backup() {
        let nonce = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
        let root = std::env::temp_dir().join(format!("kira-memory-recovery-{nonce}"));
        let character = CharacterId::new("mika").unwrap();
        let store = MemoryStore::open(&root, &character).unwrap();
        let fact = store.create_fact(&character, &fact_draft("piano"), 10).unwrap();
        let database_path = store.database_path(&character).unwrap().to_path_buf();
        store.checkpoint_and_backup(&character).unwrap();
        drop(store);

        fs::write(&database_path, b"not a SQLite database").unwrap();
        let recovered = MemoryStore::open(&root, &character).unwrap();
        assert_eq!(
            recovered.get_fact(&character, &fact.id).unwrap().map(|record| record.value),
            Some("piano".to_owned())
        );
        let directory = database_path.parent().ok_or("missing database parent").unwrap();
        let preserved = fs::read_dir(directory).unwrap().any(|entry| {
            entry.map(|item| item.file_name().to_string_lossy().contains(".corrupt.")).unwrap_or(false)
        });
        assert!(preserved);

        drop(recovered);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn integrity_check_rejects_retrieval_counter_mismatch() {
        let nonce = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
        let root = std::env::temp_dir().join(format!("kira-memory-counter-integrity-{nonce}"));
        let character = CharacterId::new("kira").unwrap();
        let store = MemoryStore::open(&root, &character).unwrap();

        store.set_meta(&character, "vector_count", "1").unwrap();
        assert!(matches!(
            store.integrity_check(&character),
            Err(MemoryError::CorruptDatabase(_))
        ));

        drop(store);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn idempotent_operation_and_message_marker_share_one_transaction() {
        let nonce = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
        let root = std::env::temp_dir().join(format!("kira-memory-idempotent-{nonce}"));
        let character = CharacterId::new("kira").unwrap();
        let store = MemoryStore::open(&root, &character).unwrap();

        let first = store.run_idempotent(&character, "message-1", 10, |transaction| {
            transaction.execute(
                "INSERT INTO meta(key,value) VALUES('atomic-probe','committed')",
                [],
            )?;
            Ok(())
        }).unwrap();
        assert!(first.is_some());

        let mut replay_invoked = false;
        let replay = store.run_idempotent(&character, "message-1", 11, |_| {
            replay_invoked = true;
            Ok(())
        }).unwrap();
        assert!(replay.is_none());
        assert!(!replay_invoked);
        assert!(store.is_message_processed(&character, "message-1").unwrap());

        let failed = store.run_idempotent(&character, "message-2", 12, |transaction| -> Result<(), MemoryError> {
            transaction.execute(
                "INSERT INTO meta(key,value) VALUES('rollback-probe','must-not-persist')",
                [],
            )?;
            Err(MemoryError::InvalidInput("force transaction rollback"))
        });
        assert!(failed.is_err());
        assert!(!store.is_message_processed(&character, "message-2").unwrap());
        assert!(store.get_meta(&character, "rollback-probe").unwrap().is_none());

        drop(store);
        fs::remove_dir_all(root).unwrap();
    }
}

