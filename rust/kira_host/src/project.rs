//! `project.*` handlers: the owner's registry of workspace folders and the selected one.
//! Only the Kira character uses it (the schema pins `character_id`). Folders are stored
//! canonicalised, so `..`/symlink tricks cannot alias a path, and the file is replaced atomically.
use kira_ipc::dispatch::Dispatcher;
use kira_ipc::envelope::{CommandRequest, IpcError};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

const MAX_PROJECTS: usize = 50;
const MAX_NAME: usize = 80;

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
struct Project {
    id: String,
    name: String,
    path: String,
}

#[derive(Default, Debug, Serialize, Deserialize)]
struct State {
    next_seq: u64,
    projects: Vec<Project>,
    selected: Option<String>,
}

pub struct ProjectStore {
    file: PathBuf,
    state: Mutex<State>,
}

fn err(code: &'static str, msg: &str) -> IpcError {
    IpcError::new(code, msg, false)
}

/// Moves a corrupt registry aside without overwriting an earlier quarantined copy.
fn quarantine_corrupt(data_dir: &Path, file: &Path) -> std::io::Result<PathBuf> {
    for attempt in 0..10_000u32 {
        let dest = if attempt == 0 {
            data_dir.join("projects.json.corrupt")
        } else {
            data_dir.join(format!("projects.json.corrupt.{attempt}"))
        };
        // Reserve the candidate exclusively so concurrent recoveries cannot clobber each other.
        match std::fs::OpenOptions::new().write(true).create_new(true).open(&dest) {
            Ok(_) => {}
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e),
        }
        if let Err(e) = std::fs::rename(file, &dest) {
            let _ = std::fs::remove_file(&dest);
            return Err(e);
        }
        return Ok(dest);
    }
    Err(std::io::Error::new(
        std::io::ErrorKind::AlreadyExists,
        "no free quarantine file name",
    ))
}

impl ProjectStore {
    pub fn open(data_dir: &Path) -> Result<Arc<Self>, String> {
        Self::open_impl(data_dir, |path| std::fs::read(path), quarantine_corrupt)
    }

