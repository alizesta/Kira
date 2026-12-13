use kira_harness_core::path_policy::{blocked, sensitive_name};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::fs;
use std::path::{Component, Path, PathBuf};

pub const MAX_FILE_BYTES: u64 = 1_000_000;
pub const MAX_SNAPSHOT_FILES: usize = 20_000;

#[derive(Debug, Eq, PartialEq)]
pub enum WsError {
    Escape,
    Sensitive,
    NotFound,
    TooLarge,
    NotUnique(usize),
    Io(String),
}

impl From<std::io::Error> for WsError {
    fn from(e: std::io::Error) -> Self {
        if e.kind() == std::io::ErrorKind::NotFound {
            WsError::NotFound
        } else {
            WsError::Io(e.kind().to_string())
        }
    }
}

/// Fingerprint map: relative path → sha256 hex.
pub type Snapshot = BTreeMap<String, String>;

#[cfg(windows)]
fn reject_windows_reparse_components(root: &Path, relative: &Path) -> Result<(), WsError> {
    use std::os::windows::fs::MetadataExt;

    let mut current = root.to_path_buf();
    for component in relative.components() {
        let Component::Normal(name) = component else { continue };
        current.push(name);
        match fs::symlink_metadata(&current) {
            Ok(metadata) if metadata.file_attributes() & 0x0000_0400 != 0 => {
                // Reject symlinks, junctions and other reparse points, even when
                // their resolved target currently remains inside the workspace.
                return Err(WsError::Escape);
            }
            Ok(_) => {}
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => break,
            Err(error) => return Err(WsError::from(error)),
        }
    }
    Ok(())
}

#[cfg(not(windows))]
fn reject_windows_reparse_components(_root: &Path, _relative: &Path) -> Result<(), WsError> {
    Ok(())
}

pub struct Workspace {
    root: PathBuf,
    root_str: String,
}

fn to_str(p: &Path) -> String {
    p.to_string_lossy().replace('\\', "/")
}

