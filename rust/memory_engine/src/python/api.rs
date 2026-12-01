use super::*;
use kira_core::MessageAffect;

#[pymethods]
impl PyMemoryEngine {
    #[new]
    #[pyo3(signature = (data_dir, character_id, timeout_ms=150))]
    fn new(data_dir: &str, character_id: &str, timeout_ms: u64) -> PyResult<Self> {
        let character_id = CharacterId::new(character_id.to_owned())
            .map_err(|error| map_error(MemoryError::from(error)))?;
        let trace_id = character_id.as_str().to_owned();
        let store = kira_core::telemetry::measure_result(
            "memory_engine",
            "open_store",
            None,
            vec![("character_id".to_owned(), trace_id)],
            || MemoryStore::open(Path::new(data_dir), &character_id),
        )
        .map_err(map_error)?;
        Ok(Self {
            store: Arc::new(store),
            character_id,
            timeout_ms: timeout_ms.clamp(10, 5_000),
            observation_worker: std::sync::Mutex::new(None),
        })
    }

    #[getter]
    fn character_id(&self) -> String {
        self.character_id.as_str().to_owned()
    }

    fn database_path(&self, py: Python<'_>) -> PyResult<String> {
        let store = Arc::clone(&self.store);
        let character = self.character_id.clone();
        kira_core::telemetry::measure_result(
            "memory_engine",
            "database_path",
            None,
            vec![(
                "character_id".to_owned(),
                self.character_id.as_str().to_owned(),
            )],
            || {
                py.detach(move || {
                    store
                        .database_path(&character)
                        .map(|path| path.to_string_lossy().into_owned())
                })
            },
        )
        .map_err(map_error)
    }

    #[allow(clippy::too_many_arguments)]
    fn observe_message(
        &self,
        py: Python<'_>,
        message_id: &str,
        role: &str,
        content: &str,
        now: i64,
        local_date: &str,
        local_hour: u8,
        assistant_style_ok: bool,
    ) -> PyResult<Option<String>> {
        let store = Arc::clone(&self.store);
        let character = self.character_id.clone();
        let message_id = message_id.to_owned();
        let role = role.to_owned();
        let content = content.to_owned();
        let flags = ObservationFlags {
            local_date: local_date.to_owned(),
            local_hour,
            assistant_style_ok,
        };
        let trace_id = character.as_str().to_owned();
        kira_core::telemetry::measure_result(
            "memory_engine",
            "observe_message",
            None,
            vec![("character_id".to_owned(), trace_id)],
            || {
                py.detach(move || {
                    ingest::observe_message(
                        &store,
                        &character,
                        &message_id,
                        &role,
                        &content,
                        now,
                        &flags,
                    )
                    .and_then(|report| {
                        report
                            .map(|value| {
                                serde_json::to_string(&json!({
                                    "facts_added": value.facts_added,
                                    "moments_added": value.moments_added,
                                    "language_rules_added": value.language_rules_added,
                                    "voice_sample_added": value.voice_sample_added,
                                    "joke_added": value.joke_added,
                                    "habit_updated": value.habit_updated
                                }))
                            })
                            .transpose()
                            .map_err(MemoryError::from)
                    })
                })
                .map_err(map_error)
            },
        )
    }

    fn normalize_text(&self, value: &str) -> String {
        crate::text::normalize(value)
    }

    fn current_value(
        &self,
        py: Python<'_>,
        predicate: &str,
        subject: &str,
        now: i64,
    ) -> PyResult<Option<String>> {
        let store = Arc::clone(&self.store);
        let character = self.character_id.clone();
        let predicate = predicate.to_owned();
        let subject = subject.to_owned();
        let timeout = self.timeout_ms;
        kira_core::telemetry::measure_result(
            "memory_engine",
            "current_value",
            None,
            vec![(
                "character_id".to_owned(),
                self.character_id.as_str().to_owned(),
            )],
            || {
                py.detach(move || {
                    bounded_read(store, timeout, move |store| {
                        store.current_value(&character, &subject, &predicate, now)
                    })
                })
            },
        )
    }

    fn query_from_context(&self, context_json: &str) -> PyResult<String> {
        query_from_context(context_json)
    }