    fn open_impl<R, Q>(data_dir: &Path, read: R, quarantine: Q) -> Result<Arc<Self>, String>
    where
        R: FnOnce(&Path) -> std::io::Result<Vec<u8>>,
        Q: FnOnce(&Path, &Path) -> std::io::Result<PathBuf>,
    {
        std::fs::create_dir_all(data_dir).map_err(|e| e.to_string())?;
        let file = data_dir.join("projects.json");
        let state = match read(&file) {
            Ok(bytes) => match serde_json::from_slice::<State>(&bytes) {
                Ok(state) => state,
                Err(_) => {
                    // Keep the unreadable file for the owner and start clean; a failed
                    // quarantine is fatal so the corrupt original is never overwritten.
                    quarantine(data_dir, &file).map_err(|e| {
                        format!("Project registry is corrupt and could not be quarantined: {e}")
                    })?;
                    State::default()
                }
            },
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => State::default(),
            Err(e) => return Err(format!("Project registry is unavailable: {e}")),
        };
        Ok(Arc::new(Self { file, state: Mutex::new(state) }))
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|p| p.into_inner())
    }

    fn persist(&self, st: &State) -> Result<(), IpcError> {
        let tmp = self.file.with_extension("json.tmp");
        let bytes = serde_json::to_vec_pretty(st).map_err(|_| err("internal_error", "Projects could not be saved"))?;
        std::fs::write(&tmp, bytes)
            .and_then(|_| std::fs::rename(&tmp, &self.file))
            .map_err(|_| err("internal_error", "Projects could not be saved"))
    }

    fn view(st: &State) -> Value {
        let projects: Vec<Value> = st
            .projects
            .iter()
            .map(|p| json!({"id": p.id, "name": p.name, "path": p.path, "exists": Path::new(&p.path).is_dir()}))
            .collect();
        json!({"projects": projects, "selected_id": st.selected})
    }

    pub fn list(&self) -> Value {
        Self::view(&self.lock())
    }

    /// Resolve the owner's currently selected project to its stored canonical directory.
    /// A path whose canonical target changed after registration is rejected.
    pub fn selected_workspace(&self) -> Result<PathBuf, String> {
        let state = self.lock();
        let selected = state.selected.as_deref().ok_or_else(|| "No project is selected".to_owned())?;
        let project = state.projects.iter().find(|project| project.id == selected)
            .ok_or_else(|| "The selected project is no longer registered".to_owned())?;
        let stored = PathBuf::from(&project.path);
        let canonical = std::fs::canonicalize(&stored)
            .map_err(|_| "The selected project folder is unavailable".to_owned())?;
        if !canonical.is_dir() || canonical != stored {
            return Err("The selected project folder changed after registration".to_owned());
        }
        Ok(canonical)
    }

    pub fn add(&self, path: &str, name: Option<&str>) -> Result<Value, IpcError> {
        let canonical = std::fs::canonicalize(path).map_err(|_| err("invalid_argument", "Folder does not exist"))?;
        if !canonical.is_dir() {
            return Err(err("invalid_argument", "Path is not a folder"));
        }
        if canonical.parent().is_none() {
            return Err(err("invalid_argument", "A drive or filesystem root cannot be a project"));
        }
        let path = canonical.to_string_lossy().into_owned();
        let mut st = self.lock();
        if st.projects.iter().any(|p| p.path == path) {
            return Err(err("already_exists", "This folder is already a project"));
        }
        if st.projects.len() >= MAX_PROJECTS {
            return Err(err("limit_reached", "Too many projects"));
        }
        let default = canonical.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        let name: String = name.map(str::trim).filter(|n| !n.is_empty()).map(str::to_owned).unwrap_or(default);
        let name: String = name.chars().filter(|c| !c.is_control()).take(MAX_NAME).collect();
        st.next_seq += 1;
        let project = Project { id: format!("project-{}", st.next_seq), name, path };
        let before = (st.projects.clone(), st.selected.clone(), st.next_seq);
        st.projects.push(project.clone());
        if st.selected.is_none() {
            st.selected = Some(project.id.clone());
        }
        if let Err(e) = self.persist(&st) {
            (st.projects, st.selected, st.next_seq) = before;
            return Err(e);
        }
        Ok(json!({"project": {"id": project.id, "name": project.name, "path": project.path, "exists": true}, "selected_id": st.selected}))
    }

    pub fn remove(&self, id: &str) -> Result<Value, IpcError> {
        let mut st = self.lock();
        let Some(i) = st.projects.iter().position(|p| p.id == id) else {
            return Err(err("not_found", "Unknown project"));
        };
        let before = (st.projects.clone(), st.selected.clone());
        st.projects.remove(i);
        if st.selected.as_deref() == Some(id) {
            st.selected = None;
        }
        if let Err(e) = self.persist(&st) {
            (st.projects, st.selected) = before;
            return Err(e);
        }
        Ok(json!({"removed": true, "selected_id": st.selected}))
    }

    pub fn select(&self, id: &str) -> Result<Value, IpcError> {
        let mut st = self.lock();
        let Some(p) = st.projects.iter().find(|p| p.id == id).cloned() else {
            return Err(err("not_found", "Unknown project"));
        };
        if !Path::new(&p.path).is_dir() {
            return Err(err("not_found", "The project folder no longer exists"));
        }
        let before = st.selected.clone();
        st.selected = Some(p.id.clone());
        if let Err(e) = self.persist(&st) {
            st.selected = before;
            return Err(e);
        }
        Ok(json!({"selected_id": p.id, "path": p.path}))
    }
}

fn require_kira_scope(r: &CommandRequest) -> Result<(), IpcError> {
    if r.character_id.as_deref() == Some("kira") {
        Ok(())
    } else {
        Err(IpcError::new(
            "unauthorized",
            "Project registry is restricted to the Kira character",
            false,
        ))
    }
}

fn text<'a>(r: &'a CommandRequest, k: &str) -> Result<&'a str, IpcError> {
    r.payload
        .get(k)
        .and_then(Value::as_str)
        .filter(|v| !v.is_empty())
        .ok_or_else(|| err("invalid_argument", "Missing field"))
}

