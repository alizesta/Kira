//! OPT-091 Host commands: explicit model discovery ("Check All") and the owner's model choices.
//!
//! `providers.refresh_models` is the only command that calls ListModels. It runs only when the
//! owner asks, never in the background, never spends generation quota, and never decides Free or
//! Paid from the answer. `providers.list_models` reads the stored catalogue. `providers.set_model_pref`
//! stores enable / priority / owner-allow. `providers.set_key_project` labels which project a key
//! belongs to (ListModels does not reveal it). Replies and the `model_catalog.json` file never
//! contain key material or provider bodies.
use crate::provider_test::{is_disabled, key_text, stored_google_lines};
use crate::settings_runtime::SettingsHandle;
use aone_app::settings::SettingsAuthorizer;
use aone_ipc::dispatch::Dispatcher;
use aone_ipc::envelope::IpcError;
use aone_providers::model_catalog::{
    capability_catalog_json, capability_for, discover_all, eligibility_for, fetch_models_page,
    valid_project_label, ModelCatalogFile, Presence,
};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, RwLock};
use std::time::Duration;
use sha2::{Digest, Sha256};

const FILE_NAME: &str = "model_catalog.json";
const GOOGLE_MODELS_URL: &str = "https://generativelanguage.googleapis.com/v1beta/models";
const PAGE_TIMEOUT: Duration = Duration::from_secs(10);
/// Keys tried per project before giving up on that project.
const MAX_KEYS_PER_PROJECT: usize = 3;
static FILE_LOCK: Mutex<()> = Mutex::new(());
/// Last good read, keyed by path, modification time and length.
static CACHE: RwLock<Option<(PathBuf, std::time::SystemTime, u64, ModelCatalogFile)>> = RwLock::new(None);

/// A missing file is an empty catalogue; an unreadable or unknown one is an error.
fn try_load(dir: &Path) -> Result<ModelCatalogFile, &'static str> {
    let path = dir.join(FILE_NAME);
    let stamp = std::fs::metadata(&path).ok().and_then(|m| Some((m.modified().ok()?, m.len())));
    if let (Some((time, len)), Some(cached)) = (stamp, CACHE.read().unwrap_or_else(|e| e.into_inner()).as_ref()) {
        if cached.0 == path && cached.1 == time && cached.2 == len {
            return Ok(cached.3.clone());
        }
    }
    let bytes = match std::fs::read(&path) {
        Ok(bytes) => bytes,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Default::default()),
        Err(_) => return Err("unreadable"),
    };
    let value: Value = serde_json::from_slice(&bytes).map_err(|_| "not valid JSON")?;
    if value["version"].as_u64() != Some(1) {
        return Err("unknown version");
    }
    let file = ModelCatalogFile::from_json(&value);
    if let Some((time, len)) = stamp {
        *CACHE.write().unwrap_or_else(|e| e.into_inner()) = Some((path, time, len, file.clone()));
    }
    Ok(file)
}

/// Falls back to the built-in order (empty catalogue) on error, and says so.
fn load(dir: &Path) -> ModelCatalogFile {
    try_load(dir).unwrap_or_else(|why| {
        aone_app::telemetry_runtime::record(aone_core::telemetry::RuntimeEvent {
            component: "models".to_owned(),
            operation: "catalog_load".to_owned(),
            status: "error".to_owned(),
            duration_ms: None,
            trace_id: None,
            details: vec![("reason".to_owned(), why.to_owned())],
        });
        eprintln!("aone-models: {FILE_NAME} is {why}; using the built-in model order");
        Default::default()
    })
}

