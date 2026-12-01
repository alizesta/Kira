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
