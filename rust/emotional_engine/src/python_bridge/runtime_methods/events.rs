//! events methods exposed by the PyO3 self-awareness runtime.
use super::super::*;

#[pymethods]
impl PySelfAwarenessRuntime {
    #[new]
    #[allow(clippy::new_without_default)]
    pub fn new() -> Self {
        Self {
            runtimes: Arc::new(RwLock::new(HashMap::new())),
        }
    }

    /// Prepare a validated create/reinforce memory event entirely in Rust.
    #[allow(clippy::too_many_arguments)]
    pub fn prepare_memory_event_json(
        &self,
        py: Python<'_>,
        character_id: &str,
        kind: &str,
        text: &str,
        impact: f64,
        now: f64,
        signal: Option<&str>,
    ) -> PyResult<String> {
        let id = CharacterId::new(character_id.to_owned())
            .map_err(|error| PyValueError::new_err(error.to_string()))?;
        let kind = kind.to_owned();
        let text = text.to_owned();
        let signal = signal.map(str::to_owned);
        self.with_runtime(
            "prepare_memory_event_json",
            py,
            character_id,
            move |runtime| {
                let payload = runtime
                    .prepare_memory_event(&id, &kind, &text, impact, now, signal.as_deref())
                    .map_err(|error| PyValueError::new_err(error.to_string()))?;
                serde_json::to_string(&payload)
                    .map_err(|error| PyValueError::new_err(error.to_string()))
            },
        )
    }

