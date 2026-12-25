use super::*;

impl MemoryStore {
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
        validate_unix_timestamp(now)?;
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
        let record = query_fact(&transaction, character_id, &id)?.ok_or_else(|| {
            MemoryError::CorruptDatabase("inserted fact could not be read back".to_owned())
        })?;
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
            return Err(MemoryError::InvalidInput(
                "current-value lookup arguments are invalid",
            ));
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
        let limit = limit.clamp(1, 100_000) as i64;
        let sql = if include_archived {
            "SELECT id, character_id, subject, predicate, value, text, category, status, tier, source_kind, valid_from, valid_to, supersedes, origin_key, created_at, updated_at FROM facts WHERE character_id=?1 ORDER BY updated_at DESC, id LIMIT ?2"
        } else {
            "SELECT id, character_id, subject, predicate, value, text, category, status, tier, source_kind, valid_from, valid_to, supersedes, origin_key, created_at, updated_at FROM facts WHERE character_id=?1 AND tier='active' ORDER BY updated_at DESC, id LIMIT ?2"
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
    #[allow(clippy::too_many_arguments)]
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
                &connection,
                character_id,
                query,
                query_vector,
                model_tag,
                index_version,
                limit,
                now,
                term_df_cap,
                flat_index_cap,
                &mut unused_cache,
            );
        }
        let mut cached = self
            .vector_index
            .lock()
            .map_err(|_| MemoryError::LockPoisoned)?;
        let connection = self.open_reader(character_id)?;
        crate::retrieve::retrieve_hybrid_cached(
            &connection,
            character_id,
            query,
            query_vector,
            model_tag,
            index_version,
            limit,
            now,
            term_df_cap,
            flat_index_cap,
            &mut cached,
        )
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
            return Err(MemoryError::InvalidInput(
                "fact timestamp must be non-negative",
            ));
        }
        let mut connection = self.lock_writer()?;
        let transaction = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
        validate_supersedes(&transaction, character_id, &draft.supersedes, Some(fact_id))?;
        let supersedes = serde_json::to_string(&draft.supersedes)?;
        let changed = transaction.execute(
            "UPDATE facts SET subject=?3, predicate=?4, value=?5, text=?6, category=?7, status=?8, tier=?9, source_kind=?10, valid_from=?11, valid_to=?12, supersedes=?13, origin_key=?14, updated_at=?15 WHERE character_id=?1 AND id=?2",
            params![
                character_id.as_str(), fact_id.as_str(), draft.subject, draft.predicate,
                draft.value, draft.text, draft.category, draft.status, draft.tier,
                draft.source_kind, draft.valid_from, draft.valid_to,
                supersedes,
                draft.origin_key, now
            ],
        )?;
        if changed == 0 {
            return Err(MemoryError::FactNotFound(fact_id.to_string()));
        }
        let record = query_fact(&transaction, character_id, fact_id)?
            .ok_or_else(|| MemoryError::FactNotFound(fact_id.to_string()))?;
        crate::index::refresh_fact(&transaction, character_id, fact_id.as_str())?;
        transaction.commit()?;
        *self
            .vector_index
            .lock()
            .map_err(|_| MemoryError::LockPoisoned)? = None;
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
            return Err(MemoryError::InvalidInput(
                "edited memory text or timestamp is invalid",
            ));
        }
        let mut connection = self.lock_writer()?;
        let transaction = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let changed = transaction.execute(
            "UPDATE facts SET text=?3,value=?3,source_kind='manual',updated_at=?4 WHERE character_id=?1 AND id=?2",
            params![character_id.as_str(), fact_id.as_str(), text, now],
        )?;
        if changed == 0 {
            return Err(MemoryError::FactNotFound(fact_id.to_string()));
        }
        transaction.execute(
            "DELETE FROM evidence WHERE character_id=?1 AND fact_id=?2",
            params![character_id.as_str(), fact_id.as_str()],
        )?;
        crate::index::refresh_fact(&transaction, character_id, fact_id.as_str())?;
        let record = query_fact(&transaction, character_id, fact_id)?
            .ok_or_else(|| MemoryError::FactNotFound(fact_id.to_string()))?;
        transaction.commit()?;
        *self
            .vector_index
            .lock()
            .map_err(|_| MemoryError::LockPoisoned)? = None;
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
        let mut statement = transaction
            .prepare("SELECT id, supersedes FROM facts WHERE character_id=?1 AND id<>?2")?;
        let rows = statement
            .query_map(params![character_id.as_str(), fact_id.as_str()], |row| {
                Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
            })?;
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
        *self
            .vector_index
            .lock()
            .map_err(|_| MemoryError::LockPoisoned)? = None;
        Ok(changed != 0)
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
            return Err(MemoryError::InvalidInput(
                "archive timestamps must be non-negative",
            ));
        }
        let mut connection = self.lock_writer()?;
        let transaction = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let mut statement = transaction.prepare(
            "SELECT id, CASE WHEN valid_to IS NOT NULL AND valid_to<=?2 THEN 1 ELSE 0 END
             FROM facts WHERE character_id=?1 AND tier='active'
             AND ((valid_to IS NOT NULL AND valid_to<=?2) OR (status='superseded' AND updated_at<=?3))
             ORDER BY id",
        )?;
        let rows = statement.query_map(
            params![character_id.as_str(), now, superseded_before],
            |row| Ok((row.get::<_, String>(0)?, row.get::<_, i64>(1)? != 0)),
        )?;
        let mut due = Vec::new();
        for row in rows {
            due.push(row?);
        }
        drop(statement);
        let mut expired = 0usize;
        let mut superseded = 0usize;
        for (id, is_expired) in due {
            transaction.execute(
                "UPDATE facts SET tier='archive',updated_at=?3 WHERE character_id=?1 AND id=?2",
                params![character_id.as_str(), id, now],
            )?;
            crate::index::refresh_fact(&transaction, character_id, &id)?;
            if is_expired {
                expired += 1;
            } else {
                superseded += 1;
            }
        }
        transaction.execute(
            "INSERT INTO meta(key,value) VALUES('last_archive_sweep',?1),('last_archive_count',?2)
             ON CONFLICT(key) DO UPDATE SET value=excluded.value",
            params![now.to_string(), (expired + superseded).to_string()],
        )?;
        transaction.commit()?;
        if expired + superseded > 0 {
            *self
                .vector_index
                .lock()
                .map_err(|_| MemoryError::LockPoisoned)? = None;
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
            return Err(MemoryError::InvalidInput(
                "note text or timestamp is invalid",
            ));
        }
        if let Some(source) = quote {
            if !crate::text::quote_in(source, &text) {
                return Err(MemoryError::InvalidInput(
                    "note quote must occur in the supplied source text",
                ));
            }
        }
        let label = format!("He asked her to remember: {text}");
        let draft = FactDraft {
            subject: "user".to_owned(),
            predicate: "note".to_owned(),
            value: text,
            text: label,
            category: "permanent".to_owned(),
            status: "active".to_owned(),
            tier: "active".to_owned(),
            source_kind: "manual".to_owned(),
            valid_from: now,
            valid_to: None,
            supersedes: Vec::new(),
            origin_key: None,
        };
        let mut connection = self.lock_writer()?;
        let transaction = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
        // Saying the same thing again must not pile up identical notes.
        let existing: Option<String> = transaction
            .query_row(
                "SELECT id FROM facts WHERE character_id=?1 AND predicate='note' AND value=?2
                 AND status='active' AND tier='active' LIMIT 1",
                params![character_id.as_str(), draft.value],
                |row| row.get(0),
            )
            .optional()?;
        if let Some(existing) = existing {
            let id = FactId::parse(character_id, existing)?;
            return query_fact(&transaction, character_id, &id)?.ok_or_else(|| {
                MemoryError::CorruptDatabase("existing note could not be read back".to_owned())
            });
        }
        let id = FactId::generate(character_id);
        insert_fact(&transaction, character_id, &id, &draft, now)?;
        if let Some(source) = quote {
            transaction.execute(
                "INSERT INTO evidence(character_id,fact_id,message_id,speaker,quote,created_at) VALUES(?1,?2,NULL,'user',?3,?4)",
                params![character_id.as_str(), id.as_str(), source, now],
            )?;
        }
        crate::index::refresh_fact(&transaction, character_id, id.as_str())?;
        let record = query_fact(&transaction, character_id, &id)?.ok_or_else(|| {
            MemoryError::CorruptDatabase("note insert could not be read back".to_owned())
        })?;
        transaction.commit()?;
        Ok(record)
    }
}

#[cfg(test)]
mod note_dedup_tests {
    use crate::{CharacterId, MemoryStore};

    #[test]
    fn repeating_a_note_keeps_one_row() {
        let dir = std::env::temp_dir().join(format!("kira-note-dedup-{}", std::process::id()));
        let id = CharacterId::new("kira").unwrap();
        let store = MemoryStore::open(&dir, &id).unwrap();
        let first = store.add_note(&id, "likes green tea", None, 10).unwrap();
        let again = store.add_note(&id, "likes  green tea", None, 20).unwrap();
        assert_eq!(first.id, again.id);
        assert_eq!(store.list_facts(&id, false, 10).unwrap().len(), 1);
        drop(store);
        let _ = std::fs::remove_dir_all(dir);
    }
}