fn save(dir: &Path, file: &ModelCatalogFile) -> Result<(), IpcError> {
    let failed = || {
        IpcError::new(
            "catalog_write_failed",
            "could not save the model catalogue",
            true,
        )
    };
    let bytes = serde_json::to_vec_pretty(&file.to_json()).map_err(|_| failed())?;
    let tmp = dir.join(format!("{FILE_NAME}.tmp"));
    std::fs::write(&tmp, bytes).map_err(|_| failed())?;
    // Keep a copy of a catalogue we could not read before replacing the owner's choices.
    if try_load(dir).is_err() {
        std::fs::copy(dir.join(FILE_NAME), dir.join(format!("{FILE_NAME}.bad"))).map_err(|_| failed())?;
    }
    let renamed = std::fs::rename(&tmp, dir.join(FILE_NAME)).map_err(|_| failed());
    *CACHE.write().unwrap_or_else(|e| e.into_inner()) = None;
    renamed
}

/// A key was removed: keep project labels attached to the keys that remain. Best effort.
pub fn forget_key(dir: &Path, removed_index: usize) {
    let _guard = FILE_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut file = load(dir);
    file.forget_key(removed_index as u32);
    let _ = save(dir, &file);
}

fn credential_fingerprint(key: &str) -> String {
    let digest = Sha256::digest(key.as_bytes());
    digest.iter().map(|byte| format!("{byte:02x}")).collect()
}

/// Replacing the complete credential list invalidates any not-yet-migrated positional labels.
pub fn reset_legacy_key_projects(dir: &Path) {
    let _guard = FILE_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut file = load(dir);
    file.key_projects.clear();
    file.key_identity_version = 1;
    let _ = save(dir, &file);
}

fn index_of(r: &Value, field: &str) -> Result<u32, IpcError> {
    r.get(field)
        .and_then(Value::as_u64)
        .and_then(|v| u32::try_from(v).ok())
        .filter(|v| *v >= 1)
        .ok_or_else(|| IpcError::new("invalid_payload", "a 1-based key index is required", false))
}

fn model_id(payload: &serde_json::Map<String, Value>) -> Result<String, IpcError> {
    payload
        .get("model")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|m| !m.is_empty() && m.len() <= 120)
        .map(str::to_owned)
        .ok_or_else(|| IpcError::new("invalid_payload", "model is required", false))
}

fn catalog_reply(file: &ModelCatalogFile, lines: Option<&[crate::provider_test::ProtectedKeyLine]>) -> Value {
    let key_projects_by_index: std::collections::BTreeMap<u32, String> = if let Some(lines) = lines {
        lines.iter().enumerate().filter_map(|(position, line)| {
            let key = key_text(line.as_str()).trim();
            if key.is_empty() {
                return None;
            }
            let fingerprint = credential_fingerprint(key);
            let project = file.project_for_fingerprint(&fingerprint).map(str::to_owned)
                .or_else(|| (file.key_identity_version == 0)
                    .then(|| file.project_for(position as u32 + 1).to_owned()))?;
            (project != aone_providers::model_catalog::DEFAULT_PROJECT)
                .then_some((position as u32 + 1, project))
        }).collect()
    } else {
        file.key_projects.clone()
    };
    let projects: Vec<Value> = file
        .projects
        .values()
        .map(|catalog| {
            let models: Vec<Value> = catalog
                .entries
                .values()
                .map(|entry| {
                    let eligibility = eligibility_for(&entry.model.id);
                    json!({
                        "id": entry.model.id,
                        "display_name": entry.model.display_name,
                        "methods": entry.model.methods,
                        "input_token_limit": entry.model.input_token_limit,
                        "output_token_limit": entry.model.output_token_limit,
                        "thinking": entry.model.thinking,
                        "api_capability": capability_for(&entry.model.id).map(|capability| json!({
                            "workload": capability.workload,
                            "api_family": capability.api_family,
                            "api_methods": capability.api_methods,
                            "input_modalities": capability.input_modalities,
                            "output_modalities": capability.output_modalities,
                            "function_calling": capability.function_calling,
                            "thinking": capability.thinking,
                            "free_tier_context_caching": capability.free_tier_context_caching,
                            "context_caching_scope": capability.context_caching_scope,
                            "max_session_seconds": capability.max_session_seconds,
                            "session_resumption": capability.session_resumption,
                            "availability": capability.availability,
                            "source": capability.source,
                            "verified": capability.verified,
                        })),
                        "present": entry.presence == Presence::Present,
                        "tier": eligibility.tier.code(),
                        "tier_source": eligibility.source,
                        "tier_verified": eligibility.verified,
                        "enabled": entry.enabled,
                        "priority": entry.priority,
                        "owner_allowed": entry.owner_allowed,
                    })
                })
                .collect();
            let keys: Vec<u32> = key_projects_by_index
                .iter()
                .filter(|(_, label)| label.as_str() == catalog.project)
                .map(|(index, _)| *index)
                .collect();
            json!({"project": catalog.project, "keys": keys, "models": models})
        })
        .collect();
    let key_projects: serde_json::Map<String, Value> = key_projects_by_index
        .iter()
        .map(|(index, label)| (index.to_string(), Value::String(label.clone())))
        .collect();
    json!({
        "projects": projects,
        "key_projects": key_projects,
        "capability_catalog": capability_catalog_json()
    })
}

