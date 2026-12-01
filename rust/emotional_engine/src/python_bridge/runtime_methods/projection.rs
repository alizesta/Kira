//! projection methods exposed by the PyO3 self-awareness runtime.
use super::super::*;

#[pymethods]
impl PySelfAwarenessRuntime {
    pub fn observe_feedback(
        &self,
        py: Python<'_>,
        id: &str,
        category: &str,
        now: f64,
    ) -> PyResult<()> {
        self.with_runtime("observe_feedback", py, id, move |runtime| {
            let id = CharacterId::new(id.to_owned())
                .map_err(|e| PyValueError::new_err(e.to_string()))?;
            let category = FeedbackCategory::parse(category)
                .ok_or_else(|| PyValueError::new_err("unknown feedback category"))?;
            runtime
                .observe_feedback(&id, category, now)
                .map_err(|e| PyValueError::new_err(e.to_string()))
        })
    }

    /// Select delivery behaviour in the native Rust policy for one registered character.
    /// Decide behavior from a typed mood dictionary and return a native Python mapping.
    pub fn decide_behavior<'py>(
        &self,
        py: Python<'py>,
        id: &str,
        user_text: &str,
        mood: &Bound<'_, PyDict>,
        mode_name: &str,
        initiative: &str,
    ) -> PyResult<Bound<'py, PyAny>> {
        let json = py.import("json")?;
        let mood_json: String = json.call_method1("dumps", (mood,))?.extract()?;
        let encoded =
            self.decide_behavior_json(py, id, user_text, &mood_json, mode_name, initiative)?;
        py.import("json")?.call_method1("loads", (encoded,))
    }

    pub fn decide_behavior_json(
        &self,
        py: Python<'_>,
        id: &str,
        user_text: &str,
        mood_json: &str,
        mode_name: &str,
        initiative: &str,
    ) -> PyResult<String> {
        self.with_runtime("decide_behavior_json", py, id, move |runtime| {
            let id = CharacterId::new(id.to_owned())
                .map_err(|error| PyValueError::new_err(error.to_string()))?;
            // A registered character is required; this prevents ambient/global policy state.
            runtime
                .learning_json(&id)
                .map_err(|error| PyValueError::new_err(error.to_string()))?;
            let mood: serde_json::Value = serde_json::from_str(mood_json)
                .map_err(|error| PyValueError::new_err(error.to_string()))?;
            if !mood.is_object() {
                return Err(PyValueError::new_err(
                    "behavior mood payload must be an object",
                ));
            }
            if let Some(scope) = mood.get("character_id").and_then(serde_json::Value::as_str) {
                if scope != id.as_str() {
                    return Err(PyValueError::new_err("behavior character scope mismatch"));
                }
            }
            let decision = behavior::decide(user_text, &mood, mode_name, initiative);
            serde_json::to_string(&decision)
                .map_err(|error| PyValueError::new_err(error.to_string()))
        })
    }

    /// Return the production snapshot as a Python dictionary, not an encoded JSON string.
    pub fn production_snapshot<'py>(
        &self,
        py: Python<'py>,
        id: &str,
        now: f64,
        query: Option<&str>,
    ) -> PyResult<Bound<'py, PyAny>> {
        let encoded = self.with_runtime("production_snapshot", py, id, move |runtime| {
            let id = CharacterId::new(id.to_owned())
                .map_err(|error| PyValueError::new_err(error.to_string()))?;
            runtime
                .production_snapshot_json(&id, now, query)
                .map_err(|error| PyValueError::new_err(error.to_string()))
        })?;
        py.import("json")?.call_method1("loads", (encoded,))
    }

    /// Return the stable production snapshot DTO from the native character aggregate.
    pub fn production_snapshot_json(
        &self,
        py: Python<'_>,
        id: &str,
        now: f64,
        query: Option<&str>,
    ) -> PyResult<String> {
        self.with_runtime("production_snapshot_json", py, id, move |runtime| {
            let id = CharacterId::new(id.to_owned())
                .map_err(|error| PyValueError::new_err(error.to_string()))?;
            runtime
                .production_snapshot_json(&id, now, query)
                .map_err(|error| PyValueError::new_err(error.to_string()))
        })
    }

    /// Return a validated, versioned emotion projection for Initiative.
    pub fn initiative_projection_json(
        &self,
        py: Python<'_>,
        id: &str,
        now: f64,
    ) -> PyResult<String> {
        self.with_runtime("initiative_projection_json", py, id, move |runtime| {
            let character_id = CharacterId::new(id.to_owned())
                .map_err(|error| PyValueError::new_err(error.to_string()))?;
            let raw = runtime
                .production_snapshot_json(&character_id, now, None)
                .map_err(|error| PyValueError::new_err(error.to_string()))?;
            let snapshot: serde_json::Value = serde_json::from_str(&raw)
                .map_err(|error| PyValueError::new_err(error.to_string()))?;
            let dominant_state = snapshot
                .get("emotion")
                .and_then(serde_json::Value::as_str)
                .ok_or_else(|| PyValueError::new_err("emotion projection has no dominant state"))?;
            let intensity = snapshot
                .get("intensity")
                .and_then(serde_json::Value::as_f64)
                .ok_or_else(|| PyValueError::new_err("emotion projection has no intensity"))?;
            let energy = snapshot
                .get("energy")
                .and_then(serde_json::Value::as_f64)
                .ok_or_else(|| PyValueError::new_err("emotion projection has no energy"))?;
            let age = snapshot
                .get("age")
                .and_then(serde_json::Value::as_f64)
                .ok_or_else(|| PyValueError::new_err("emotion projection has no activity age"))?;
            let projection = kira_core::EmotionProjection {
                contract_version: kira_core::CROSS_DOMAIN_CONTRACT_VERSION,
                character_id,
                observed_at: now,
                dominant_state: dominant_state.to_owned(),
                intensity,
                energy,
                last_interaction_at: if age < 1.0e8 {
                    Some((now - age).max(0.0))
                } else {
                    None
                },
            };
            projection
                .validate()
                .map_err(|error| PyValueError::new_err(error.to_string()))?;
            serde_json::to_string(&projection)
                .map_err(|error| PyValueError::new_err(error.to_string()))
        })
    }

    /// Return the character view as a native Python dictionary.
    pub fn view<'py>(&self, py: Python<'py>, id: &str, now: f64) -> PyResult<Bound<'py, PyAny>> {
        let encoded = self.view_json(py, id, now)?;
        py.import("json")?.call_method1("loads", (encoded,))
    }

    pub fn view_json(&self, py: Python<'_>, id: &str, now: f64) -> PyResult<String> {
        self.with_runtime("view_json", py, id, move |runtime| {
        let id =
            CharacterId::new(id.to_owned()).map_err(|e| PyValueError::new_err(e.to_string()))?;
        let view = runtime
            .view(&id, now)
            .map_err(|e| PyValueError::new_err(e.to_string()))?;
        let learning_projection: serde_json::Value = serde_json::from_str(
            &runtime
                .learning_json(&id)
                .map_err(|e| PyValueError::new_err(e.to_string()))?,
        )
        .map_err(|e| PyValueError::new_err(e.to_string()))?;
        let projection = serde_json::json!({
            "character_id": view.character_id.as_str(), "display_name": view.display_name,
            "identity_version": view.identity_version, "emotional_state_json": view.emotional_state_json,
            "verified_capabilities": view.verified_capabilities, "inferred_capabilities": view.inferred_capabilities,
            "unknown_capabilities": view.unknown_capabilities, "limits": view.limits,
            "active_reflection": view.active_reflection, "memory_count": view.memory_count,
            "learning": learning_projection
        });
        serde_json::to_string(&projection).map_err(|e| PyValueError::new_err(e.to_string()))
        })
    }

    pub fn replace_self_model_json(
        &self,
        py: Python<'_>,
        id: &str,
        payload: &str,
        now: f64,
    ) -> PyResult<()> {
        self.with_runtime("replace_self_model_json", py, id, move |runtime| {
            let id = CharacterId::new(id.to_owned())
                .map_err(|e| PyValueError::new_err(e.to_string()))?;
            let model: SelfModel =
                serde_json::from_str(payload).map_err(|e| PyValueError::new_err(e.to_string()))?;
            runtime
                .replace_self_model(&id, model, now)
                .map_err(|e| PyValueError::new_err(e.to_string()))
        })
    }

    pub fn record_uncertainty(&self, py: Python<'_>, id: &str) -> PyResult<u64> {
        self.with_runtime("record_uncertainty", py, id, move |runtime| {
            let id = CharacterId::new(id.to_owned())
                .map_err(|e| PyValueError::new_err(e.to_string()))?;
            runtime
                .record_uncertainty(&id)
                .map_err(|e| PyValueError::new_err(e.to_string()))
        })
    }

    pub fn record_error_json(
        &self,
        py: Python<'_>,
        id: &str,
        evidence_ids_json: &str,
        now: i64,
    ) -> PyResult<u64> {
        self.with_runtime("record_error_json", py, id, move |runtime| {
            let id = CharacterId::new(id.to_owned())
                .map_err(|e| PyValueError::new_err(e.to_string()))?;
            let evidence_ids: Vec<String> = serde_json::from_str(evidence_ids_json)
                .map_err(|e| PyValueError::new_err(e.to_string()))?;
            runtime
                .record_error(&id, &evidence_ids, now)
                .map_err(|e| PyValueError::new_err(e.to_string()))
        })
    }

    pub fn record_verified_correction_json(
        &self,
        py: Python<'_>,
        id: &str,
        evidence_ids_json: &str,
        now: i64,
    ) -> PyResult<u64> {
        self.with_runtime("record_verified_correction_json", py, id, move |runtime| {
            let id = CharacterId::new(id.to_owned())
                .map_err(|e| PyValueError::new_err(e.to_string()))?;
            let evidence_ids: Vec<String> = serde_json::from_str(evidence_ids_json)
                .map_err(|e| PyValueError::new_err(e.to_string()))?;
            runtime
                .record_verified_correction(&id, &evidence_ids, now)
                .map_err(|e| PyValueError::new_err(e.to_string()))
        })
    }

    pub fn publish_reflection_json(
        &self,
        py: Python<'_>,
        id: &str,
        payload: &str,
        now: i64,
    ) -> PyResult<()> {
        self.with_runtime("publish_reflection_json", py, id, move |runtime| {
            let id = CharacterId::new(id.to_owned())
                .map_err(|e| PyValueError::new_err(e.to_string()))?;
            let hint: ReflectionHint =
                serde_json::from_str(payload).map_err(|e| PyValueError::new_err(e.to_string()))?;
            runtime
                .publish_reflection(&id, hint, now)
                .map_err(|e| PyValueError::new_err(e.to_string()))
        })
    }
}