    #[pyo3(signature = (older_json, voice_samples, now, query, budget, query_vector_json=None, model_tag=None, index_version=1, top_k=6))]
    #[allow(clippy::too_many_arguments)]
    fn build_block(
        &self,
        py: Python<'_>,
        older_json: &str,
        voice_samples: bool,
        now: i64,
        query: Option<String>,
        budget: usize,
        query_vector_json: Option<String>,
        model_tag: Option<String>,
        index_version: u32,
        top_k: usize,
    ) -> PyResult<String> {
        let query_vector = match query_vector_json {
            Some(raw) => Some(
                serde_json::from_str::<Vec<f32>>(&raw)
                    .map_err(|error| PyValueError::new_err(error.to_string()))?,
            ),
            None => None,
        };
        let value = parse_json(older_json, "older messages")?;
        let rows = value
            .as_array()
            .ok_or_else(|| PyValueError::new_err("older messages must be a JSON array"))?;
        let mut older = Vec::with_capacity(rows.len().min(500));
        for row in rows.iter().take(500) {
            let object = row
                .as_object()
                .ok_or_else(|| PyValueError::new_err("older message must be an object"))?;
            older.push(OlderMessage {
                role: object
                    .get("role")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_owned(),
                content: object
                    .get("content")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_owned(),
            });
        }
        let store = Arc::clone(&self.store);
        let character = self.character_id.clone();
        let timeout = self.timeout_ms;
        kira_core::telemetry::measure_result(
            "memory_engine",
            "build_block",
            None,
            vec![(
                "character_id".to_owned(),
                self.character_id.as_str().to_owned(),
            )],
            || {
                py.detach(move || {
                    bounded_read(store, timeout, move |store| {
                        prompt::build_block_hybrid(
                            &store,
                            &character,
                            &older,
                            voice_samples,
                            now,
                            query.as_deref(),
                            query_vector.as_deref(),
                            model_tag.as_deref(),
                            index_version,
                            top_k,
                            budget,
                        )
                    })
                })
            },
        )
    }

    fn list_items(
        &self,
        py: Python<'_>,
        include_archived: bool,
        limit: usize,
        now: i64,
    ) -> PyResult<String> {
        let store = Arc::clone(&self.store);
        let character = self.character_id.clone();
        let timeout = self.timeout_ms;
        kira_core::telemetry::measure_result(
            "memory_engine",
            "list_items",
            None,
            vec![(
                "character_id".to_owned(),
                self.character_id.as_str().to_owned(),
            )],
            || {
                py.detach(move || {
                    bounded_read(store, timeout, move |store| {
                        let items = lifecycle::list_items(
                            &store,
                            &character,
                            include_archived,
                            limit.clamp(1, 10_000),
                            now,
                        )?;
                        serde_json::to_string(&Value::Array(
                            items
                                .into_iter()
                                .map(|item| {
                                    json!({
                                        "id": item.id, "group": item.group, "kind": item.kind,
                                        "text": item.text, "ts": item.ts, "archived": item.archived
                                    })
                                })
                                .collect(),
                        ))
                        .map_err(MemoryError::from)
                    })
                })
            },
        )
    }

    fn initiative_candidates_json(&self, py: Python<'_>, now: i64) -> PyResult<String> {
        let store = Arc::clone(&self.store);
        let character = self.character_id.clone();
        let timeout = self.timeout_ms;
        let trace_id = character.as_str().to_owned();
        kira_core::telemetry::measure_result(
            "memory_engine",
            "initiative_candidates",
            None,
            vec![("character_id".to_owned(), trace_id)],
            || {
                py.detach(move || {
                    bounded_read(store, timeout, move |store| {
                        let candidates = lifecycle::initiative_candidates(&store, &character, now)?;
                        serde_json::to_string(&candidates).map_err(MemoryError::from)
                    })
                })
            },
        )
    }

    fn update_item(&self, py: Python<'_>, item_id: &str, text: &str, now: i64) -> PyResult<bool> {
        let store = Arc::clone(&self.store);
        let character = self.character_id.clone();
        let id = item_id.to_owned();
        let text = text.to_owned();
        kira_core::telemetry::measure_result(
            "memory_engine",
            "update_item",
            None,
            vec![(
                "character_id".to_owned(),
                self.character_id.as_str().to_owned(),
            )],
            || py.detach(move || lifecycle::update_item(&store, &character, &id, &text, now)),
        )
        .map_err(map_error)
    }

    fn delete_item(&self, py: Python<'_>, item_id: &str) -> PyResult<bool> {
        let store = Arc::clone(&self.store);
        let character = self.character_id.clone();
        let id = item_id.to_owned();
        kira_core::telemetry::measure_result(
            "memory_engine",
            "delete_item",
            None,
            vec![(
                "character_id".to_owned(),
                self.character_id.as_str().to_owned(),
            )],
            || py.detach(move || lifecycle::delete_item(&store, &character, &id)),
        )
        .map_err(map_error)
    }