/// Models the owner enabled for chat fallback, in priority order, across all projects. Empty when
/// Check All never ran or nothing is enabled, so the built-in order applies.
pub fn chat_fallback_models(data_dir: &Path) -> Vec<String> {
    // The versioned metadata cache is internally synchronized; planner reads must not queue
    // behind catalogue refreshes or preference writes.
    let file = load(data_dir);
    let mut ranked: Vec<(u32, String)> = file
        .projects
        .values()
        .flat_map(|catalog| catalog.fallback_candidates("generateContent"))
        .map(|entry| (entry.priority.unwrap_or(u32::MAX), entry.model.id.clone()))
        .collect();
    ranked.sort();
    // The chat box stores its pick as a priority: 0 is the model's default thinking, 9001..=9005
    // is a level. "!" tells the planner to lead with that model.
    const LEVELS: [&str; 5] = ["MINIMAL", "LOW", "MEDIUM", "HIGH", "XHIGH"];
    let is_pick = |priority: u32| priority == 0 || (9001..=9005).contains(&priority);
    aone_providers::gemini::set_picked_thinking(
        ranked.iter().find(|(priority, _)| is_pick(*priority)).and_then(|(priority, id)| {
            let level = LEVELS.get(priority.checked_sub(9001)? as usize)?;
            Some((id.clone(), *level))
        }),
    );
    let mut seen = std::collections::BTreeSet::new();
    ranked
        .into_iter()
        .filter(|(_, id)| seen.insert(id.clone()))
        .map(|(priority, id)| if is_pick(priority) { format!("!{id}") } else { id })
        .collect()
}

/// False only when the project has enabled models of its own and this one, though known to it, is
/// not among its chat candidates. Unconfigured projects and unknown models are not restricted.
fn project_allows(file: &ModelCatalogFile, model: &str, project: &str) -> bool {
    let Some(catalog) = file.projects.get(project) else {
        return true;
    };
    if !catalog.entries.values().any(|entry| entry.enabled) || !catalog.entries.contains_key(model) {
        return true;
    }
    catalog.fallback_candidates("generateContent").iter().any(|entry| entry.model.id == model)
}

fn migrate_legacy_key_projects(file: &mut ModelCatalogFile, lines: &[crate::provider_test::ProtectedKeyLine]) -> bool {
    if file.key_identity_version != 0 {
        return false;
    }
    for (position, line) in lines.iter().enumerate() {
        let key = key_text(line.as_str());
        if key.is_empty() {
            continue;
        }
        let fingerprint = credential_fingerprint(key);
        if file.project_for_fingerprint(&fingerprint).is_none() {
            let project = file.project_for(position as u32 + 1).to_owned();
            if project != aone_providers::model_catalog::DEFAULT_PROJECT {
                file.set_key_fingerprint(&fingerprint, &project);
            }
        }
    }
    file.key_identity_version = 1;
    true
}