pub fn register(d: &mut Dispatcher, store: Arc<ProjectStore>) -> Result<(), String> {
    let s = store.clone();
    d.register(
        "project.list",
        Box::new(move |r| {
            require_kira_scope(r)?;
            Ok(s.list())
        }),
    )
    .map_err(|e| format!("{e:?}"))?;
    let s = store.clone();
    d.register(
        "project.add",
        Box::new(move |r| {
            require_kira_scope(r)?;
            s.add(text(r, "path")?, r.payload.get("name").and_then(Value::as_str))
        }),
    )
    .map_err(|e| format!("{e:?}"))?;
    let s = store.clone();
    d.register(
        "project.remove",
        Box::new(move |r| {
            require_kira_scope(r)?;
            s.remove(text(r, "project_id")?)
        }),
    )
    .map_err(|e| format!("{e:?}"))?;
    d.register(
        "project.select",
        Box::new(move |r| {
            require_kira_scope(r)?;
            store.select(text(r, "project_id")?)
        }),
    )
    .map_err(|e| format!("{e:?}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io;

    #[test]
    fn io_error_other_than_not_found_fails_closed_and_preserves_the_file() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("projects.json");
        let original = br#"{"next_seq":1,"projects":[{"id":"project-1","name":"A","path":"C:/a"}],"selected":"project-1"}"#;
        std::fs::write(&file, original).unwrap();

        let result = ProjectStore::open_impl(
            dir.path(),
            |_| Err(io::Error::new(io::ErrorKind::PermissionDenied, "locked by another process")),
            |_, _| panic!("quarantine must not run for an I/O failure"),
        );
        let error = result.err().expect("registry open must fail closed");
        assert!(error.contains("unavailable"), "{error}");
        assert_eq!(std::fs::read(&file).unwrap(), original);
        assert!(!dir.path().join("projects.json.corrupt").exists());
    }

    #[test]
    fn missing_registry_starts_empty() {
        let dir = tempfile::tempdir().unwrap();
        let store = ProjectStore::open(dir.path()).unwrap();
        assert_eq!(store.list()["projects"], json!([]));
    }

    #[test]
    fn selected_workspace_returns_the_registered_canonical_folder() {
        let dir = tempfile::tempdir().unwrap();
        let workspace = dir.path().join("project");
        std::fs::create_dir(&workspace).unwrap();
        let store = ProjectStore::open(dir.path()).unwrap();
        store.add(workspace.to_str().unwrap(), Some("project")).unwrap();

        assert_eq!(
            store.selected_workspace().unwrap(),
            std::fs::canonicalize(&workspace).unwrap()
        );
    }

    #[test]
    fn selected_workspace_fails_when_no_project_is_selected() {
        let dir = tempfile::tempdir().unwrap();
        let store = ProjectStore::open(dir.path()).unwrap();
        assert!(store.selected_workspace().unwrap_err().contains("No project is selected"));
    }

    #[test]
    fn corrupt_registry_is_quarantined_without_overwriting_an_existing_copy() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("projects.json");
        std::fs::write(&file, b"not-json").unwrap();
        std::fs::write(dir.path().join("projects.json.corrupt"), b"older corrupt").unwrap();

        let store = ProjectStore::open(dir.path()).unwrap();
        assert_eq!(store.list()["projects"], json!([]));
        assert!(!file.exists());
        assert_eq!(std::fs::read(dir.path().join("projects.json.corrupt")).unwrap(), b"older corrupt");
        assert_eq!(std::fs::read(dir.path().join("projects.json.corrupt.1")).unwrap(), b"not-json");
    }

    #[test]
    fn failed_quarantine_reports_an_error_and_leaves_the_corrupt_file() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("projects.json");
        std::fs::write(&file, b"not-json").unwrap();

        let result = ProjectStore::open_impl(
            dir.path(),
            |path| std::fs::read(path),
            |_, _| Err(io::Error::new(io::ErrorKind::PermissionDenied, "rename denied")),
        );
        let error = result.err().expect("quarantine failure must fail closed");
        assert!(error.contains("could not be quarantined"), "{error}");
        assert_eq!(std::fs::read(&file).unwrap(), b"not-json");
        assert!(!dir.path().join("projects.json.corrupt").exists());
    }
}
