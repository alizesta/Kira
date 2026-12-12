//! `skills.*` handlers over the shared Skill library; enablement lives in the `shared_skills` setting.
use kira_app::skills::{SharedSkillService, SkillError, SkillSettings};
use kira_ipc::dispatch::Dispatcher;
use kira_ipc::envelope::{CommandRequest, IpcError};
use serde_json::{json, Value};
use std::sync::Arc;

const KEY: &str = "shared_skills";

fn map(e: SkillError) -> IpcError {
    match e {
        SkillError::Invalid(m) => IpcError::new("invalid_payload", &m, false),
        SkillError::NotFound(_) => IpcError::new("not_found", "skill not found", false),
        SkillError::Io(_) => IpcError::new("internal_error", "skill storage error", true),
    }
}

fn s<'a>(r: &'a CommandRequest, k: &str) -> &'a str {
    r.payload.get(k).and_then(Value::as_str).unwrap_or_default()
}

fn character(r: &CommandRequest) -> Option<String> {
    r.payload
        .get("character_id")
        .and_then(Value::as_str)
        .map(String::from)
        .or_else(|| r.character_id.clone())
}

/// Enablement lives in `skills_state.json` (the settings schema has no `shared_skills` key).
/// First read imports the legacy `shared_skills` bucket from `settings.json` without touching it.
fn read_state(dir: &std::path::Path) -> SkillSettings {
    let own = std::fs::read_to_string(dir.join("skills_state.json"))
        .ok()
        .and_then(|t| serde_json::from_str::<Value>(&t).ok());
    let v = own.or_else(|| {
        let t = std::fs::read_to_string(dir.join("settings.json")).ok()?;
        serde_json::from_str::<Value>(&t).ok()?.get(KEY).cloned()
    });
    SkillSettings::from_value(v.as_ref())
}

fn write_state(dir: &std::path::Path, v: &SkillSettings) -> Result<(), IpcError> {
    let err = || IpcError::new("internal_error", "could not save skill settings", true);
    let tmp = dir.join("skills_state.json.tmp");
    std::fs::write(&tmp, serde_json::to_vec(&v.to_value()).map_err(|_| err())?)
        .map_err(|_| err())?;
    std::fs::rename(&tmp, dir.join("skills_state.json")).map_err(|_| err())
}

pub fn register(
    d: &mut Dispatcher,
    svc: Arc<SharedSkillService>,
    data_dir: std::path::PathBuf,
) -> Result<(), String> {
    let projects_dir = data_dir.clone();
    let load = {
        let dir = data_dir.clone();
        move || read_state(&dir)
    };
    let save = move |v: &SkillSettings| write_state(&data_dir, v);
    let (sv, ld) = (svc.clone(), load.clone());
    d.register(
        "skills.list",
        Box::new(move |_| {
            let st = ld();
            let skills: Vec<Value> = sv
                .list_installed()
                .into_iter()
                .map(|m| {
                    json!({"skill_id": m.skill_id, "name": m.name, "version": m.version,
                           "description": m.description, "enabled": st.enabled.contains(&m.skill_id)})
                })
                .collect();
            Ok(json!({"skills": skills}))
        }),
    )?;
    let (sv, ld) = (svc.clone(), load.clone());
    d.register(
        "skills.is_enabled",
        Box::new(move |r| {
            let c = character(r).unwrap_or_default();
            let on = sv
                .enabled_for(&ld(), &c)
                .iter()
                .any(|x| x == &s(r, "skill_id").trim().to_lowercase());
            Ok(json!({"enabled": on}))
        }),
    )?;
    let (sv, ld, sa) = (svc.clone(), load.clone(), save.clone());
    d.register(
        "skills.set_enabled",
        Box::new(move |r| {
            let mut st = ld();
            let c = character(r);
            let en = r
                .payload
                .get("enabled")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            sv.set_enabled(&mut st, s(r, "skill_id"), en, c.as_deref())
                .map_err(map)?;
            sa(&st)?;
            Ok(json!({"enabled": en}))
        }),
    )?;
    d.register(
        "skills.uninstall",
        Box::new(move |r| {
            let mut st = load();
            let removed = svc.uninstall(s(r, "skill_id"), &mut st).map_err(map)?;
            if removed {
                save(&st)?;
            }
            Ok(json!({"removed": removed}))
        }),
    )?;
    // The project registry shares this data directory; it is registered here so the
    // composition root stays unchanged until it is next edited for another reason.
    crate::project::register(d, crate::project::ProjectStore::open(&projects_dir)?)
}