impl Workspace {
    pub fn open(root: &Path) -> Result<Self, WsError> {
        let root = fs::canonicalize(root)?;
        Ok(Self {
            root_str: to_str(&root),
            root,
        })
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    /// Resolve a workspace-relative path. Rejects absolute paths, `..`, links leaving the root
    /// and secret-looking names/folders. Works for files that do not exist yet.
    pub fn resolve(&self, rel: &str) -> Result<PathBuf, WsError> {
        let p = Path::new(rel);
        if rel.is_empty() || p.is_absolute() || rel.contains(':') {
            return Err(WsError::Escape);
        }
        let mut clean = PathBuf::new();
        for c in p.components() {
            match c {
                Component::Normal(n) => clean.push(n),
                Component::CurDir => {}
                _ => return Err(WsError::Escape),
            }
        }
        // Windows junctions and other reparse points can redirect traversal even when
        // their current target is inside the root. Reject them before canonicalization;
        // repeat this check on every operation through resolve().
        reject_windows_reparse_components(&self.root, &clean)?;
        let full = self.root.join(&clean);
        // canonicalize the deepest existing ancestor to catch symlink escapes
        let mut probe = full.clone();
        while !probe.exists() {
            if !probe.pop() {
                return Err(WsError::Escape);
            }
        }
        let real = fs::canonicalize(&probe)?;
        if !real.starts_with(&self.root) {
            return Err(WsError::Escape);
        }
        let real_str = to_str(&real);
        let full_str = to_str(&full);
        if blocked(&real_str, Some(&self.root_str), &[]).is_some()
            || blocked(&full_str, Some(&self.root_str), &[]).is_some()
        {
            return Err(WsError::Sensitive);
        }
        Ok(full)
    }

    pub fn read(&self, rel: &str, max_bytes: u64) -> Result<String, WsError> {
        let p = self.resolve(rel)?;
        if fs::metadata(&p)?.len() > max_bytes.min(MAX_FILE_BYTES) {
            return Err(WsError::TooLarge);
        }
        Ok(String::from_utf8_lossy(&fs::read(&p)?).into_owned())
    }

    pub fn write(&self, rel: &str, content: &str) -> Result<(), WsError> {
        if content.len() as u64 > MAX_FILE_BYTES {
            return Err(WsError::TooLarge);
        }
        let p = self.resolve(rel)?;
        if let Some(parent) = p.parent() {
            fs::create_dir_all(parent)?;
        }
        // re-check after creating parents so a new directory cannot be a link out
        self.resolve(rel)?;
        let tmp = p.with_extension("kira-tmp");
        fs::write(&tmp, content)?;
        fs::rename(&tmp, &p)?;
        Ok(())
    }

    /// Replace exactly one occurrence; zero or several is an error, never a guess.
    pub fn replace(&self, rel: &str, old: &str, new: &str) -> Result<(), WsError> {
        let text = self.read(rel, MAX_FILE_BYTES)?;
        let n = if old.is_empty() {
            0
        } else {
            text.matches(old).count()
        };
        if n != 1 {
            return Err(WsError::NotUnique(n));
        }
        self.write(rel, &text.replacen(old, new, 1))
    }

    pub fn delete(&self, rel: &str) -> Result<(), WsError> {
        let p = self.resolve(rel)?;
        if p == self.root {
            return Err(WsError::Escape);
        }
        if p.is_dir() {
            fs::remove_dir_all(&p)?;
        } else {
            fs::remove_file(&p)?;
        }
        Ok(())
    }

    /// Sorted workspace-relative file paths (bounded; secret-looking names, links and `.git` skipped).
    pub fn list(&self, limit: usize) -> Result<Vec<String>, WsError> {
        let mut out = Vec::new();
        let mut stack = vec![self.root.clone()];
        while let Some(dir) = stack.pop() {
            for entry in fs::read_dir(&dir)? {
                let entry = entry?;
                let name = entry.file_name().to_string_lossy().into_owned();
                let ty = entry.file_type()?;
                if ty.is_symlink()
                    || sensitive_name(&name)
                    || name == ".git"
                    || name == "target"
                    || name == "node_modules"
                {
                    continue;
                }
                if ty.is_dir() {
                    stack.push(entry.path());
                } else if ty.is_file() {
                    if out.len() >= limit {
                        out.sort();
                        return Ok(out);
                    }
                    out.push(to_str(
                        entry
                            .path()
                            .strip_prefix(&self.root)
                            .unwrap_or(Path::new(&name)),
                    ));
                }
            }
        }
        out.sort();
        Ok(out)
    }

    /// Literal (case-sensitive) text search: `path:line: text`, at most `limit` hits.
    pub fn search(&self, needle: &str, limit: usize) -> Result<Vec<String>, WsError> {
        if needle.is_empty() {
            return Ok(Vec::new());
        }
        let mut hits = Vec::new();
        for rel in self.list(MAX_SNAPSHOT_FILES)? {
            let Ok(path) = self.resolve(&rel) else {
                continue;
            };
            let Ok(meta) = fs::metadata(&path) else {
                continue;
            };
            if meta.len() > 256 * 1024 {
                continue;
            }
            let Ok(bytes) = fs::read(&path) else { continue };
            let Ok(text) = String::from_utf8(bytes) else {
                continue;
            };
            for (i, line) in text.lines().enumerate() {
                if line.contains(needle) {
                    hits.push(format!(
                        "{rel}:{}: {}",
                        i + 1,
                        line.chars().take(200).collect::<String>()
                    ));
                    if hits.len() >= limit {
                        return Ok(hits);
                    }
                }
            }
        }
        Ok(hits)
    }

    /// Bounded content fingerprint; secret-looking files and links are never read.
    pub fn snapshot(&self) -> Result<Snapshot, WsError> {
        let mut out = Snapshot::new();
        let mut stack = vec![self.root.clone()];
        while let Some(dir) = stack.pop() {
            for entry in fs::read_dir(&dir)? {
                let entry = entry?;
                let name = entry.file_name().to_string_lossy().into_owned();
                let ty = entry.file_type()?;
                if ty.is_symlink() || sensitive_name(&name) || name == ".git" {
                    continue;
                }
                if ty.is_dir() {
                    stack.push(entry.path());
                } else if ty.is_file() && entry.metadata()?.len() <= MAX_FILE_BYTES {
                    if out.len() >= MAX_SNAPSHOT_FILES {
                        return Err(WsError::TooLarge);
                    }
                    let rel = to_str(
                        entry
                            .path()
                            .strip_prefix(&self.root)
                            .unwrap_or(Path::new(&name)),
                    );
                    let digest = Sha256::digest(fs::read(entry.path())?);
                    out.insert(rel, digest.iter().map(|b| format!("{b:02x}")).collect());
                }
            }
        }
        Ok(out)
    }
}

/// Paths added, removed or modified between two snapshots (sorted).
pub fn changed(before: &Snapshot, after: &Snapshot) -> Vec<String> {
    let mut v: Vec<String> = before
        .iter()
        .filter(|(k, h)| after.get(*k) != Some(*h))
        .map(|(k, _)| k.clone())
        .chain(after.keys().filter(|k| !before.contains_key(*k)).cloned())
        .collect();
    v.sort();
    v.dedup();
    v
}

pub fn fingerprint(s: &Snapshot) -> String {
    let mut h = Sha256::new();
    for (k, v) in s {
        h.update(k.as_bytes());
        h.update([0]);
        h.update(v.as_bytes());
        h.update([0]);
    }
    h.finalize().iter().map(|b| format!("{b:02x}")).collect()
}


#[cfg(test)]
mod workspace_boundary_tests {
    use super::{Workspace, WsError};