/// Installs the resolver the Gemini driver uses to group stored keys by owner-assigned project.
pub fn install_key_project_resolver<A>(data_dir: PathBuf, settings: SettingsHandle<A>)
where
    A: SettingsAuthorizer + 'static,
{
    let gate_dir = data_dir.clone();
    aone_chat::failover::set_model_gate(std::sync::Arc::new(move |model, project| {
        let _guard = FILE_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        project_allows(&load(&gate_dir), model, project)
    }));
    aone_providers::gemini::set_key_project_resolver(std::sync::Arc::new(move |keys| {
        // Read the vault only for the one-time migration, never on every chat turn.
        // Read before FILE_LOCK to avoid reversing the settings/catalogue lock order.
        let needs_migration = {
            let _guard = FILE_LOCK.lock().unwrap_or_else(|e| e.into_inner());
            load(&data_dir).key_identity_version == 0
        };
        let lines = needs_migration.then(|| stored_google_lines(&settings).ok()).flatten();
        let _guard = FILE_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let mut file = load(&data_dir);
        if lines.as_ref().is_some_and(|lines| migrate_legacy_key_projects(&mut file, lines)) {
            let _ = save(&data_dir, &file);
        }
        keys.iter().map(|(position, key)| {
            let fingerprint = credential_fingerprint(key);
            file.project_for_fingerprint(&fingerprint).map(str::to_owned)
                .or_else(|| {
                    (lines.is_none() && file.key_identity_version == 0)
                        .then(|| file.project_for(*position).to_owned())
                })
                .unwrap_or_else(|| aone_providers::model_catalog::DEFAULT_PROJECT.to_owned())
        }).collect()
    }));
}

