//! classification methods exposed by the PyO3 self-awareness runtime.
use super::super::*;

#[pymethods]
impl PySelfAwarenessRuntime {
    /// Record explicit user-confirmed capability evidence through native self-model policy.
    #[allow(clippy::too_many_arguments)]
    pub fn record_user_confirmed_capability_json(
        &self,
        py: Python<'_>,
        character_id: &str,
        capability: &str,
        evidence_id: &str,
        now: f64,
        confidence: f64,
        limit: Option<&str>,
        correction: bool,
    ) -> PyResult<String> {
        let id = CharacterId::new(character_id.to_owned())
            .map_err(|error| PyValueError::new_err(error.to_string()))?;
        let capability = capability.to_owned();
        let evidence_id = evidence_id.to_owned();
        let limit = limit.map(str::to_owned);
        self.with_runtime(
            "record_user_confirmed_capability_json",
            py,
            character_id,
            move |runtime| {
                runtime
                    .record_user_confirmed_capability(
                        &id,
                        &capability,
                        &evidence_id,
                        now,
                        confidence,
                        limit.as_deref(),
                        correction,
                    )
                    .map_err(|error| PyValueError::new_err(error.to_string()))
            },
        )
    }

    /// Apply tool evidence and a bounded reflection hint through native self-model policy.
    pub fn observe_tool_evidence_json(
        &self,
        py: Python<'_>,
        character_id: &str,
        tools_json: &str,
        hint_json: Option<&str>,
        now: f64,
    ) -> PyResult<String> {
        let id = CharacterId::new(character_id.to_owned())
            .map_err(|error| PyValueError::new_err(error.to_string()))?;
        let tools_json = tools_json.to_owned();
        let hint_json = hint_json.map(str::to_owned);
        self.with_runtime(
            "observe_tool_evidence_json",
            py,
            character_id,
            move |runtime| {
                runtime
                    .observe_tool_evidence_json(&id, &tools_json, hint_json.as_deref(), now)
                    .map_err(|error| PyValueError::new_err(error.to_string()))
            },
        )
    }

    /// Return only model-proposed signals not already accepted for this character.
    /// Unsupported model tags are skipped on purpose (see `parse_supported_model_signals`).
    pub fn unseen_model_signals_json(
        &self,
        py: Python<'_>,
        id: &str,
        signals_json: &str,
    ) -> PyResult<String> {
        let id = CharacterId::new(id.to_owned())
            .map_err(|error| PyValueError::new_err(error.to_string()))?;
        let names: Vec<String> = serde_json::from_str(signals_json)
            .map_err(|error| PyValueError::new_err(error.to_string()))?;
        let signals = parse_supported_model_signals(&names);
        let scope = id.clone();
        self.with_runtime(
            "unseen_model_signals_json",
            py,
            scope.as_str(),
            move |runtime| {
                let unseen = runtime
                    .unseen_model_signals(&id, &signals)
                    .map_err(|error| PyValueError::new_err(error.to_string()))?;
                let names: Vec<&str> = unseen.iter().map(|signal| signal.as_str()).collect();
                serde_json::to_string(&names)
                    .map_err(|error| PyValueError::new_err(error.to_string()))
            },
        )
    }

    /// Return only unseen model signals as a native Python list.
    pub fn unseen_model_signals(
        &self,
        py: Python<'_>,
        id: &str,
        names: Vec<String>,
    ) -> PyResult<Vec<String>> {
        let id = CharacterId::new(id.to_owned())
            .map_err(|error| PyValueError::new_err(error.to_string()))?;
        let signals = parse_supported_model_signals(&names);
        let scope = id.clone();
        self.with_runtime("unseen_model_signals", py, scope.as_str(), move |runtime| {
            let unseen = runtime
                .unseen_model_signals(&id, &signals)
                .map_err(|error| PyValueError::new_err(error.to_string()))?;
            Ok(unseen
                .into_iter()
                .map(|signal| signal.as_str().to_owned())
                .collect())
        })
    }

