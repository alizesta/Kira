use super::*;

#[pymethods]
impl PyMemoryEngine {
    fn ingest_model_facts(
        &self,
        py: Python<'_>,
        batch_id: &str,
        raw_json: &str,
        sources_json: &str,
        now: i64,
    ) -> PyResult<Option<String>> {
        let sources_value = parse_json(sources_json, "model fact sources")?;
        let rows = sources_value
            .as_array()
            .ok_or_else(|| PyValueError::new_err("model fact sources must be an array"))?;
        let mut sources = Vec::with_capacity(rows.len().min(2_000));
        for row in rows.iter().take(2_000) {
            let object = row
                .as_object()
                .ok_or_else(|| PyValueError::new_err("model fact source must be an object"))?;
            sources.push(ModelSource {
                source_id: object
                    .get("source_id")
                    .map(|v| {
                        if let Some(s) = v.as_str() {
                            s.to_owned()
                        } else {
                            v.to_string()
                        }
                    })
                    .unwrap_or_default(),
                speaker: object
                    .get("speaker")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_owned(),
                text: object
                    .get("text")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_owned(),
            });
        }
        let store = Arc::clone(&self.store);
        let character = self.character_id.clone();
        let batch_id = batch_id.to_owned();
        let raw_json = raw_json.to_owned();
        kira_core::telemetry::measure_result(
            "memory_engine",
            "ingest_model_facts",
            None,
            vec![(
                "character_id".to_owned(),
                self.character_id.as_str().to_owned(),
            )],
            || {
                py.detach(move || {
                    ingest::ingest_model_facts(
                        &store, &character, &batch_id, &raw_json, &sources, now,
                    )
                    .map(|report| {
                        report.map(|item| {
                            json!({"accepted":item.accepted,"rejected":item.rejected}).to_string()
                        })
                    })
                })
            },
        )
        .map_err(map_error)
    }

    #[allow(clippy::too_many_arguments)]
    fn retrieve(
        &self,
        py: Python<'_>,
        query: &str,
        query_vector_json: Option<String>,
        model_tag: Option<String>,
        index_version: u32,
        limit: usize,
        now: i64,
    ) -> PyResult<String> {
        let vector = match query_vector_json {
            Some(raw) => Some(
                serde_json::from_str::<Vec<f32>>(&raw)
                    .map_err(|error| PyValueError::new_err(error.to_string()))?,
            ),
            None => None,
        };
        let store = Arc::clone(&self.store);
        let character = self.character_id.clone();
        let query = query.to_owned();
        let timeout = self.timeout_ms;
        let trace_id = character.as_str().to_owned();
        kira_core::telemetry::measure_result(
            "memory_engine",
            "retrieve",
            None,
            vec![("character_id".to_owned(), trace_id)],
            || {
                py.detach(move || {
                    bounded_read(store, timeout, move |store| {
                        let results = store.retrieve_hybrid(
                            &character,
                            &query,
                            vector.as_deref(),
                            model_tag.as_deref(),
                            index_version,
                            limit,
                            now,
                            2_000,
                            20_000,
                        )?;
                        let values = results
                            .into_iter()
                            .map(|item| {
                                json!({
                                    "id": item.id, "text": item.text, "score": item.score,
                                    "pinned": item.pinned, "earlier_value": item.earlier_value
                                })
                            })
                            .collect();
                        serde_json::to_string(&Value::Array(values)).map_err(MemoryError::from)
                    })
                })
            },
        )
    }

    fn pending_vector_batch(&self, py: Python<'_>, limit: usize) -> PyResult<String> {
        let store = Arc::clone(&self.store);
        let character = self.character_id.clone();
        let timeout = self.timeout_ms;
        kira_core::telemetry::measure_result(
            "memory_engine",
            "pending_vector_batch",
            None,
            vec![(
                "character_id".to_owned(),
                self.character_id.as_str().to_owned(),
            )],
            || {
                py.detach(move || {
                    bounded_read(store, timeout, move |store| {
                        let batch = store.pending_vector_batch(&character, limit)?;
                        serde_json::to_string(
                            &batch
                                .iter()
                                .map(|item| json!({"fact_id":item.fact_id,"text":item.text}))
                                .collect::<Vec<_>>(),
                        )
                        .map_err(MemoryError::from)
                    })
                })
            },
        )
    }

    fn save_vector(
        &self,
        py: Python<'_>,
        fact_id: &str,
        model_tag: &str,
        index_version: u32,
        vector_json: &str,
        now: i64,
    ) -> PyResult<()> {
        let vector: Vec<f32> = serde_json::from_str(vector_json)
            .map_err(|error| PyValueError::new_err(error.to_string()))?;
        let store = Arc::clone(&self.store);
        let character = self.character_id.clone();
        let fact_id = FactId::parse(&character, fact_id.to_owned()).map_err(map_error)?;
        let model_tag = model_tag.to_owned();
        kira_core::telemetry::measure_result(
            "memory_engine",
            "save_vector",
            None,
            vec![(
                "character_id".to_owned(),
                self.character_id.as_str().to_owned(),
            )],
            || {
                py.detach(move || {
                    store.save_vector(
                        &character,
                        &fact_id,
                        &model_tag,
                        index_version,
                        &vector,
                        now,
                    )
                })
            },
        )
        .map_err(map_error)
    }

    #[allow(clippy::too_many_arguments)]
    fn enqueue_observation(
        &self,
        message_id: &str,
        role: &str,
        content: &str,
        now: i64,
        local_date: &str,
        local_hour: u8,
        assistant_style_ok: bool,
    ) -> PyResult<()> {
        let flags = ObservationFlags {
            local_date: local_date.to_owned(),
            local_hour: local_hour.min(23),
            assistant_style_ok,
        };
        let mut slot = self.observation_worker.lock().map_err(|_| {
            MemoryEngineError::new_err("native observation worker lock is poisoned")
        })?;
        if slot.is_none() {
            *slot = Some(
                ObservationWorker::start(Arc::clone(&self.store), self.character_id.clone())
                    .map_err(MemoryEngineError::new_err)?,
            );
        }
        slot.as_ref()
            .ok_or_else(|| MemoryEngineError::new_err("native observation worker is unavailable"))?
            .enqueue(
                message_id.to_owned(),
                role.to_owned(),
                content.to_owned(),
                now.max(0),
                flags,
            )
            .map_err(MemoryEngineError::new_err)
    }

    fn backfill_history_batch(
        &self,
        py: Python<'_>,
        rows_json: &str,
        now: i64,
    ) -> PyResult<String> {
        let sender = self.observation_sender()?;
        let rows_json = rows_json.to_owned();
        kira_core::telemetry::measure_result(
            "memory_engine",
            "backfill_history_batch",
            None,
            vec![(
                "character_id".to_owned(),
                self.character_id.as_str().to_owned(),
            )],
            || py.detach(move || enqueue_backfill(sender, rows_json, now.max(0))),
        )
        .map_err(PyValueError::new_err)
    }
}