pub fn register<A>(
    d: &mut Dispatcher,
    settings: SettingsHandle<A>,
    data_dir: PathBuf,
) -> Result<(), String>
where
    A: SettingsAuthorizer + 'static,
{
    let dir = data_dir.clone();
    let list_settings = settings.clone();
    d.register(
        "providers.list_models",
        Box::new(move |_| {
            let lines = stored_google_lines(&list_settings).ok();
            let _guard = FILE_LOCK.lock().unwrap_or_else(|e| e.into_inner());
            Ok(catalog_reply(&load(&dir), lines.as_deref()))
        }),
    )?;

    let dir = data_dir.clone();
    let project_settings = settings.clone();
    d.register(
        "providers.set_key_project",
        Box::new(move |r| {
            let index = index_of(&Value::Object(r.payload.clone()), "index")?;
            let label = r
                .payload
                .get("project")
                .and_then(Value::as_str)
                .unwrap_or("");
            let lines = stored_google_lines(&project_settings)?;
            let key = lines.get(index as usize - 1).map(|line| key_text(line.as_str()))
                .filter(|key| !key.is_empty())
                .ok_or_else(|| IpcError::new("invalid_payload", "no stored key has that index", false))?;
            let fingerprint = credential_fingerprint(key);
            let _guard = FILE_LOCK.lock().unwrap_or_else(|e| e.into_inner());
            let mut file = load(&dir);
            if !file.set_key_project(index, label) || !file.set_key_fingerprint(&fingerprint, label) {
                return Err(IpcError::new(
                    "invalid_payload",
                    "project label is not valid",
                    false,
                ));
            }
            save(&dir, &file)?;
            Ok(catalog_reply(&file, Some(&lines)))
        }),
    )?;

    let dir = data_dir.clone();
    let pref_settings = settings.clone();
    d.register(
        "providers.set_model_pref",
        Box::new(move |r| {
            let lines = stored_google_lines(&pref_settings).ok();
            let project = r
                .payload
                .get("project")
                .and_then(Value::as_str)
                .unwrap_or("");
            if !valid_project_label(project) {
                return Err(IpcError::new(
                    "invalid_payload",
                    "project is required",
                    false,
                ));
            }
            let model = model_id(&r.payload)?;
            let _guard = FILE_LOCK.lock().unwrap_or_else(|e| e.into_inner());
            let mut file = load(&dir);
            let catalog = file
                .projects
                .get_mut(project)
                .ok_or_else(|| IpcError::new("invalid_payload", "unknown project", false))?;
            let mut known = catalog.entries.contains_key(&model);
            if let Some(enabled) = r.payload.get("enabled").and_then(Value::as_bool) {
                known = catalog.set_enabled(&model, enabled);
            }
            if known {
                if let Some(value) = r.payload.get("priority") {
                    let priority = match value {
                        Value::Null => None,
                        other => Some(
                            other
                                .as_u64()
                                .and_then(|v| u32::try_from(v).ok())
                                .ok_or_else(|| {
                                    IpcError::new(
                                        "invalid_payload",
                                        "priority must be a whole number or null",
                                        false,
                                    )
                                })?,
                        ),
                    };
                    known = catalog.set_priority(&model, priority);
                }
            }
            if known {
                if let Some(allowed) = r.payload.get("owner_allowed").and_then(Value::as_bool) {
                    known = catalog.set_owner_allowed(&model, allowed);
                }
            }
            if !known {
                return Err(IpcError::new("invalid_payload", "unknown model", false));
            }
            save(&dir, &file)?;
            Ok(catalog_reply(&file, lines.as_deref()))
        }),
    )?;

    let dir = data_dir;
    d.register(
        "providers.refresh_models",
        Box::new(move |_| {
            let lines = stored_google_lines(&settings)?;
            // Snapshot key-to-project assignments briefly. Network I/O must not hold FILE_LOCK:
            // the resolver and preference writes remain available while ListModels paginates.
            let groups: std::collections::BTreeMap<String, Vec<(usize, u32, String)>> = {
                let _guard = FILE_LOCK.lock().unwrap_or_else(|e| e.into_inner());
                let mut file = load(&dir);
                if migrate_legacy_key_projects(&mut file, &lines) {
                    save(&dir, &file)?;
                }
                let mut groups: std::collections::BTreeMap<String, Vec<(usize, u32, String)>> = Default::default();
                for (position, line) in lines.iter().enumerate() {
                    let key = key_text(line.as_str()).trim();
                    if !is_disabled(line.as_str()) && !key.is_empty() {
                        let index = position as u32 + 1;
                        let fingerprint = credential_fingerprint(key);
                        let project = file.project_for_fingerprint(&fingerprint)
                            .unwrap_or(aone_providers::model_catalog::DEFAULT_PROJECT).to_owned();
                        groups.entry(project).or_default().push((position, index, fingerprint));
                    }
                }
                groups
            };

            let mut discovered = Vec::new();
            let mut summary = Vec::new();
            for (project, positions) in groups {
                let mut outcome = json!({
                    "project": project,
                    "keys_tried": 0,
                    "models": 0,
                    "ok": false,
                    "complete": false,
                    "partial": false,
                    "error": null
                });
                let mut aggregate = aone_providers::model_catalog::Discovery::default();
                let mut completed = false;
                let mut key_fingerprints = Vec::new();
                for (tried, (position, _index, fingerprint)) in positions.iter().take(MAX_KEYS_PER_PROJECT).enumerate() {
                    key_fingerprints.push(fingerprint.clone());
                    let key = key_text(lines[*position].as_str()).trim();
                    let found = discover_all(|token| {
                        fetch_models_page(GOOGLE_MODELS_URL, key, token, PAGE_TIMEOUT, false, true)
                    });
                    outcome["keys_tried"] = json!(tried + 1);
                    let is_complete = found.error.is_none() && !found.truncated;
                    if is_complete {
                        // A complete read is authoritative; do not keep stale models from an
                        // earlier partial key response.
                        aggregate = found;
                        completed = true;
                        break;
                    }

                    // Keep partial records, but never let a partial response mark old entries
                    // removed. Try another credential in the same configured project only to
                    // recover a failed ListModels read; this is metadata discovery, not generation.
                    for model in found.models {
                        if let Some(existing) = aggregate.models.iter_mut().find(|known| known.id == model.id) {
                            *existing = model;
                        } else {
                            aggregate.models.push(model);
                        }
                    }
                    aggregate.pages += found.pages;
                    aggregate.truncated |= found.truncated;
                    aggregate.error = found.error;
                }

                outcome["models"] = json!(aggregate.models.len());
                outcome["complete"] = json!(completed);
                outcome["ok"] = json!(completed);
                outcome["partial"] = json!(!completed && !aggregate.models.is_empty());
                outcome["error"] = json!(aggregate.error);
                discovered.push((project.clone(), key_fingerprints, aggregate));
                summary.push(outcome);
            }

            // Reload under lock so owner preference changes made during discovery survive.
            // A key whose label/index changed mid-refresh is not merged into its old project.
            let _guard = FILE_LOCK.lock().unwrap_or_else(|e| e.into_inner());
            let mut file = load(&dir);
            for (project, key_fingerprints, discovery) in discovered {
                let assignment_still_matches = key_fingerprints.iter().any(|fingerprint| {
                    file.project_for_fingerprint(fingerprint)
                        .unwrap_or(aone_providers::model_catalog::DEFAULT_PROJECT) == project
                });
                if assignment_still_matches {
                    file.catalog_mut(&project).merge(&discovery);
                } else if let Some(result) = summary.iter_mut().find(|result| result["project"] == project) {
                    result["error"] = json!("project_assignment_changed_during_refresh");
                    result["ok"] = json!(false);
                }
            }
            save(&dir, &file)?;
            let mut reply = catalog_reply(&file, Some(&lines));
            reply["refresh"] = Value::Array(summary);
            Ok(reply)
        }),
    )?;
    Ok(())
}

