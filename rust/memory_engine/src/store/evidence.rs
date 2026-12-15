use super::*;

impl MemoryStore {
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
            return Err(MemoryError::InvalidInput(
                "evidence fields and timestamp must be valid",
            ));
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
            return Err(MemoryError::CorruptDatabase(
                "negative evidence count".to_owned(),
            ));
        }
        Ok(count as usize)
    }

    /// Chat messages were deleted (Edit/Regenerate rewind). Remove what was learned only from them:
    /// facts whose evidence comes exclusively from `message_ids` are deleted; facts that also have
    /// other evidence keep it and only lose the deleted messages' evidence rows. The processed-message
    /// markers for those ids are dropped as well. Returns the number of facts deleted.
    pub fn invalidate_message_sources(
        &self,
        character_id: &CharacterId,
        message_ids: &[String],
    ) -> Result<usize, MemoryError> {
        self.ensure_scope(character_id)?;
        let ids: std::collections::HashSet<&str> = message_ids
            .iter()
            .map(String::as_str)
            .filter(|id| !id.trim().is_empty())
            .collect();
        if ids.is_empty() {
            return Ok(0);
        }
        // Phase 1: facts whose every evidence row is one of the deleted messages.
        let mut orphaned: Vec<String> = Vec::new();
        {
            let connection = self.open_reader(character_id)?;
            let mut statement = connection.prepare(
                "SELECT fact_id, message_id FROM evidence WHERE character_id=?1 ORDER BY fact_id",
            )?;
            let rows = statement.query_map(params![character_id.as_str()], |row| {
                Ok((row.get::<_, String>(0)?, row.get::<_, Option<String>>(1)?))
            })?;
            let mut current: Option<(String, bool, bool)> = None; // (fact, touched, has_other)
            for row in rows {
                let (fact, message) = row?;
                let touched_now = message.as_deref().is_some_and(|m| ids.contains(m));
                match current.as_mut() {
                    Some((id, touched, other)) if *id == fact => {
                        *touched |= touched_now;
                        *other |= !touched_now;
                    }
                    _ => {
                        if let Some((id, touched, other)) = current.take() {
                            if touched && !other {
                                orphaned.push(id);
                            }
                        }
                        current = Some((fact, touched_now, !touched_now));
                    }
                }
            }
            if let Some((id, touched, other)) = current.take() {
                if touched && !other {
                    orphaned.push(id);
                }
            }
        }
        let mut deleted = 0usize;
        for fact in orphaned {
            if let Ok(fact_id) = FactId::parse(character_id, fact) {
                if self.delete_fact(character_id, &fact_id)? {
                    deleted += 1;
                }
            }
        }
        // Phase 2: remaining evidence/processed markers of the deleted messages.
        let mut connection = self.lock_writer()?;
        let transaction = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
        for id in &ids {
            transaction.execute(
                "DELETE FROM evidence WHERE character_id=?1 AND message_id=?2",
                params![character_id.as_str(), id],
            )?;
            transaction.execute(
                "DELETE FROM processed_messages WHERE character_id=?1 AND message_id=?2",
                params![character_id.as_str(), id],
            )?;
        }
        transaction.commit()?;
        Ok(deleted)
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
        let rows =
            statement.query_map(params![character_id.as_str(), fact_id.as_str()], |row| {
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
}
