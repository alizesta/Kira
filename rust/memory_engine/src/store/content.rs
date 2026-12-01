use super::*;

impl MemoryStore {
    pub fn put_summary(
        &self,
        character_id: &CharacterId,
        summary: &SummaryRecord,
    ) -> Result<(), MemoryError> {
        self.ensure_scope(character_id)?;
        if summary.id.trim().is_empty()
            || summary.text.trim().is_empty()
            || summary.count < 0
            || summary.ts < 0
        {
            return Err(MemoryError::InvalidInput("summary fields are invalid"));
        }
        let source_ids: serde_json::Value = serde_json::from_str(&summary.source_ids)?;
        if !source_ids.is_array() {
            return Err(MemoryError::InvalidInput(
                "summary source_ids must be a JSON array",
            ));
        }
        let mut connection = self.lock_writer()?;
        let transaction = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let changed = transaction.execute(
            "INSERT INTO summaries(id, character_id, text, ts, count, source_ids) VALUES(?1, ?2, ?3, ?4, ?5, ?6) ON CONFLICT(id) DO UPDATE SET text=excluded.text, ts=excluded.ts, count=excluded.count, source_ids=excluded.source_ids WHERE summaries.character_id=excluded.character_id",
            params![summary.id, character_id.as_str(), summary.text, summary.ts, summary.count, summary.source_ids],
        )?;
        if changed == 0 {
            return Err(MemoryError::InvalidInput(
                "summary ID belongs to another character",
            ));
        }
        transaction.commit()?;
        Ok(())
    }

    pub fn get_summary(
        &self,
        character_id: &CharacterId,
        summary_id: &str,
    ) -> Result<Option<SummaryRecord>, MemoryError> {
        self.ensure_scope(character_id)?;
        let connection = self.open_reader(character_id)?;
        Ok(connection.query_row(
            "SELECT id, text, ts, count, source_ids FROM summaries WHERE character_id=?1 AND id=?2",
            params![character_id.as_str(), summary_id],
            |row| Ok(SummaryRecord {
                id: row.get(0)?,
                text: row.get(1)?,
                ts: row.get(2)?,
                count: row.get(3)?,
                source_ids: row.get(4)?,
            }),
        ).optional()?)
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
        let rows = statement.query_map(
            params![character_id.as_str(), limit.clamp(1, 100_000) as i64],
            |row| {
                Ok(SummaryRecord {
                    id: row.get(0)?,
                    text: row.get(1)?,
                    ts: row.get(2)?,
                    count: row.get(3)?,
                    source_ids: row.get(4)?,
                })
            },
        )?;
        let mut items = Vec::new();
        for row in rows {
            items.push(row?);
        }
        Ok(items)
    }

    /// Return all summary IDs for migration verification without a display limit.
    pub fn list_summary_ids(&self, character_id: &CharacterId) -> Result<Vec<String>, MemoryError> {
        self.ensure_scope(character_id)?;
        let connection = self.open_reader(character_id)?;
        let mut statement =
            connection.prepare("SELECT id FROM summaries WHERE character_id=?1 ORDER BY id")?;
        let rows = statement.query_map(params![character_id.as_str()], |row| {
            row.get::<_, String>(0)
        })?;
        let mut ids = Vec::new();
        for row in rows {
            ids.push(row?);
        }
        Ok(ids)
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
            return Err(MemoryError::InvalidInput(
                "voice sample fields are required",
            ));
        }
        let mut connection = self.lock_writer()?;
        let transaction = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let changed = transaction.execute(
            "INSERT INTO voice_samples(id, character_id, text, ts) VALUES(?1, ?2, ?3, ?4) ON CONFLICT(id) DO UPDATE SET text=excluded.text, ts=excluded.ts WHERE voice_samples.character_id=excluded.character_id",
            params![sample.id, character_id.as_str(), sample.text, sample.ts],
        )?;
        if changed == 0 {
            return Err(MemoryError::InvalidInput(
                "voice sample ID belongs to another character",
            ));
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
        let rows = statement.query_map(
            params![character_id.as_str(), limit.clamp(1, 100_000) as i64],
            |row| {
                Ok(VoiceSampleRecord {
                    id: row.get(0)?,
                    text: row.get(1)?,
                    ts: row.get(2)?,
                })
            },
        )?;
        let mut items = Vec::new();
        for row in rows {
            items.push(row?);
        }
        Ok(items)
    }

    /// Return all voice sample IDs for migration verification without a display limit.
    pub fn list_voice_sample_ids(
        &self,
        character_id: &CharacterId,
    ) -> Result<Vec<String>, MemoryError> {
        self.ensure_scope(character_id)?;
        let connection = self.open_reader(character_id)?;
        let mut statement =
            connection.prepare("SELECT id FROM voice_samples WHERE character_id=?1 ORDER BY id")?;
        let rows = statement.query_map(params![character_id.as_str()], |row| {
            row.get::<_, String>(0)
        })?;
        let mut ids = Vec::new();
        for row in rows {
            ids.push(row?);
        }
        Ok(ids)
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
            || habits
                .first_seen_date
                .as_ref()
                .is_some_and(|day| !valid_day_key(day))
            || habits.days.iter().any(|day| !valid_day_key(day))
            || habits.days.iter().collect::<HashSet<_>>().len() != habits.days.len()
        {
            return Err(MemoryError::InvalidInput(
                "habit counters or day keys are outside the supported range",
            ));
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
        #[allow(clippy::type_complexity)]
        let row: Option<(String, i64, i64, Option<i64>, Option<String>, String)> = connection.query_row(
            "SELECT hour_counts, messages, chars, first_seen, first_seen_date, days FROM habits WHERE character_id=?1",
            params![character_id.as_str()],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?, row.get(4)?, row.get(5)?)),
        ).optional()?;
        row.map(
            |(encoded_hours, messages, chars, first_seen, first_seen_date, encoded_days)| {
                let hour_counts: Vec<u64> = serde_json::from_str(&encoded_hours)?;
                let days: Vec<String> = serde_json::from_str(&encoded_days)?;
                if hour_counts.len() != 24
                    || days.len() > 400
                    || messages < 0
                    || chars < 0
                    || days.iter().any(|day| !valid_day_key(day))
                    || days.iter().collect::<HashSet<_>>().len() != days.len()
                    || first_seen_date
                        .as_ref()
                        .is_some_and(|day| !valid_day_key(day))
                {
                    return Err(MemoryError::CorruptDatabase(
                        "stored habit counters are invalid".to_owned(),
                    ));
                }
                Ok(HabitRecord {
                    hour_counts,
                    messages: messages as u64,
                    chars: chars as u64,
                    first_seen,
                    first_seen_date,
                    days,
                })
            },
        )
        .transpose()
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
            return Err(MemoryError::InvalidInput(
                "quarantine reason, payload, and timestamp must be valid",
            ));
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
        let id = if inserted > 0 {
            transaction.last_insert_rowid()
        } else {
            0
        };
        transaction.commit()?;
        Ok(id)
    }
}