#[cfg(test)]
mod load_tests {
    use super::*;

    #[test]
    fn broken_catalogue_is_an_error_and_is_kept_before_overwrite() {
        let dir = std::env::temp_dir().join(format!("aone-catalog-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let _ = std::fs::remove_file(dir.join(FILE_NAME));
        assert!(try_load(&dir).is_ok());
        for bad in ["{", r#"{"version":9}"#] {
            std::fs::write(dir.join(FILE_NAME), bad).unwrap();
            assert!(try_load(&dir).is_err());
            save(&dir, &ModelCatalogFile::default()).unwrap();
            assert_eq!(std::fs::read_to_string(dir.join(format!("{FILE_NAME}.bad"))).unwrap(), bad);
            assert!(try_load(&dir).is_ok());
        }
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn only_owner_allowed_models_reach_the_planner_and_their_own_project() {
        use aone_providers::model_catalog::{DiscoveredModel, Discovery};
        let model = |id: &str, method: &str| DiscoveredModel {
            id: id.into(),
            display_name: id.into(),
            methods: vec![method.into()],
            input_token_limit: None,
            output_token_limit: None,
            thinking: None,
        };
        let found = |models: Vec<DiscoveredModel>| Discovery { models, ..Default::default() };
        let all = vec![
            model("on", "generateContent"),
            model("off", "generateContent"),
            model("gone", "generateContent"),
            model("nomethod", "embedContent"),
        ];
        let mut file = ModelCatalogFile::default();
        let catalog = file.catalog_mut("a");
        catalog.merge(&found(all.clone()));
        for id in ["on", "gone", "nomethod"] {
            catalog.set_enabled(id, true);
            catalog.set_owner_allowed(id, true);
        }
        catalog.merge(&found(all.iter().filter(|m| m.id != "gone").cloned().collect()));
        file.catalog_mut("b").merge(&found(all));
        file.catalog_mut("b").set_enabled("off", true);

        let dir = std::env::temp_dir().join(format!("aone-planner-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        save(&dir, &file).unwrap();
        let planned = chat_fallback_models(&dir);
        assert!(planned.contains(&"on".to_owned()));
        assert!(!planned.contains(&"gone".to_owned()) && !planned.contains(&"nomethod".to_owned()));
        assert!(project_allows(&file, "on", "a") && !project_allows(&file, "on", "b"));
        assert!(project_allows(&file, "on", "unconfigured") && project_allows(&file, "unknown", "b"));
        std::fs::remove_dir_all(dir).unwrap();
    }
}
