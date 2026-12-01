use super::*;

impl MemoryStore {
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
            |row| {
                Ok(crate::vectors::PendingVector {
                    fact_id: row.get(0)?,
                    text: row.get(1)?,
                })
            },
        )?;
        let mut batch = Vec::new();
        for row in rows {
            batch.push(row?);
        }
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
        if model_tag.trim().is_empty()
            || values.is_empty()
            || values.len() > 65_536
            || values.iter().any(|value| !value.is_finite())
            || now < 0
        {
            return Err(MemoryError::InvalidInput(
                "vector contract or values are invalid",
            ));
        }
        let quantized = crate::vectors::QuantizedVector::from_f32(values)
            .ok_or(MemoryError::InvalidInput("vector cannot be quantized"))?;
        let dimensions = values.len() as i64;
        let mut connection = self.lock_writer()?;
        let transaction = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let existing: Option<(String, i64, i64)> = transaction
            .query_row(
                "SELECT model_tag,dim,version FROM embedding_indexes WHERE character_id=?1",
                params![character_id.as_str()],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
            )
            .optional()?;
        let contract_changed = existing.as_ref().is_some_and(|(tag, dim, version)| {
            tag != model_tag || *dim != dimensions || *version != i64::from(index_version)
        });
        if contract_changed {
            transaction.execute(
                "DELETE FROM vectors WHERE character_id=?1",
                params![character_id.as_str()],
            )?;
            transaction.execute("UPDATE meta SET value='0' WHERE key='vector_count'", [])?;
            transaction.execute(
                "DELETE FROM embedding_indexes WHERE character_id=?1",
                params![character_id.as_str()],
            )?;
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
        *self
            .vector_index
            .lock()
            .map_err(|_| MemoryError::LockPoisoned)? = None;
        Ok(())
    }

    /// Similarity is restricted to supplied lexical candidates when the corpus exceeds
    /// the in-memory flat-index cap; smaller corpora use a quantized in-process flat index.
    #[allow(clippy::too_many_arguments)]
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
        if query.is_empty() || query.iter().any(|value| !value.is_finite()) || candidates.is_empty()
        {
            return Ok(Vec::new());
        }
        let connection = self.open_reader(character_id)?;
        let contract: Option<(String, i64, i64)> = connection
            .query_row(
                "SELECT model_tag,dim,version FROM embedding_indexes WHERE character_id=?1",
                params![character_id.as_str()],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
            )
            .optional()?;
        let Some((tag, dim, version)) = contract else {
            return Ok(Vec::new());
        };
        if tag != model_tag || dim != query.len() as i64 || version != i64::from(index_version) {
            return Ok(Vec::new());
        }
        let count: i64 = connection
            .query_row(
                "SELECT value FROM meta WHERE key='vector_count'",
                [],
                |row| row.get::<_, String>(0),
            )?
            .parse()
            .map_err(|_| {
                MemoryError::CorruptDatabase("invalid vector count metadata".to_owned())
            })?;
        if count < 0 {
            return Err(MemoryError::CorruptDatabase(
                "negative vector count metadata".to_owned(),
            ));
        }
        let allowed: HashSet<String> = candidates.iter().cloned().collect();
        if count as usize <= flat_index_cap.max(1) {
            let contract = crate::vectors::VectorContract {
                model_tag: tag,
                dimensions: dim as usize,
                index_version,
            };
            let mut cached = self
                .vector_index
                .lock()
                .map_err(|_| MemoryError::LockPoisoned)?;
            if cached
                .as_ref()
                .is_none_or(|index| index.contract() != &contract)
            {
                let mut index =
                    crate::vectors::FlatVectorIndex::new(contract, flat_index_cap.max(1));
                let mut statement = connection.prepare(
                    "SELECT fact_id,quantized,scale FROM vectors WHERE character_id=?1 AND model_tag=?2 AND dim=?3",
                )?;
                let rows =
                    statement.query_map(params![character_id.as_str(), model_tag, dim], |row| {
                        Ok((
                            row.get::<_, String>(0)?,
                            row.get::<_, Vec<u8>>(1)?,
                            row.get::<_, f32>(2)?,
                        ))
                    })?;
                for row in rows {
                    let (id, bytes, scale) = row?;
                    if let Some(vector) = crate::vectors::QuantizedVector::from_bytes(&bytes, scale)
                    {
                        let _ = index.insert(id, vector);
                    }
                }
                *cached = Some(index);
            }
            return Ok(cached
                .as_ref()
                .map(|index| index.search(query, Some(&allowed), limit.max(1)))
                .unwrap_or_default());
        }
        let mut scores = Vec::new();
        for chunk in candidates.chunks(400) {
            let placeholders = (0..chunk.len())
                .map(|index| format!("?{}", index + 4))
                .collect::<Vec<_>>()
                .join(",");
            let sql = format!(
                "SELECT fact_id,quantized,scale FROM vectors
                 WHERE character_id=?1 AND model_tag=?2 AND dim=?3 AND fact_id IN ({placeholders})"
            );
            let mut values: Vec<rusqlite::types::Value> = Vec::with_capacity(chunk.len() + 3);
            values.push(character_id.as_str().to_owned().into());
            values.push(model_tag.to_owned().into());
            values.push(dim.into());
            values.extend(chunk.iter().cloned().map(Into::into));
            let mut statement = connection.prepare(&sql)?;
            let rows = statement.query_map(rusqlite::params_from_iter(values), |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, Vec<u8>>(1)?,
                    row.get::<_, f32>(2)?,
                ))
            })?;
            for row in rows {
                let (id, bytes, scale) = row?;
                if let Some(vector) = crate::vectors::QuantizedVector::from_bytes(&bytes, scale) {
                    if let Some(score) = vector.cosine(query) {
                        scores.push((id, score));
                    }
                }
            }
        }
        scores.sort_by(|left, right| {
            right
                .1
                .total_cmp(&left.1)
                .then_with(|| left.0.cmp(&right.0))
        });
        scores.truncate(limit.max(1));
        Ok(scores)
    }
}