    #[test]
    fn rejects_parent_traversal_absolute_paths_and_sensitive_names() {
        let root = tempfile::tempdir().expect("workspace root");
        let workspace = Workspace::open(root.path()).unwrap();
        assert_eq!(workspace.resolve("../outside.txt"), Err(WsError::Escape));
        assert_eq!(workspace.resolve(root.path().join("outside.txt").to_str().unwrap()), Err(WsError::Escape));
        assert_eq!(workspace.resolve(".env"), Err(WsError::Sensitive));
    }

    #[cfg(unix)]
    #[test]
    fn rejects_symlink_directory_that_resolves_outside_workspace() {
        use std::os::unix::fs::symlink;

        let root = tempfile::tempdir().expect("workspace root");
        let outside = tempfile::tempdir().expect("outside directory");
        symlink(outside.path(), root.path().join("escape")).expect("create symlink");
        let workspace = Workspace::open(root.path()).unwrap();
        assert_eq!(workspace.resolve("escape/secret.txt"), Err(WsError::Escape));
        assert!(workspace.write("escape/created.txt", "must not escape").is_err());
        assert!(!outside.path().join("created.txt").exists());
    }

    #[test]
    fn bounded_workspace_write_replace_read_and_delete_stay_inside_root() {
        let root = tempfile::tempdir().expect("workspace root");
        let workspace = Workspace::open(root.path()).unwrap();
        workspace.write("src/main.rs", "fn main() {}").unwrap();
        assert_eq!(workspace.read("src/main.rs", 1024).unwrap(), "fn main() {}");
        workspace.replace("src/main.rs", "main", "kira").unwrap();
        assert_eq!(workspace.read("src/main.rs", 1024).unwrap(), "fn kira() {}");
        workspace.delete("src/main.rs").unwrap();
        assert_eq!(workspace.read("src/main.rs", 1024), Err(WsError::NotFound));
    }
}
