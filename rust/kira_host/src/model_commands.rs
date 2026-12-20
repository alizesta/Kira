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
use kira_app::settings::SettingsAuthorizer;
use kira_ipc::dispatch::Dispatcher;
use kira_ipc::envelope::IpcError;
use kira_providers::model_catalog::{
    discover_all, eligibility_for, fetch_models_page, valid_project_label, ModelCatalogFile,
    Presence,
};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::Duration;

const FILE_NAME: &str = "model_catalog.json";
const GOOGLE_MODELS_URL: &str = "https://generativelanguage.googleapis.com/v1beta/models";
const PAGE_TIMEOUT: Duration = Duration::from_secs(10);
/// Keys tried per project before giving up on that project.
const MAX_KEYS_PER_PROJECT: usize = 3;
static FILE_LOCK: Mutex<()> = Mutex::new(());

fn load(dir: &Path) -> ModelCatalogFile {
    std::fs::read(dir.join(FILE_NAME))
        .ok()
        .and_then(|bytes| serde_json::from_slice::<Value>(&bytes).ok())
        .map(|value| ModelCatalogFile::from_json(&value))
        .unwrap_or_default()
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
    std::fs::rename(&tmp, dir.join(FILE_NAME)).map_err(|_| failed())
}

/// A key was removed: keep project labels attached to the keys that remain. Best effort.
pub fn forget_key(dir: &Path, removed_index: usize) {
    let _guard = FILE_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut file = load(dir);
    file.forget_key(removed_index as u32);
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

fn catalog_reply(file: &ModelCatalogFile) -> Value {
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
            let keys: Vec<u32> = file
                .key_projects
                .iter()
                .filter(|(_, label)| label.as_str() == catalog.project)
                .map(|(index, _)| *index)
                .collect();
            json!({"project": catalog.project, "keys": keys, "models": models})
        })
        .collect();
    let key_projects: serde_json::Map<String, Value> = file
        .key_projects
        .iter()
        .map(|(index, label)| (index.to_string(), Value::String(label.clone())))
        .collect();
    json!({"projects": projects, "key_projects": key_projects})
}

/// Installs the resolver the Gemini driver uses to group stored keys by owner-assigned project.
pub fn install_key_project_resolver(data_dir: PathBuf) {
    kira_providers::gemini::set_key_project_resolver(std::sync::Arc::new(move || {
        let _guard = FILE_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let file = load(&data_dir);
        let last = file.key_projects.keys().next_back().copied().unwrap_or(0);
        (1..=last)
            .map(|index| file.project_for(index).to_owned())
            .collect()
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
    d.register(
        "providers.list_models",
        Box::new(move |_| {
            let _guard = FILE_LOCK.lock().unwrap_or_else(|e| e.into_inner());
            Ok(catalog_reply(&load(&dir)))
        }),
    )?;

    let dir = data_dir.clone();
    d.register(
        "providers.set_key_project",
        Box::new(move |r| {
            let index = index_of(&Value::Object(r.payload.clone()), "index")?;
            let label = r
                .payload
                .get("project")
                .and_then(Value::as_str)
                .unwrap_or("");
            let _guard = FILE_LOCK.lock().unwrap_or_else(|e| e.into_inner());
            let mut file = load(&dir);
            if !file.set_key_project(index, label) {
                return Err(IpcError::new(
                    "invalid_payload",
                    "project label is not valid",
                    false,
                ));
            }
            save(&dir, &file)?;
            Ok(catalog_reply(&file))
        }),
    )?;

    let dir = data_dir.clone();
    d.register(
        "providers.set_model_pref",
        Box::new(move |r| {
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
            Ok(catalog_reply(&file))
        }),
    )?;

    let dir = data_dir;
    d.register(
        "providers.refresh_models",
        Box::new(move |_| {
            let lines = stored_google_lines(&settings)?;
            let _guard = FILE_LOCK.lock().unwrap_or_else(|e| e.into_inner());
            let mut file = load(&dir);
            // Enabled keys grouped by owner-assigned project (unlabelled keys share "default").
            let mut groups: std::collections::BTreeMap<String, Vec<usize>> = Default::default();
            for (position, line) in lines.iter().enumerate() {
                if !is_disabled(line.as_str()) && !key_text(line.as_str()).trim().is_empty() {
                    groups
                        .entry(file.project_for(position as u32 + 1).to_owned())
                        .or_default()
                        .push(position);
                }
            }
            let mut summary = Vec::new();
            for (project, positions) in groups {
                let mut outcome = json!({"project": project, "keys_tried": 0, "ok": false});
                for (tried, position) in positions.iter().take(MAX_KEYS_PER_PROJECT).enumerate() {
                    let key = key_text(lines[*position].as_str()).trim();
                    let found = discover_all(|token| {
                        fetch_models_page(GOOGLE_MODELS_URL, key, token, PAGE_TIMEOUT, false, true)
                    });
                    outcome["keys_tried"] = json!(tried + 1);
                    let usable = !found.models.is_empty();
                    if usable {
                        file.catalog_mut(&project).merge(&found);
                    }
                    outcome["models"] = json!(found.models.len());
                    outcome["complete"] = json!(found.error.is_none() && !found.truncated);
                    outcome["error"] = json!(found.error);
                    if usable {
                        outcome["ok"] = json!(true);
                        break;
                    }
                }
                summary.push(outcome);
            }
            save(&dir, &file)?;
            let mut reply = catalog_reply(&file);
            reply["refresh"] = Value::Array(summary);
            Ok(reply)
        }),
    )?;
    Ok(())
}
