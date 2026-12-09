//! persistence methods exposed by the PyO3 self-awareness runtime.
use super::super::*;

fn runtime_config_differs(
    stored_aggregate: &serde_json::Value,
    runtime_config_json: Option<&str>,
) -> Result<bool, String> {
    let Some(config_json) = runtime_config_json else {
        return Ok(false);
    };
    let configured: serde_json::Value = serde_json::from_str(config_json)
        .map_err(|error| format!("runtime config JSON is invalid: {error}"))?;
    Ok(stored_aggregate.get("runtime_config") != Some(&configured))
}


/// Persist one aggregate using the same non-decreasing timestamp used to capture it.
/// Callers must keep the character runtime lock for this whole operation.
fn save_current_checkpoint(
    runtime: &mut SelfAwarenessRuntime,
    id: &CharacterId,
    directory: &Path,
    requested_now: f64,
) -> Result<String, String> {
    let captured_at = runtime
        .effective_timestamp(id, requested_now)
        .map_err(|error| error.to_string())?;
    let aggregate = runtime
        .aggregate_snapshot_json(id, captured_at)
        .map_err(|error| error.to_string())?;
    let path = crate::journaled_store::save_checkpoint(directory, id, captured_at, &aggregate)?;
    Ok(path.to_string_lossy().into_owned())
}

fn production_snapshot_and_save(
    runtime: &mut SelfAwarenessRuntime,
    id: &CharacterId,
    directory: &Path,
    now: f64,
    query: Option<&str>,
) -> Result<String, String> {
    // Projection advances transient state (for example, reflection expiry). Capture and
    // persist it while the caller still owns this character's Rust runtime mutex.
    let now = runtime.effective_timestamp(id, now).map_err(|error| error.to_string())?;
    let projection = runtime
        .production_snapshot_json(id, now, query)
        .map_err(|error| error.to_string())?;
    let aggregate = runtime
        .aggregate_snapshot_json(id, now)
        .map_err(|error| error.to_string())?;
    crate::journaled_store::save_checkpoint(directory, id, now, &aggregate)?;
    Ok(projection)
}

#[pymethods]
impl PySelfAwarenessRuntime {
    pub fn restore_memories_json(
        &self,
        py: Python<'_>,
        id: &str,
        payload: &str,
        now: i64,
    ) -> PyResult<()> {
        self.with_runtime("restore_memories_json", py, id, move |runtime| {
            let id = CharacterId::new(id.to_owned())
                .map_err(|e| PyValueError::new_err(e.to_string()))?;
            runtime
                .restore_memories(&id, payload, now)
                .map_err(|e| PyValueError::new_err(e.to_string()))
        })
    }

    pub fn recall_memories_json(
        &self,
        py: Python<'_>,
        id: &str,
        query: Option<&str>,
        now: i64,
        limit: usize,
    ) -> PyResult<String> {
        self.with_runtime("recall_memories_json", py, id, move |runtime| {
            let id = CharacterId::new(id.to_owned())
                .map_err(|e| PyValueError::new_err(e.to_string()))?;
            let records = runtime
                .recall_memories(&id, query, now, limit)
                .map_err(|e| PyValueError::new_err(e.to_string()))?;
            serde_json::to_string(&records).map_err(|e| PyValueError::new_err(e.to_string()))
        })
    }

    pub fn memories_json(&self, py: Python<'_>, id: &str, now: i64) -> PyResult<String> {
        self.with_runtime("memories_json", py, id, move |runtime| {
            let id = CharacterId::new(id.to_owned())
                .map_err(|e| PyValueError::new_err(e.to_string()))?;
            runtime
                .memories_json(&id, now)
                .map_err(|e| PyValueError::new_err(e.to_string()))
        })
    }

    pub fn snapshot_json(&self, py: Python<'_>, id: &str, now: f64) -> PyResult<String> {
        self.with_runtime("snapshot_json", py, id, move |runtime| {
            let id = CharacterId::new(id.to_owned())
                .map_err(|e| PyValueError::new_err(e.to_string()))?;
            runtime
                .aggregate_snapshot_json(&id, now)
                .map_err(|e| PyValueError::new_err(e.to_string()))
        })
    }

