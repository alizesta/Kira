use super::*;

impl MemoryStore {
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
            return Err(MemoryError::InvalidInput(
                "message id and timestamp must be valid",
            ));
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
        Ok(connection
            .query_row("SELECT value FROM meta WHERE key=?1", params![key], |row| {
                row.get(0)
            })
            .optional()?)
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
            let watermark = value.parse::<i64>().map_err(|_| {
                MemoryError::InvalidInput("history watermark must be a non-negative integer")
            })?;
            if watermark < 0 {
                return Err(MemoryError::InvalidInput(
                    "history watermark must be a non-negative integer",
                ));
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
    pub fn checkpoint_and_backup(
        &self,
        character_id: &CharacterId,
    ) -> Result<PathBuf, MemoryError> {
        self.ensure_scope(character_id)?;
        if pending_forget_watermark(&self.directory)?.is_some() {
            return Err(MemoryError::RecoveryUnavailable(
                "Forget All is incomplete; refusing to create another memory backup".to_owned(),
            ));
        }
        // Idle pooled readers retain Windows file handles. Release them before
        // requesting an exclusive WAL truncate during graceful shutdown.
        let idle_readers = {
            let mut readers = self.readers.lock().map_err(|_| MemoryError::LockPoisoned)?;
            std::mem::take(&mut *readers)
        };
        drop(idle_readers);

        let connection = self.lock_writer()?;
        aone_sqlite::checkpoint_truncate(&connection)?;
        create_verified_backup(&connection, &self.directory, character_id)
    }

    /// Restore the newest verified backup through SQLite's online backup API.
    /// The damaged source file is preserved by open-time recovery before this
    /// method is needed; this method is intended for an explicit owner restore.
    pub fn restore_latest_backup(&self, character_id: &CharacterId) -> Result<(), MemoryError> {
        self.ensure_scope(character_id)?;
        let backup_path = latest_valid_backup(&self.directory, character_id)?.ok_or_else(|| {
            MemoryError::RecoveryUnavailable("no verified backup exists".to_owned())
        })?;
        let mut destination = self.lock_writer()?;
        create_verified_backup(&destination, &self.directory, character_id)?;
        let source = open_verified_backup(&backup_path, character_id)?;
        aone_sqlite::restore_online_backup(&source, &mut destination)?;
        verify_identity(&destination, character_id)?;
        *self
            .vector_index
            .lock()
            .map_err(|_| MemoryError::LockPoisoned)? = None;
        destination.execute_batch(
            "PRAGMA journal_mode=WAL; PRAGMA synchronous=NORMAL; PRAGMA foreign_keys=ON;",
        )?;
        let journal_mode: String =
            destination.query_row("PRAGMA journal_mode", [], |row| row.get(0))?;
        if !journal_mode.eq_ignore_ascii_case("wal") {
            return Err(MemoryError::JournalMode {
                expected: "wal".to_owned(),
                actual: journal_mode,
            });
        }
        Ok(())
    }

    /// Count all character-owned memory rows without a display/list limit.
    pub fn memory_counts(&self, character_id: &CharacterId) -> Result<MemoryCounts, MemoryError> {
        self.ensure_scope(character_id)?;
        let connection = self.open_reader(character_id)?;
        let counts: (i64, i64, i64, i64, i64, i64, i64, i64) = connection.query_row(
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
            |row| {
                Ok((
                    row.get(0)?,
                    row.get(1)?,
                    row.get(2)?,
                    row.get(3)?,
                    row.get(4)?,
                    row.get(5)?,
                    row.get(6)?,
                    row.get(7)?,
                ))
            },
        )?;
        Ok(MemoryCounts {
            active_facts: counts.0.max(0) as usize,
            archived_facts: counts.1.max(0) as usize,
            superseded_facts: counts.2.max(0) as usize,
            uncertain_facts: counts.3.max(0) as usize,
            summaries: counts.4.max(0) as usize,
            voice_samples: counts.5.max(0) as usize,
            habits_messages: counts.6.max(0) as u64,
            quarantine_items: counts.7.max(0) as usize,
        })
    }

    /// Reset summaries and their cursor after chat-history replacement, without touching voice or facts.
    pub fn reset_summaries(&self, character_id: &CharacterId) -> Result<(), MemoryError> {
        self.ensure_scope(character_id)?;
        let mut connection = self.lock_writer()?;
        let transaction = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
        transaction.execute(
            "DELETE FROM summaries WHERE character_id=?1",
            params![character_id.as_str()],
        )?;
        transaction.execute("INSERT INTO meta(key,value) VALUES('summarized','0') ON CONFLICT(key) DO UPDATE SET value='0'", [])?;
        transaction.commit()?;
        Ok(())
    }

    /// Forget the current conversation's voice samples and summaries in one transaction.
    pub fn clear_conversation_memory(
        &self,
        character_id: &CharacterId,
    ) -> Result<usize, MemoryError> {
        self.ensure_scope(character_id)?;
        let mut connection = self.lock_writer()?;
        let transaction = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let summaries = transaction.execute(
            "DELETE FROM summaries WHERE character_id=?1",
            params![character_id.as_str()],
        )?;
        let voices = transaction.execute(
            "DELETE FROM voice_samples WHERE character_id=?1",
            params![character_id.as_str()],
        )?;
        transaction.execute("INSERT INTO meta(key,value) VALUES('summarized','0'),('last_reply','') ON CONFLICT(key) DO UPDATE SET value=excluded.value", [])?;
        transaction.commit()?;
        Ok(summaries + voices)
    }

    /// Clear all memory-owned data atomically and advance the backfill watermark.
    pub fn clear_all_memory(
        &self,
        character_id: &CharacterId,
        history_watermark: &str,
    ) -> Result<(), MemoryError> {
        self.ensure_scope(character_id)?;
        let watermark = history_watermark.trim().parse::<i64>().map_err(|_| {
            MemoryError::InvalidInput("history watermark must be a non-negative chat message ID")
        })?;
        if watermark < 0 {
            return Err(MemoryError::InvalidInput(
                "history watermark must be a non-negative chat message ID",
            ));
        }
        // Persist deletion intent before the first irreversible step. Startup
        // resumes this workflow before it is allowed to restore any old backup.
        let watermark = persist_pending_forget(&self.directory, &watermark.to_string())?;
        let mut connection = self.lock_writer()?;
        let transaction = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
        transaction.execute(
            "DELETE FROM facts WHERE character_id=?1",
            params![character_id.as_str()],
        )?;
        transaction.execute(
            "DELETE FROM summaries WHERE character_id=?1",
            params![character_id.as_str()],
        )?;
        transaction.execute(
            "DELETE FROM voice_samples WHERE character_id=?1",
            params![character_id.as_str()],
        )?;
        transaction.execute(
            "DELETE FROM habits WHERE character_id=?1",
            params![character_id.as_str()],
        )?;
        transaction.execute(
            "DELETE FROM processed_messages WHERE character_id=?1",
            params![character_id.as_str()],
        )?;
        transaction.execute(
            "DELETE FROM quarantine WHERE character_id=?1",
            params![character_id.as_str()],
        )?;
        transaction.execute(
            "DELETE FROM term_stats WHERE character_id=?1",
            params![character_id.as_str()],
        )?;
        transaction.execute(
            "DELETE FROM embedding_indexes WHERE character_id=?1",
            params![character_id.as_str()],
        )?;
        transaction.execute(
            "UPDATE meta SET value='0' WHERE key IN ('doc_count','total_doc_len','vector_count')",
            [],
        )?;
        transaction.execute(
            "INSERT INTO meta(key,value) VALUES('history_watermark',?1),('writer_cursor',?1),('summary_floor',?1),('summarized','0'),('last_archive_count','0'),('last_reply','')
             ON CONFLICT(key) DO UPDATE SET value=excluded.value",
            params![watermark.to_string()],
        )?;
        transaction.commit()?;
        *self
            .vector_index
            .lock()
            .map_err(|_| MemoryError::LockPoisoned)? = None;

        // The user explicitly requested a full forget: compact deleted pages and
        // remove every recovery snapshot that could otherwise restore old memory.
        aone_sqlite::checkpoint_truncate(&connection)?;
        connection.execute_batch("VACUUM;")?;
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
        // Keep the marker until the primary database and every recovery
        // snapshot have been purged. If removal fails, startup safely retries.
        clear_pending_forget(&self.directory)?;
        Ok(())
    }
}