    fn add_note(&self, py: Python<'_>, text: &str, now: i64) -> PyResult<String> {
        let store = Arc::clone(&self.store);
        let character = self.character_id.clone();
        let text = text.to_owned();
        kira_core::telemetry::measure_result(
            "memory_engine",
            "add_note",
            None,
            vec![(
                "character_id".to_owned(),
                self.character_id.as_str().to_owned(),
            )],
            || {
                py.detach(move || {
                    lifecycle::add_note(&store, &character, &text, None, now)
                        .map(|fact| fact.id.to_string())
                })
            },
        )
        .map_err(map_error)
    }

    fn forget_conversation(&self, py: Python<'_>) -> PyResult<usize> {
        let store = Arc::clone(&self.store);
        let character = self.character_id.clone();
        kira_core::telemetry::measure_result(
            "memory_engine",
            "forget_conversation",
            None,
            vec![(
                "character_id".to_owned(),
                self.character_id.as_str().to_owned(),
            )],
            || py.detach(move || lifecycle::forget_conversation(&store, &character)),
        )
        .map_err(map_error)
    }

    fn forget_all(&self, py: Python<'_>, history_watermark: &str) -> PyResult<()> {
        let store = Arc::clone(&self.store);
        let character = self.character_id.clone();
        let watermark = history_watermark.to_owned();
        kira_core::telemetry::measure_result(
            "memory_engine",
            "forget_all",
            None,
            vec![(
                "character_id".to_owned(),
                self.character_id.as_str().to_owned(),
            )],
            || py.detach(move || lifecycle::forget_all(&store, &character, &watermark)),
        )
        .map_err(map_error)
    }

    fn needs_summary(&self, py: Python<'_>, total: usize, window: usize) -> PyResult<bool> {
        let store = Arc::clone(&self.store);
        let character = self.character_id.clone();
        let timeout = self.timeout_ms;
        kira_core::telemetry::measure_result(
            "memory_engine",
            "needs_summary",
            None,
            vec![(
                "character_id".to_owned(),
                self.character_id.as_str().to_owned(),
            )],
            || {
                py.detach(move || {
                    bounded_read(store, timeout, move |store| {
                        lifecycle::needs_summary(&store, &character, total, window)
                    })
                })
            },
        )
    }

    fn maintain(&self, py: Python<'_>, rows_json: &str, window: usize, now: i64) -> PyResult<bool> {
        let value = parse_json(rows_json, "history rows")?;
        let rows = value
            .as_array()
            .ok_or_else(|| PyValueError::new_err("history rows must be an array"))?;
        let mut messages = Vec::with_capacity(rows.len().min(10_000));
        for row in rows.iter().take(10_000) {
            let object = row
                .as_object()
                .ok_or_else(|| PyValueError::new_err("history row must be an object"))?;
            let message_id = object
                .get("id")
                .map(|v| {
                    if let Some(s) = v.as_str() {
                        s.to_owned()
                    } else {
                        v.to_string()
                    }
                })
                .unwrap_or_default();
            let state_labels = if let Some(raw_affect) = object.get("affect") {
                let affect: MessageAffect =
                    serde_json::from_value(raw_affect.clone()).map_err(|error| {
                        PyValueError::new_err(format!("invalid message affect: {error}"))
                    })?;
                affect
                    .validate()
                    .map_err(|error| PyValueError::new_err(error.to_string()))?;
                if affect.character_id != self.character_id || affect.message_id != message_id {
                    return Err(PyValueError::new_err(
                        "message affect character or message ID mismatch",
                    ));
                }
                affect.state_labels
            } else {
                object
                    .get("state_labels")
                    .and_then(Value::as_array)
                    .map(|items| {
                        items
                            .iter()
                            .filter_map(Value::as_str)
                            .map(str::to_owned)
                            .collect()
                    })
                    .unwrap_or_default()
            };
            messages.push(HistoryMessage {
                id: message_id,
                role: object
                    .get("role")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_owned(),
                content: object
                    .get("content")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_owned(),
                state_labels,
            });
        }
        let store = Arc::clone(&self.store);
        let character = self.character_id.clone();
        kira_core::telemetry::measure_result(
            "memory_engine",
            "maintain",
            None,
            vec![(
                "character_id".to_owned(),
                self.character_id.as_str().to_owned(),
            )],
            || py.detach(move || lifecycle::maintain(&store, &character, &messages, window, now)),
        )
        .map_err(map_error)
    }
}
