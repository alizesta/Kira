use super::*;

#[pymethods]
impl PyMemoryEngine {
    fn flush_observations(&self, py: Python<'_>) -> PyResult<String> {
        let sender = self.observation_sender()?;
        kira_core::telemetry::measure_result(
            "memory_engine",
            "flush_observations",
            None,
            vec![(
                "character_id".to_owned(),
                self.character_id.as_str().to_owned(),
            )],
            || {
                py.detach(move || {
                    let errors = flush_observations(sender)?;
                    serde_json::to_string(&errors).map_err(|error| error.to_string())
                })
            },
        )
        .map_err(PyValueError::new_err)
    }

    fn stop_observation_worker(&self, py: Python<'_>) -> PyResult<String> {
        let worker = self
            .observation_worker
            .lock()
            .map_err(|_| MemoryEngineError::new_err("native observation worker lock is poisoned"))?
            .take();
        match worker {
            None => Ok("[]".to_owned()),
            Some(worker) => kira_core::telemetry::measure_result(
                "memory_engine",
                "stop_observation_worker",
                None,
                vec![(
                    "character_id".to_owned(),
                    self.character_id.as_str().to_owned(),
                )],
                || {
                    py.detach(move || {
                        let errors = worker.shutdown()?;
                        serde_json::to_string(&errors).map_err(|error| error.to_string())
                    })
                },
            )
            .map_err(PyValueError::new_err),
        }
    }

    fn get_cursor(&self, py: Python<'_>, key: &str) -> PyResult<Option<String>> {
        if !matches!(key, "history_watermark" | "writer_cursor" | "summarized") {
            return Err(PyValueError::new_err("unsupported memory cursor"));
        }
        let store = Arc::clone(&self.store);
        let character = self.character_id.clone();
        let key = key.to_owned();
        let timeout = self.timeout_ms;
        kira_core::telemetry::measure_result(
            "memory_engine",
            "get_cursor",
            None,
            vec![(
                "character_id".to_owned(),
                self.character_id.as_str().to_owned(),
            )],
            || {
                py.detach(move || {
                    bounded_read(store, timeout, move |store| {
                        store.get_meta(&character, &key)
                    })
                })
            },
        )
    }

    fn set_cursor(&self, py: Python<'_>, key: &str, value: &str) -> PyResult<()> {
        if !matches!(key, "writer_cursor" | "summarized") {
            return Err(PyValueError::new_err("unsupported memory cursor"));
        }
        let store = Arc::clone(&self.store);
        let character = self.character_id.clone();
        let key = key.to_owned();
        let value = value.to_owned();
        kira_core::telemetry::measure_result(
            "memory_engine",
            "set_cursor",
            None,
            vec![(
                "character_id".to_owned(),
                self.character_id.as_str().to_owned(),
            )],
            || py.detach(move || store.set_meta(&character, &key, &value)),
        )
        .map_err(map_error)
    }

    fn stats_json(&self, py: Python<'_>) -> PyResult<String> {
        let store = Arc::clone(&self.store);
        let character = self.character_id.clone();
        let timeout = self.timeout_ms;
        kira_core::telemetry::measure_result(
            "memory_engine",
            "stats_json",
            None,
            vec![(
                "character_id".to_owned(),
                self.character_id.as_str().to_owned(),
            )],
            || {
                py.detach(move || bounded_read(store, timeout, move |store| {
            let stats = lifecycle::stats(&store, &character)?;
            serde_json::to_string(&json!({
                "active_facts":stats.active_facts,"archived_facts":stats.archived_facts,
                "superseded_facts":stats.superseded_facts,"uncertain_facts":stats.uncertain_facts,
                "summaries":stats.summaries,"voice_samples":stats.voice_samples,
                "habits_messages":stats.habits_messages,"archived_this_sweep":stats.archived_this_sweep,
                "quarantine_items":stats.quarantine_items,"history_watermark":stats.history_watermark,
                "retention_policy":stats.retention_policy
            })).map_err(MemoryError::from)
        }))
            },
        )
    }

    fn health_json(&self, py: Python<'_>) -> PyResult<String> {
        let store = Arc::clone(&self.store);
        let character = self.character_id.clone();
        let timeout = self.timeout_ms;
        kira_core::telemetry::measure_result(
            "memory_engine",
            "health_json",
            None,
            vec![(
                "character_id".to_owned(),
                self.character_id.as_str().to_owned(),
            )],
            || {
                py.detach(move || bounded_read(store, timeout, move |store| {
            store.integrity_check(&character)?;
            Ok(json!({"ok":true,"character_id":character.as_str(),"schema_version":crate::SCHEMA_VERSION}).to_string())
        }))
            },
        )
    }

    /// Flush the WAL and create a verified rotating backup during graceful shutdown.
    fn checkpoint_and_backup(&self, py: Python<'_>) -> PyResult<String> {
        let store = Arc::clone(&self.store);
        let character = self.character_id.clone();
        let trace_id = character.as_str().to_owned();
        kira_core::telemetry::measure_result(
            "memory_engine",
            "checkpoint_and_backup",
            None,
            vec![("character_id".to_owned(), trace_id)],
            || {
                py.detach(move || {
                    store
                        .checkpoint_and_backup(&character)
                        .map(|path| path.to_string_lossy().into_owned())
                })
                .map_err(map_error)
            },
        )
    }

    fn rebuild_index(&self, py: Python<'_>) -> PyResult<usize> {
        let store = Arc::clone(&self.store);
        let character = self.character_id.clone();
        kira_core::telemetry::measure_result(
            "memory_engine",
            "rebuild_index",
            None,
            vec![(
                "character_id".to_owned(),
                self.character_id.as_str().to_owned(),
            )],
            || py.detach(move || store.rebuild_index(&character)),
        )
        .map_err(map_error)
    }
}