    /// Prepare a memory event and return its payload as a native Python mapping.
    #[allow(clippy::too_many_arguments)]
    pub fn prepare_memory_event<'py>(
        &self,
        py: Python<'py>,
        character_id: &str,
        kind: &str,
        text: &str,
        impact: f64,
        now: f64,
        signal: Option<&str>,
    ) -> PyResult<Option<Bound<'py, PyAny>>> {
        let id = CharacterId::new(character_id.to_owned())
            .map_err(|error| PyValueError::new_err(error.to_string()))?;
        let kind = kind.to_owned();
        let text = text.to_owned();
        let signal = signal.map(str::to_owned);
        let encoded =
            self.with_runtime("prepare_memory_event", py, character_id, move |runtime| {
                let payload = runtime
                    .prepare_memory_event(&id, &kind, &text, impact, now, signal.as_deref())
                    .map_err(|error| PyValueError::new_err(error.to_string()))?;
                payload
                    .map(|value| {
                        serde_json::to_string(&value)
                            .map_err(|error| PyValueError::new_err(error.to_string()))
                    })
                    .transpose()
            })?;
        match encoded {
            Some(value) => Ok(Some(py.import("json")?.call_method1("loads", (value,))?)),
            None => Ok(None),
        }
    }

    /// Build a deterministic character-scoped ID for a new emotional memory.
    pub fn legacy_memory_id(
        &self,
        character_id: &str,
        kind: &str,
        signal: Option<&str>,
        text: &str,
    ) -> PyResult<String> {
        crate::identity::CharacterId::new(character_id.to_owned())
            .map_err(|error| PyValueError::new_err(error.to_string()))?;
        if kind != "interaction" && kind != "kira_emotion" {
            return Err(PyValueError::new_err("unsupported emotional memory kind"));
        }
        if kind == "kira_emotion" && signal.is_some() {
            return Err(PyValueError::new_err(
                "character emotion memory cannot carry a user signal",
            ));
        }
        if let Some(value) = signal {
            if crate::events::UserSignal::parse(value).is_none() {
                return Err(PyValueError::new_err("unsupported emotional memory signal"));
            }
        }
        Ok(crate::legacy_import::memory_id(
            character_id,
            kind,
            signal,
            text,
        ))
    }

    /// Read and migrate legacy emotion files entirely inside the native Rust importer.
    #[pyo3(signature = (profile_json, runtime_state_path, legacy_mood_path, now, runtime_config_json=None))]
    pub fn import_legacy_runtime_files(
        &self,
        py: Python<'_>,
        profile_json: &str,
        runtime_state_path: &str,
        legacy_mood_path: &str,
        now: f64,
        runtime_config_json: Option<&str>,
    ) -> PyResult<String> {
        let profile: CharacterProfile = serde_json::from_str(profile_json)
            .map_err(|error| PyValueError::new_err(error.to_string()))?;
        let runtime_key = profile.id.as_str().to_owned();
        self.with_runtime(
            "import_legacy_runtime_files",
            py,
            &runtime_key,
            move |runtime| {
                let imported = crate::legacy_import::convert_files(
                    &profile,
                    runtime_state_path,
                    legacy_mood_path,
                    now,
                )
                .map_err(PyValueError::new_err)?;
                let default_engine = EmotionalEngine::new(now).map_err(PyValueError::new_err)?;
                let config = match runtime_config_json {
                    Some(payload) => payload.to_owned(),
                    None => default_engine
                        .to_runtime_config_json()
                        .map_err(PyValueError::new_err)?,
                };
                let engine = EmotionalEngine::from_snapshot_parts(
                    &imported.emotional_state_json,
                    &config,
                    now,
                )
                .map_err(PyValueError::new_err)?;
                let mut imported_runtime = SelfAwarenessRuntime::new();
                imported_runtime
                    .register_with_engine(profile.clone(), engine)
                    .map_err(|error| PyValueError::new_err(error.to_string()))?;
                imported_runtime
                    .restore_memories(&profile.id, &imported.memories_json, now.floor() as i64)
                    .map_err(|error| PyValueError::new_err(error.to_string()))?;
                imported_runtime
                    .restore_learning_json(&profile.id, &imported.learning_json, now)
                    .map_err(|error| PyValueError::new_err(error.to_string()))?;
                let aggregate = imported_runtime
                    .aggregate_snapshot_json(&profile.id, now)
                    .map_err(|error| PyValueError::new_err(error.to_string()))?;
                // This runtime handle is scoped to this character; install the migrated aggregate atomically.
                runtime
                    .restore_aggregate_json(&profile.id, &aggregate, now)
                    .map_err(|error| PyValueError::new_err(error.to_string()))?;
                Ok(aggregate)
            },
        )
    }

    #[pyo3(signature = (profile_json, now, runtime_config_json=None, emotional_state_json=None))]
    pub fn register_json(
        &self,
        py: Python<'_>,
        profile_json: &str,
        now: f64,
        runtime_config_json: Option<&str>,
        emotional_state_json: Option<&str>,
    ) -> PyResult<String> {
        let profile: CharacterProfile =
            serde_json::from_str(profile_json).map_err(|e| PyValueError::new_err(e.to_string()))?;
        let runtime_key = profile.id.as_str().to_owned();
        self.with_runtime("register_json", py, &runtime_key, move |runtime| {
            let default_engine = EmotionalEngine::new(now).map_err(PyValueError::new_err)?;
            let default_state = default_engine
                .to_state_json()
                .map_err(PyValueError::new_err)?;
            let config = match runtime_config_json {
                Some(payload) => payload.to_owned(),
                None => default_engine
                    .to_runtime_config_json()
                    .map_err(PyValueError::new_err)?,
            };
            let state = emotional_state_json.unwrap_or(&default_state);
            let engine = EmotionalEngine::from_snapshot_parts(state, &config, now)
                .map_err(PyValueError::new_err)?;
            runtime
                .register_with_engine(profile, engine)
                .map_err(|e| PyValueError::new_err(e.to_string()))?;
            Ok("registered".to_owned())
        })
    }

    /// Apply a typed Python event mapping; returns false for a duplicate event ID.
    pub fn apply_event(&self, py: Python<'_>, payload: &Bound<'_, PyDict>) -> PyResult<bool> {
        let json = py.import("json")?;
        let encoded: String = json.call_method1("dumps", (payload,))?.extract()?;
        let event: EmotionEvent = serde_json::from_str(&encoded)
            .map_err(|error| PyValueError::new_err(error.to_string()))?;
        let runtime_key = event.character_id.as_str().to_owned();
        self.with_runtime("apply_event", py, &runtime_key, move |runtime| {
            runtime
                .apply_event(&event)
                .map_err(|error| PyValueError::new_err(error.to_string()))
        })
    }

    /// Apply a canonical typed event envelope; returns false when its ID was already accepted.
    pub fn apply_event_json(&self, py: Python<'_>, payload: &str) -> PyResult<bool> {
        let event: EmotionEvent = serde_json::from_str(payload)
            .map_err(|error| PyValueError::new_err(error.to_string()))?;
        let runtime_key = event.character_id.clone();
        self.with_runtime("apply_event_json", py, &runtime_key, move |runtime| {
            runtime
                .apply_event(&event)
                .map_err(|error| PyValueError::new_err(error.to_string()))
        })
    }

    /// Observe typed signal lists without a JSON-string boundary.
    pub fn observe_user_turn(
        &self,
        py: Python<'_>,
        id: &str,
        signals: Vec<String>,
        model_signals: Vec<String>,
        weight: f64,
        now: f64,
    ) -> PyResult<()> {
        self.with_runtime("observe_user_turn", py, id, move |runtime| {
            let id = CharacterId::new(id.to_owned())
                .map_err(|error| PyValueError::new_err(error.to_string()))?;
            let turn = UserTurn {
                signals: parse_signals_strict(signals)?,
                model_signals: parse_signals_strict(model_signals)?,
                model_weight: weight,
            };
            runtime
                .observe_user_turn(&id, &turn, now)
                .map_err(|error| PyValueError::new_err(error.to_string()))
        })
    }

    /// Observe typed reply emotion names without a JSON-string boundary.
    pub fn observe_reply(
        &self,
        py: Python<'_>,
        id: &str,
        emotions: Vec<String>,
        intensity: f64,
        now: f64,
    ) -> PyResult<()> {
        self.with_runtime("observe_reply", py, id, move |runtime| {
            let id = CharacterId::new(id.to_owned())
                .map_err(|error| PyValueError::new_err(error.to_string()))?;
            runtime
                .observe_reply(
                    &id,
                    &ReplyObservation {
                        emotions,
                        intensity,
                    },
                    now,
                )
                .map_err(|error| PyValueError::new_err(error.to_string()))
        })
    }

    pub fn observe_user_turn_json(
        &self,
        py: Python<'_>,
        id: &str,
        signals_json: &str,
        model_signals_json: &str,
        weight: f64,
        now: f64,
    ) -> PyResult<()> {
        self.with_runtime("observe_user_turn_json", py, id, move |runtime| {
            let id = CharacterId::new(id.to_owned())
                .map_err(|e| PyValueError::new_err(e.to_string()))?;
            let signals: Vec<String> = serde_json::from_str(signals_json)
                .map_err(|e| PyValueError::new_err(e.to_string()))?;
            let model_names: Vec<String> = serde_json::from_str(model_signals_json)
                .map_err(|e| PyValueError::new_err(e.to_string()))?;
            let turn = UserTurn {
                signals: parse_signals_strict(signals)?,
                model_signals: parse_signals_strict(model_names)?,
                model_weight: weight,
            };
            runtime
                .observe_user_turn(&id, &turn, now)
                .map_err(|e| PyValueError::new_err(e.to_string()))
        })
    }

    pub fn observe_reply_json(
        &self,
        py: Python<'_>,
        id: &str,
        emotions_json: &str,
        intensity: f64,
        now: f64,
    ) -> PyResult<()> {
        self.with_runtime("observe_reply_json", py, id, move |runtime| {
            let id = CharacterId::new(id.to_owned())
                .map_err(|e| PyValueError::new_err(e.to_string()))?;
            let emotions: Vec<String> = serde_json::from_str(emotions_json)
                .map_err(|e| PyValueError::new_err(e.to_string()))?;
            runtime
                .observe_reply(
                    &id,
                    &ReplyObservation {
                        emotions,
                        intensity,
                    },
                    now,
                )
                .map_err(|e| PyValueError::new_err(e.to_string()))
        })
    }
}