    pub fn restore_snapshot_json(
        &self,
        py: Python<'_>,
        id: &str,
        payload: &str,
        now: f64,
    ) -> PyResult<()> {
        self.with_runtime("restore_snapshot_json", py, id, move |runtime| {
            let id = CharacterId::new(id.to_owned())
                .map_err(|e| PyValueError::new_err(e.to_string()))?;
            runtime
                .restore_aggregate_json(&id, payload, now)
                .map_err(|e| PyValueError::new_err(e.to_string()))
        })
    }

    /// Persist the complete native aggregate and rotate its validated recovery generation.
    /// Persist a validated aggregate checkpoint and append its journal record atomically.
    pub fn save_persisted_snapshot(
        &self,
        py: Python<'_>,
        id: &str,
        directory: &str,
        now: f64,
    ) -> PyResult<String> {
        let save_directory = Path::new(directory).to_path_buf();
        self.with_runtime("save_persisted_snapshot", py, id, move |runtime| {
            let id = CharacterId::new(id.to_owned())
                .map_err(|error| PyValueError::new_err(error.to_string()))?;
            save_current_checkpoint(runtime, &id, &save_directory, now)
                .map_err(PyValueError::new_err)
        })
    }

    /// Project current state and persist that exact generation under one character lock.
    #[pyo3(signature = (id, directory, now, query=None))]
    pub fn production_snapshot_and_save<'py>(
        &self,
        py: Python<'py>,
        id: &str,
        directory: &str,
        now: f64,
        query: Option<&str>,
    ) -> PyResult<Bound<'py, PyAny>> {
        let encoded = self.with_runtime(
            "production_snapshot_and_save",
            py,
            id,
            move |runtime| {
                let id = CharacterId::new(id.to_owned())
                    .map_err(|error| PyValueError::new_err(error.to_string()))?;
                production_snapshot_and_save(runtime, &id, Path::new(directory), now, query)
                    .map_err(PyValueError::new_err)
            },
        )?;
        py.import("json")?.call_method1("loads", (encoded,))
    }

    /// Restore the newest valid per-character sidecar; a rejected candidate leaves Rust state unchanged.
    #[pyo3(signature = (id, directory, now, runtime_config_json=None, minimum_captured_at=0.0))]
    pub fn restore_persisted_snapshot(
        &self,
        py: Python<'_>,
        id: &str,
        directory: &str,
        now: f64,
        runtime_config_json: Option<&str>,
        minimum_captured_at: f64,
    ) -> PyResult<f64> {
        if !now.is_finite()
            || now < 0.0
            || !minimum_captured_at.is_finite()
            || minimum_captured_at < 0.0
            || minimum_captured_at > now
        {
            return Err(PyValueError::new_err(
                "emotion recovery timestamp range is invalid",
            ));
        }
        self.with_runtime("restore_persisted_snapshot", py, id, move |runtime| {
            let id = CharacterId::new(id.to_owned())
                .map_err(|error| PyValueError::new_err(error.to_string()))?;
            if let Some((captured_at, payload)) =
                crate::journaled_store::load_checkpoint(Path::new(directory), &id)
                    .map_err(PyValueError::new_err)?
            {
                if captured_at < minimum_captured_at || captured_at > now {
                    return Err(PyValueError::new_err(
                        "SQLite emotion checkpoint is outside the requested recovery window",
                    ));
                }
                let candidate = crate::persistence::StoredEnvelope {
                    schema_version: crate::persistence::SIDECAR_SCHEMA_VERSION,
                    captured_at,
                    value: serde_json::json!({
                        "schema_version": crate::persistence::SIDECAR_SCHEMA_VERSION,
                        "character_id": id.as_str(),
                        "captured_at": captured_at,
                        "aggregate": serde_json::from_str::<serde_json::Value>(&payload)
                            .map_err(|error| PyValueError::new_err(error.to_string()))?
                    }),
                };
                restore_stored_envelope(runtime, &id, &candidate, now, runtime_config_json)
                    .map_err(PyValueError::new_err)?;
                return Ok(captured_at);
            }
            let candidates = crate::persistence::load_sidecar_candidates(
                Path::new(directory),
                &id,
                minimum_captured_at,
                now,
            )
            .map_err(PyValueError::new_err)?;
            for candidate in candidates {
                match restore_stored_envelope(runtime, &id, &candidate, now, runtime_config_json) {
                    Ok(()) => return Ok(candidate.captured_at),
                    Err(_) => continue,
                }
            }
            Err(PyValueError::new_err(
                "no valid SQLite checkpoint or legacy sidecar generation is available",
            ))
        })
    }

    /// Open one character by restoring its newest valid generation or importing legacy files once.
    ///
    /// The current directory is written using the stable emotion filename. The legacy directory
    /// and legacy filename variants are read-only migration sources and are never removed.
    #[pyo3(signature = (
        profile_json, directory, legacy_directory, runtime_state_path, legacy_mood_path,
        now, runtime_config_json=None
    ))]
    #[allow(clippy::too_many_arguments)]
    pub fn open_character_json(
        &self,
        py: Python<'_>,
        profile_json: &str,
        directory: &str,
        legacy_directory: &str,
        runtime_state_path: &str,
        legacy_mood_path: &str,
        now: f64,
        runtime_config_json: Option<&str>,
    ) -> PyResult<f64> {
        let profile: CharacterProfile = serde_json::from_str(profile_json)
            .map_err(|error| PyValueError::new_err(error.to_string()))?;
        let id = profile.id.clone();

        // SQLite is the authoritative store. Opening it is read-only; a corrupt
        // database is reported and preserved rather than silently replaced.
        if py.detach(|| crate::journaled_store::has_database(Path::new(directory), &id)) {
            let checkpoint = py.detach(|| {
                crate::journaled_store::load_checkpoint(Path::new(directory), &id)
                    .map_err(PyValueError::new_err)
            })?;
            let (captured_at, payload) = checkpoint.ok_or_else(|| {
                PyValueError::new_err(
                "emotion SQLite database exists without a recoverable checkpoint; file preserved",
            )
            })?;
            let stored_aggregate: serde_json::Value = serde_json::from_str(&payload)
                .map_err(|error| PyValueError::new_err(error.to_string()))?;
            let stored_schema = stored_aggregate
                .get("schema_version")
                .and_then(serde_json::Value::as_u64);
            let runtime_config_changed =
                runtime_config_differs(&stored_aggregate, runtime_config_json)
                    .map_err(PyValueError::new_err)?;
            let candidate = crate::persistence::StoredEnvelope {
                schema_version: crate::persistence::SIDECAR_SCHEMA_VERSION,
                captured_at,
                value: serde_json::json!({
                    "schema_version": crate::persistence::SIDECAR_SCHEMA_VERSION,
                    "character_id": id.as_str(),
                    "captured_at": captured_at,
                    "aggregate": stored_aggregate
                }),
            };
            let restore_id = id.clone();
            self.with_runtime("open_character_json", py, id.as_str(), move |runtime| {
                restore_stored_envelope(runtime, &restore_id, &candidate, now, runtime_config_json)
                    .map_err(PyValueError::new_err)
            })?;
            if stored_schema != Some(u64::from(crate::AGGREGATE_SNAPSHOT_SCHEMA))
                || runtime_config_changed
            {
                let snapshot_id = id.clone();
                let save_directory = Path::new(directory).to_path_buf();
                self.with_runtime("open_character_json", py, id.as_str(), move |runtime| {
                    save_current_checkpoint(runtime, &snapshot_id, &save_directory, now)
                        .map(|_| ())
                        .map_err(PyValueError::new_err)
                })?;
            }
            return Ok(captured_at);
        }

        for source_directory in [directory, legacy_directory] {
            let source = Path::new(source_directory);
            let candidates = py.detach(|| {
                crate::persistence::load_sidecar_candidates(source, &id, 0.0, now)
                    .map_err(PyValueError::new_err)
            })?;
            if candidates.is_empty() {
                if py.detach(|| crate::persistence::has_sidecar_files(source, &id)) {
                    return Err(PyValueError::new_err(
                        "persisted emotion files exist but no valid generation can be restored; preserving files",
                    ));
                }
                continue;
            }

            let mut failures = Vec::new();
            for candidate in candidates {
                let restore_id = id.clone();
                let restore_candidate = candidate.clone();
                let restored =
                    self.with_runtime("open_character_json", py, id.as_str(), move |runtime| {
                        restore_stored_envelope(
                            runtime,
                            &restore_id,
                            &restore_candidate,
                            now,
                            runtime_config_json,
                        )
                        .map_err(PyValueError::new_err)
                    });
                match restored {
                    Ok(()) => {
                        let snapshot_id = id.clone();
                        let save_directory = Path::new(directory).to_path_buf();
                        self.with_runtime(
                            "open_character_json",
                            py,
                            id.as_str(),
                            move |runtime| {
                                save_current_checkpoint(
                                    runtime,
                                    &snapshot_id,
                                    &save_directory,
                                    now,
                                )
                                .map(|_| ())
                                .map_err(PyValueError::new_err)
                            },
                        )?;
                        return Ok(candidate.captured_at);
                    }
                    Err(error) => {
                        failures.push(format!("generation {}: {}", candidate.captured_at, error))
                    }
                }
            }
            return Err(PyValueError::new_err(format!(
                "persisted emotion generations could not be restored ({})",
                failures.join("; ")
            )));
        }

        self.import_legacy_runtime_files(
            py,
            profile_json,
            runtime_state_path,
            legacy_mood_path,
            now,
            runtime_config_json,
        )?;
        let snapshot_id = id.clone();
        let save_directory = Path::new(directory).to_path_buf();
        self.with_runtime("open_character_json", py, id.as_str(), move |runtime| {
            save_current_checkpoint(runtime, &snapshot_id, &save_directory, now)
                .map(|_| ())
                .map_err(PyValueError::new_err)
        })?;
        Ok(now)
    }

    /// Flush one character's current aggregate during orderly application shutdown.
    pub fn close_character(
        &self,
        py: Python<'_>,
        id: &str,
        directory: &str,
        now: f64,
    ) -> PyResult<String> {
        self.save_persisted_snapshot(py, id, directory, now)
    }

    /// Capture a durable pre-transition rollback point from the native aggregate.
    pub fn capture_rollback_point(
        &self,
        py: Python<'_>,
        id: &str,
        directory: &str,
        now: f64,
    ) -> PyResult<String> {
        let save_directory = Path::new(directory).to_path_buf();
        self.with_runtime("capture_rollback_point", py, id, move |runtime| {
            let id = CharacterId::new(id.to_owned())
                .map_err(|error| PyValueError::new_err(error.to_string()))?;
            let captured_at = runtime
                .effective_timestamp(&id, now)
                .map_err(|error| PyValueError::new_err(error.to_string()))?;
            let aggregate = runtime
                .aggregate_snapshot_json(&id, captured_at)
                .map_err(|error| PyValueError::new_err(error.to_string()))?;
            let path = crate::persistence::save_rollback_point(
                &save_directory,
                &id,
                captured_at,
                &aggregate,
            )
            .map_err(PyValueError::new_err)?;
            Ok(path.to_string_lossy().into_owned())
        })
    }

    /// Restore the durable Rust rollback checkpoint without invoking the retired Python engine.
    pub fn restore_rollback_point(
        &self,
        py: Python<'_>,
        id: &str,
        directory: &str,
        now: f64,
    ) -> PyResult<f64> {
        self.with_runtime("restore_rollback_point", py, id, move |runtime| {
            let id = CharacterId::new(id.to_owned())
                .map_err(|error| PyValueError::new_err(error.to_string()))?;
            let (captured_at, aggregate) =
                crate::persistence::load_rollback_point(Path::new(directory), &id, now)
                    .map_err(PyValueError::new_err)?;
            runtime
                .restore_aggregate_json(&id, &aggregate, now)
                .map_err(|error| PyValueError::new_err(error.to_string()))?;
            Ok(captured_at)
        })
    }

    pub fn learning_json(&self, py: Python<'_>, id: &str) -> PyResult<String> {
        self.with_runtime("learning_json", py, id, move |runtime| {
            let id = CharacterId::new(id.to_owned())
                .map_err(|e| PyValueError::new_err(e.to_string()))?;
            runtime
                .learning_json(&id)
                .map_err(|e| PyValueError::new_err(e.to_string()))
        })
    }

    pub fn rollback_learning(
        &self,
        py: Python<'_>,
        id: &str,
        version: u64,
        now: f64,
    ) -> PyResult<u64> {
        self.with_runtime("rollback_learning", py, id, move |runtime| {
            let id = CharacterId::new(id.to_owned())
                .map_err(|e| PyValueError::new_err(e.to_string()))?;
            runtime
                .rollback_learning(&id, version, now)
                .map_err(|e| PyValueError::new_err(e.to_string()))
        })
    }

    pub fn restore_learning_json(
        &self,
        py: Python<'_>,
        id: &str,
        payload: &str,
        now: f64,
    ) -> PyResult<()> {
        self.with_runtime("restore_learning_json", py, id, move |runtime| {
            let id = CharacterId::new(id.to_owned())
                .map_err(|e| PyValueError::new_err(e.to_string()))?;
            runtime
                .restore_learning_json(&id, payload, now)
                .map_err(|e| PyValueError::new_err(e.to_string()))
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn persisted_runtime_config_refresh_is_only_requested_for_a_real_change() {
        let stored = serde_json::json!({"runtime_config": {"decay_rate": 0.8}});
        assert!(!runtime_config_differs(&stored, None).unwrap());
        assert!(!runtime_config_differs(&stored, Some(r#"{"decay_rate":0.8}"#)).unwrap());
        assert!(runtime_config_differs(&stored, Some(r#"{"decay_rate":1.4}"#)).unwrap());
        assert!(runtime_config_differs(&stored, Some("{invalid")).is_err());
    }


    #[test]
    fn save_checkpoint_uses_the_effective_character_timestamp_when_wall_clock_lags() {
        use std::collections::BTreeMap;
        use std::time::{SystemTime, UNIX_EPOCH};

        let id = CharacterId::new("kira".to_owned()).unwrap();
        let profile = CharacterProfile {
            id: id.clone(),
            display_name: "Kira".to_owned(),
            identity_version: 1,
            baseline_traits: BTreeMap::new(),
        };
        let logical_now = 1_700_000_000.000_001_f64;
        let mut runtime = SelfAwarenessRuntime::new();
        runtime.register(profile, logical_now).unwrap();

        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let directory = std::env::temp_dir().join(format!(
            "kira-emotion-logical-clock-{}-{nonce}",
            std::process::id()
        ));

        save_current_checkpoint(&mut runtime, &id, &directory, 1_700_000_000.0).unwrap();
        let (captured_at, payload) = crate::journaled_store::load_checkpoint(&directory, &id)
            .unwrap()
            .unwrap();
        let aggregate: serde_json::Value = serde_json::from_str(&payload).unwrap();

        assert_eq!(captured_at, logical_now);
        assert_eq!(aggregate["captured_at"].as_f64(), Some(captured_at));
        std::fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn production_snapshot_and_checkpoint_share_one_native_capture() {
        use std::collections::BTreeMap;
        use std::time::{SystemTime, UNIX_EPOCH};

        let now = 1_700_000_000.0;
        let id = CharacterId::new("ren".to_owned()).unwrap();
        let profile = CharacterProfile {
            id: id.clone(),
            display_name: "Ren".to_owned(),
            identity_version: 1,
            baseline_traits: BTreeMap::new(),
        };
        let mut runtime = SelfAwarenessRuntime::new();
        runtime.register(profile, now).unwrap();

        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let directory = std::env::temp_dir().join(format!(
            "kira-emotion-atomic-snapshot-{}-{nonce}",
            std::process::id()
        ));
        let projection =
            production_snapshot_and_save(&mut runtime, &id, &directory, now, None).unwrap();
        let projection: serde_json::Value = serde_json::from_str(&projection).unwrap();
        assert!(projection["emotion"].as_str().is_some());

        let (captured_at, payload) =
            crate::journaled_store::load_checkpoint(&directory, &id)
                .unwrap()
                .unwrap();
        assert_eq!(captured_at, now);
        let aggregate: serde_json::Value = serde_json::from_str(&payload).unwrap();
        assert_eq!(aggregate["character_id"], "ren");
        assert_eq!(aggregate["captured_at"], now);

        std::fs::remove_dir_all(directory).unwrap();
    }
}