    /// Return the canonical model-signal evidence weight owned by Rust.
    pub fn default_model_signal_weight(&self) -> f64 {
        crate::DEFAULT_MODEL_SIGNAL_WEIGHT
    }

    /// Read immutable baseline traits as a native Python dictionary.
    pub fn baseline_traits<'py>(&self, py: Python<'py>, id: &str) -> PyResult<Bound<'py, PyDict>> {
        let id = CharacterId::new(id.to_owned())
            .map_err(|error| PyValueError::new_err(error.to_string()))?;
        let scope = id.clone();
        let traits = self.with_runtime("baseline_traits", py, scope.as_str(), move |runtime| {
            runtime
                .baseline_traits(&id)
                .map_err(|error| PyValueError::new_err(error.to_string()))
        })?;
        let result = PyDict::new(py);
        for (name, value) in traits {
            result.set_item(name, value)?;
        }
        Ok(result)
    }

    /// Read one character's immutable baseline traits without mutating runtime time.
    pub fn baseline_traits_json(&self, py: Python<'_>, id: &str) -> PyResult<String> {
        let id = CharacterId::new(id.to_owned())
            .map_err(|error| PyValueError::new_err(error.to_string()))?;
        let scope = id.clone();
        self.with_runtime("baseline_traits_json", py, scope.as_str(), move |runtime| {
            let traits = runtime
                .baseline_traits(&id)
                .map_err(|error| PyValueError::new_err(error.to_string()))?;
            serde_json::to_string(&traits).map_err(|error| PyValueError::new_err(error.to_string()))
        })
    }

    /// Classify raw user text into typed emotion inputs in Rust.
    pub fn classify_user_message_json(&self, py: Python<'_>, text: &str) -> PyResult<String> {
        py.detach(move || {
            let signals: Vec<&str> = crate::classifier::classify_user_message(text)
                .iter()
                .map(|signal| signal.as_str())
                .collect();
            serde_json::to_string(&signals)
                .map_err(|error| PyValueError::new_err(error.to_string()))
        })
    }

    /// Classify raw user text and return a native Python list of signal names.
    pub fn classify_user_message(&self, py: Python<'_>, text: &str) -> PyResult<Vec<String>> {
        py.detach(move || {
            Ok(crate::classifier::classify_user_message(text)
                .into_iter()
                .map(|signal| signal.as_str().to_owned())
                .collect())
        })
    }

    /// Classify explicit character-style feedback in Rust.
    pub fn classify_feedback(&self, py: Python<'_>, text: &str) -> Option<String> {
        py.detach(move || {
            crate::classifier::classify_feedback(text).map(|category| category.as_str().to_owned())
        })
    }

    /// Select interaction-memory candidates from a typed Python sequence.
    pub fn interaction_memory_candidates(
        &self,
        py: Python<'_>,
        names: Vec<String>,
    ) -> PyResult<Vec<(String, f64)>> {
        py.detach(move || {
            let signals = parse_signals_strict(names)?;
            Ok(crate::memory::interaction_memory_candidates(&signals)
                .into_iter()
                .map(|(name, score)| (name.to_owned(), score))
                .collect())
        })
    }

    /// Calculate the qualifying reply-memory impact from a typed emotion sequence.
    pub fn reply_memory_impact(
        &self,
        py: Python<'_>,
        emotions: Vec<String>,
        intensity: f64,
        text: &str,
    ) -> Option<f64> {
        py.detach(move || crate::memory::reply_memory_impact(&emotions, intensity, text))
    }

    /// Normalize reply metadata and return a native Python tuple/list structure.
    pub fn normalize_reply_emotions(
        &self,
        py: Python<'_>,
        emotions: Vec<String>,
        intensity: f64,
    ) -> PyResult<(Vec<String>, f64)> {
        py.detach(move || {
            crate::events::normalize_reply_emotions(emotions, intensity)
                .map_err(PyValueError::new_err)
        })
    }

    /// Classify reply emotion using typed Python emotion/config containers.
    pub fn classify_reply_emotion(
        &self,
        py: Python<'_>,
        text: &str,
        emotions: &Bound<'_, PyAny>,
        config: &Bound<'_, PyAny>,
    ) -> PyResult<Option<(String, i64)>> {
        let json = py.import("json")?;
        let emotions_json: String = json.call_method1("dumps", (emotions,))?.extract()?;
        let config_json: String = json.call_method1("dumps", (config,))?.extract()?;
        py.detach(move || {
            let emotions: serde_json::Value = serde_json::from_str(&emotions_json)
                .map_err(|error| PyValueError::new_err(error.to_string()))?;
            let config: serde_json::Value = serde_json::from_str(&config_json)
                .map_err(|error| PyValueError::new_err(error.to_string()))?;
            if !emotions.is_array() || !config.is_object() {
                return Err(PyValueError::new_err(
                    "reply emotion classifier payload has invalid shape",
                ));
            }
            Ok(crate::classifier::classify_reply_emotion(
                text, &emotions, &config,
            ))
        })
    }

    /// Select high-signal interaction memories using the native memory policy.
    pub fn interaction_memory_candidates_json(
        &self,
        py: Python<'_>,
        signals_json: &str,
    ) -> PyResult<String> {
        py.detach(move || {
            let names: Vec<String> = serde_json::from_str(signals_json)
                .map_err(|error| PyValueError::new_err(error.to_string()))?;
            let signals = parse_signals_strict(names)?;
            let candidates = crate::memory::interaction_memory_candidates(&signals);
            serde_json::to_string(&candidates)
                .map_err(|error| PyValueError::new_err(error.to_string()))
        })
    }

    /// Calculate the native impact for a qualifying reply memory.
    pub fn reply_memory_impact_json(
        &self,
        py: Python<'_>,
        emotions_json: &str,
        intensity: f64,
        text: &str,
    ) -> PyResult<String> {
        py.detach(move || {
            let emotions: Vec<String> = serde_json::from_str(emotions_json)
                .map_err(|error| PyValueError::new_err(error.to_string()))?;
            let impact = crate::memory::reply_memory_impact(&emotions, intensity, text);
            serde_json::to_string(&impact).map_err(|error| PyValueError::new_err(error.to_string()))
        })
    }

    /// Normalize model reply metadata using the Rust-owned reply vocabulary and bounds.
    pub fn normalize_reply_emotions_json(
        &self,
        py: Python<'_>,
        emotions_json: &str,
        intensity: f64,
    ) -> PyResult<String> {
        py.detach(move || {
            let emotions: Vec<String> = serde_json::from_str(emotions_json)
                .map_err(|error| PyValueError::new_err(error.to_string()))?;
            let normalized = crate::events::normalize_reply_emotions(emotions, intensity)
                .map_err(PyValueError::new_err)?;
            serde_json::to_string(&normalized)
                .map_err(|error| PyValueError::new_err(error.to_string()))
        })
    }

    /// Classify weak reply-text emotion hints using the supplied validated library projection.
    pub fn classify_reply_emotion_json(
        &self,
        py: Python<'_>,
        text: &str,
        emotions_json: &str,
        config_json: &str,
    ) -> PyResult<String> {
        py.detach(move || {
            let emotions: serde_json::Value = serde_json::from_str(emotions_json)
                .map_err(|error| PyValueError::new_err(error.to_string()))?;
            let config: serde_json::Value = serde_json::from_str(config_json)
                .map_err(|error| PyValueError::new_err(error.to_string()))?;
            if !emotions.is_array() || !config.is_object() {
                return Err(PyValueError::new_err(
                    "reply emotion classifier payload has invalid shape",
                ));
            }
            let result = crate::classifier::classify_reply_emotion(text, &emotions, &config);
            serde_json::to_string(&result).map_err(|error| PyValueError::new_err(error.to_string()))
        })
    }
}
