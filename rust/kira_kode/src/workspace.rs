use kira_harness_core::path_policy::{blocked, sensitive_name};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::fs::{self, OpenOptions};
use std::io::{Read, Write};
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

static WORKSPACE_TEMP_SEQUENCE: AtomicU64 = AtomicU64::new(1);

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

/// Pins every directory in a path's ancestry while a filesystem operation is in flight.
/// Windows handles intentionally omit FILE_SHARE_DELETE, preventing an attacker from
/// renaming/replacing a validated parent or swapping it for a junction before path use.
struct ParentDirectoryGuard {
    #[cfg(windows)]
    _handles: Vec<fs::File>,
}

#[cfg(windows)]
fn open_directory_for_identity(path: &Path) -> Result<fs::File, WsError> {
    use std::os::windows::fs::OpenOptionsExt;

    let mut options = OpenOptions::new();
    // Follow a selected root symlink for compatibility, but pin the resolved directory
    // before canonicalizing its path. The identity check below detects a swapped ancestor.
    options
        .read(true)
        .share_mode(0x0000_0001 | 0x0000_0002)
        .custom_flags(0x0200_0000); // FILE_FLAG_BACKUP_SEMANTICS
    let handle = options.open(path)?;
    if !handle.metadata()?.is_dir() {
        return Err(WsError::Escape);
    }
    Ok(handle)
}

#[cfg(windows)]
#[repr(C)]
#[derive(Clone, Copy, Default)]
struct WindowsFileTime {
    low: u32,
    high: u32,
}

#[cfg(windows)]
#[repr(C)]
#[derive(Clone, Copy, Default)]
struct ByHandleFileInformation {
    file_attributes: u32,
    creation_time: WindowsFileTime,
    last_access_time: WindowsFileTime,
    last_write_time: WindowsFileTime,
    volume_serial_number: u32,
    file_size_high: u32,
    file_size_low: u32,
    number_of_links: u32,
    file_index_high: u32,
    file_index_low: u32,
}

#[cfg(windows)]
#[link(name = "Kernel32")]
extern "system" {
    fn GetFileInformationByHandle(
        handle: *mut std::ffi::c_void,
        information: *mut ByHandleFileInformation,
    ) -> i32;
}

#[cfg(windows)]
fn windows_file_identity(handle: &fs::File) -> Result<(u32, u64), WsError> {
    use std::os::windows::io::AsRawHandle;

    let mut information = ByHandleFileInformation::default();
    let succeeded = unsafe { GetFileInformationByHandle(handle.as_raw_handle(), &mut information) };
    if succeeded == 0 {
        return Err(WsError::Io(
            "could not verify workspace directory identity".to_owned(),
        ));
    }
    let file_index =
        (u64::from(information.file_index_high) << 32) | u64::from(information.file_index_low);
    if information.volume_serial_number == 0 || file_index == 0 {
        return Err(WsError::Escape);
    }
    Ok((information.volume_serial_number, file_index))
}

#[cfg(windows)]
fn verify_same_workspace_directory(
    selected: &fs::File,
    canonical: &fs::File,
) -> Result<(), WsError> {
    if windows_file_identity(selected)? == windows_file_identity(canonical)? {
        Ok(())
    } else {
        Err(WsError::Escape)
    }
}

#[cfg(windows)]
fn open_pinned_directory(path: &Path) -> Result<fs::File, WsError> {
    use std::os::windows::fs::OpenOptionsExt;

    let mut options = OpenOptions::new();
    // FILE_SHARE_READ | FILE_SHARE_WRITE, deliberately not FILE_SHARE_DELETE.
    // BACKUP_SEMANTICS permits directory handles; OPEN_REPARSE_POINT inspects the link itself.
    options
        .read(true)
        .share_mode(0x0000_0001 | 0x0000_0002)
        .custom_flags(0x0200_0000 | 0x0020_0000);
    let handle = options.open(path)?;
    let metadata = handle.metadata()?;
    if !metadata.is_dir() || is_reparse_metadata(&metadata) {
        return Err(WsError::Escape);
    }
    Ok(handle)
}

#[cfg(windows)]
fn pin_directory_chain(
    root: &Path,
    root_handle: Option<&fs::File>,
    relative: &Path,
) -> Result<ParentDirectoryGuard, WsError> {
    let mut handles = Vec::new();
    let root_handle =
        root_handle.ok_or_else(|| WsError::Io("workspace root handle is not pinned".to_owned()))?;
    handles.push(root_handle.try_clone().map_err(WsError::from)?);
    let mut current = root.to_path_buf();
    for component in relative.components() {
        let name = match component {
            Component::Normal(name) => name,
            Component::CurDir => continue,
            _ => return Err(WsError::Escape),
        };
        current.push(name);
        // The pinned parent prevents this child entry being renamed after its handle is opened.
        handles.push(open_pinned_directory(&current)?);
    }
    Ok(ParentDirectoryGuard { _handles: handles })
}

/// Create missing parent directories one component at a time while retaining a handle
/// to every validated ancestor. Directory creation never traverses unpinned components.
#[cfg(windows)]
fn ensure_parent_directories(
    root: &Path,
    root_handle: Option<&fs::File>,
    relative_file: &Path,
) -> Result<ParentDirectoryGuard, WsError> {
    let relative_parent = relative_file.parent().unwrap_or(Path::new(""));
    let mut handles = Vec::new();
    let root_handle =
        root_handle.ok_or_else(|| WsError::Io("workspace root handle is not pinned".to_owned()))?;
    handles.push(root_handle.try_clone().map_err(WsError::from)?);
    let mut current = root.to_path_buf();

    for component in relative_parent.components() {
        let name = match component {
            Component::Normal(name) => name,
            Component::CurDir => continue,
            _ => return Err(WsError::Escape),
        };
        current.push(name);

        match open_pinned_directory(&current) {
            Ok(handle) => handles.push(handle),
            Err(WsError::NotFound) => {
                match fs::create_dir(&current) {
                    Ok(()) => {}
                    Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {}
                    Err(error) => return Err(WsError::from(error)),
                }
                // OPEN_REPARSE_POINT rejects a directory swapped for a junction after creation.
                handles.push(open_pinned_directory(&current)?);
            }
            Err(error) => return Err(error),
        }
    }

    Ok(ParentDirectoryGuard { _handles: handles })
}

#[cfg(not(windows))]
fn pin_directory_chain(
    _root: &Path,
    _root_handle: Option<&fs::File>,
    _relative: &Path,
) -> Result<ParentDirectoryGuard, WsError> {
    Ok(ParentDirectoryGuard {})
}

#[cfg(not(windows))]
fn ensure_parent_directories(
    root: &Path,
    root_handle: Option<&fs::File>,
    relative_file: &Path,
) -> Result<ParentDirectoryGuard, WsError> {
    let relative_parent = relative_file.parent().unwrap_or(Path::new(""));
    fs::create_dir_all(root.join(relative_parent))?;
    pin_directory_chain(root, root_handle, relative_parent)
}

fn pin_parent_directories(
    root: &Path,
    root_handle: Option<&fs::File>,
    relative_file: &Path,
) -> Result<ParentDirectoryGuard, WsError> {
    pin_directory_chain(
        root,
        root_handle,
        relative_file.parent().unwrap_or(Path::new("")),
    )
}

#[cfg(windows)]
fn reject_windows_reparse_components(root: &Path, relative: &Path) -> Result<(), WsError> {
    use std::os::windows::fs::MetadataExt;

    let mut current = root.to_path_buf();
    for component in relative.components() {
        let Component::Normal(name) = component else {
            continue;
        };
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

fn is_reparse_metadata(metadata: &fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        metadata.file_attributes() & 0x0000_0400 != 0
    }
    #[cfg(not(windows))]
    {
        metadata.file_type().is_symlink()
    }
}

fn open_read_without_following_final_link(path: &Path) -> Result<fs::File, WsError> {
    let mut options = OpenOptions::new();
    options.read(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.custom_flags(libc::O_NOFOLLOW | libc::O_CLOEXEC);
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        // Open the reparse point itself, not its target; reject it via handle metadata below.
        options.custom_flags(0x0020_0000); // FILE_FLAG_OPEN_REPARSE_POINT
    }
    let file = options.open(path)?;
    if is_reparse_metadata(&file.metadata()?) {
        return Err(WsError::Escape);
    }
    Ok(file)
}

fn read_bounded_file(path: &Path, max_bytes: u64) -> Result<Vec<u8>, WsError> {
    let mut file = open_read_without_following_final_link(path)?;
    if file.metadata()?.len() > max_bytes {
        return Err(WsError::TooLarge);
    }
    let mut bytes = Vec::new();
    Read::take(&mut file, max_bytes.saturating_add(1)).read_to_end(&mut bytes)?;
    if bytes.len() as u64 > max_bytes {
        return Err(WsError::TooLarge);
    }
    Ok(bytes)
}

pub struct Workspace {
    root: PathBuf,
    root_str: String,
    #[cfg(windows)]
    root_handle: fs::File,
}

fn to_str(p: &Path) -> String {
    p.to_string_lossy().replace('\\', "/")
}

impl Workspace {
    pub fn open(root: &Path) -> Result<Self, WsError> {
        #[cfg(windows)]
        let selected_root_handle = open_directory_for_identity(root)?;
        let root = fs::canonicalize(root)?;
        #[cfg(windows)]
        let root_handle = open_pinned_directory(&root)?;
        #[cfg(windows)]
        verify_same_workspace_directory(&selected_root_handle, &root_handle)?;
        Ok(Self {
            root_str: to_str(&root),
            root,
            #[cfg(windows)]
            root_handle,
        })
    }

    #[cfg(windows)]
    fn root_anchor(&self) -> Option<&fs::File> {
        Some(&self.root_handle)
    }

    #[cfg(not(windows))]
    fn root_anchor(&self) -> Option<&fs::File> {
        None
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
        let _parent_guard = pin_parent_directories(&self.root, self.root_anchor(), Path::new(rel))?;
        // Validate again after pinning: a path swapped before the guard was acquired must
        // not silently become the object this operation reads.
        self.resolve(rel)?;
        let bytes = read_bounded_file(&p, max_bytes.min(MAX_FILE_BYTES))?;
        Ok(String::from_utf8_lossy(&bytes).into_owned())
    }

    pub fn write(&self, rel: &str, content: &str) -> Result<(), WsError> {
        if content.len() as u64 > MAX_FILE_BYTES {
            return Err(WsError::TooLarge);
        }
        let p = self.resolve(rel)?;
        let parent = p.parent().ok_or(WsError::Escape)?;
        // Create missing directories one by one while pinning each validated ancestor.
        // This closes the pre-write gap before the previous guard was acquired.
        let _parent_guard =
            ensure_parent_directories(&self.root, self.root_anchor(), Path::new(rel))?;
        self.resolve(rel)?;

        // CREATE_NEW prevents a pre-planted temp symlink/reparse point from redirecting the
        // write. A per-process monotonic suffix avoids collisions between concurrent writers.
        let mut temp = None;
        for _ in 0..16 {
            let sequence = WORKSPACE_TEMP_SEQUENCE.fetch_add(1, Ordering::Relaxed);
            let candidate =
                parent.join(format!(".kira-write-{}-{sequence}.tmp", std::process::id()));
            let mut options = OpenOptions::new();
            options.write(true).create_new(true);
            #[cfg(unix)]
            {
                use std::os::unix::fs::OpenOptionsExt;
                options.custom_flags(libc::O_NOFOLLOW | libc::O_CLOEXEC);
            }
            #[cfg(windows)]
            {
                use std::os::windows::fs::OpenOptionsExt;
                options.custom_flags(0x0020_0000); // FILE_FLAG_OPEN_REPARSE_POINT
            }
            match options.open(&candidate) {
                Ok(file) => {
                    temp = Some((candidate, file));
                    break;
                }
                Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(error) => return Err(WsError::from(error)),
            }
        }
        let (temporary_path, mut file) = temp.ok_or_else(|| {
            WsError::Io("could not allocate a unique workspace temporary file".into())
        })?;
        let write_result = file
            .write_all(content.as_bytes())
            .and_then(|_| file.sync_all());
        drop(file);
        if let Err(error) = write_result {
            let _ = fs::remove_file(&temporary_path);
            return Err(WsError::from(error));
        }

        // Revalidate immediately before the atomic replacement. Existing destination links
        // are never opened; rename replaces the directory entry rather than writing through it.
        if let Err(error) = self.resolve(rel) {
            let _ = fs::remove_file(&temporary_path);
            return Err(error);
        }
        if let Ok(metadata) = fs::symlink_metadata(&p) {
            if is_reparse_metadata(&metadata) {
                let _ = fs::remove_file(&temporary_path);
                return Err(WsError::Escape);
            }
        }
        if let Err(error) = fs::rename(&temporary_path, &p) {
            let _ = fs::remove_file(&temporary_path);
            return Err(WsError::from(error));
        }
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
        let _parent_guard = pin_parent_directories(&self.root, self.root_anchor(), Path::new(rel))?;
        // Revalidate after the parent chain is pinned, closing the check-to-use window.
        self.resolve(rel)?;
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
            let relative_dir = dir.strip_prefix(&self.root).map_err(|_| WsError::Escape)?;
            let _directory_guard =
                pin_directory_chain(&self.root, self.root_anchor(), relative_dir)?;
            for entry in fs::read_dir(&dir)? {
                let entry = entry?;
                let name = entry.file_name().to_string_lossy().into_owned();
                let ty = entry.file_type()?;
                let metadata = fs::symlink_metadata(entry.path())?;
                if ty.is_symlink()
                    || is_reparse_metadata(&metadata)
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
            let Ok(text) = self.read(&rel, 256 * 1024) else {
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
            let relative_dir = dir.strip_prefix(&self.root).map_err(|_| WsError::Escape)?;
            let _directory_guard =
                pin_directory_chain(&self.root, self.root_anchor(), relative_dir)?;
            for entry in fs::read_dir(&dir)? {
                let entry = entry?;
                let name = entry.file_name().to_string_lossy().into_owned();
                let ty = entry.file_type()?;
                let metadata = fs::symlink_metadata(entry.path())?;
                if ty.is_symlink()
                    || is_reparse_metadata(&metadata)
                    || sensitive_name(&name)
                    || name == ".git"
                {
                    continue;
                }
                if ty.is_dir() {
                    stack.push(entry.path());
                } else if ty.is_file() && metadata.len() <= MAX_FILE_BYTES {
                    if out.len() >= MAX_SNAPSHOT_FILES {
                        return Err(WsError::TooLarge);
                    }
                    // Keep the PathBuf alive while relative_file borrows from it.
                    let entry_path = entry.path();
                    let rel = to_str(
                        entry_path
                            .strip_prefix(&self.root)
                            .unwrap_or(Path::new(&name)),
                    );
                    let relative_file = entry_path
                        .strip_prefix(&self.root)
                        .map_err(|_| WsError::Escape)?;
                    let _parent_guard =
                        pin_parent_directories(&self.root, self.root_anchor(), relative_file)?;
                    let bytes = read_bounded_file(&entry_path, MAX_FILE_BYTES)?;
                    let digest = Sha256::digest(bytes);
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
        assert_eq!(
            workspace.resolve(root.path().join("outside.txt").to_str().unwrap()),
            Err(WsError::Escape)
        );
        assert_eq!(workspace.resolve(".env"), Err(WsError::Sensitive));
        assert_eq!(workspace.resolve(".git/config"), Err(WsError::Sensitive));
        assert_eq!(
            workspace.resolve(".git/hooks/pre-commit"),
            Err(WsError::Sensitive)
        );
        assert_eq!(workspace.resolve(".GIT/config"), Err(WsError::Sensitive));
    }

    #[cfg(windows)]
    #[test]
    fn pinned_parent_cannot_be_renamed_until_operation_finishes() {
        use super::pin_directory_chain;
        use std::path::Path;

        let root = tempfile::tempdir().expect("workspace root");
        let parent = root.path().join("parent");
        let moved = root.path().join("moved");
        std::fs::create_dir(&parent).expect("create parent");

        let workspace = Workspace::open(root.path()).expect("open workspace");
        let guard = pin_directory_chain(
            workspace.root(),
            workspace.root_anchor(),
            Path::new("parent"),
        )
        .expect("pin parent chain");
        assert!(
            std::fs::rename(&parent, &moved).is_err(),
            "a pinned parent must not be renamed while an operation uses it"
        );
        drop(guard);
        std::fs::rename(&parent, &moved).expect("rename after releasing guard");
    }

    #[cfg(windows)]
    #[test]
    fn newly_created_parent_chain_stays_pinned_until_write_finishes() {
        use super::ensure_parent_directories;
        use std::path::Path;

        let root = tempfile::tempdir().expect("workspace root");
        let parent = root.path().join("parent");
        let moved = root.path().join("moved");

        let workspace = Workspace::open(root.path()).expect("open workspace");
        let guard = ensure_parent_directories(
            workspace.root(),
            workspace.root_anchor(),
            Path::new("parent/child/file.txt"),
        )
        .expect("create and pin nested parents");
        assert!(parent.join("child").is_dir());
        assert!(
            std::fs::rename(&parent, &moved).is_err(),
            "a newly created pinned parent must not be replaceable during the write"
        );
        drop(guard);
        std::fs::rename(&parent, &moved).expect("rename after releasing guard");
    }

    #[cfg(windows)]
    #[test]
    fn canonical_workspace_root_must_match_the_initially_opened_directory() {
        use super::{
            open_directory_for_identity, open_pinned_directory, verify_same_workspace_directory,
        };

        let selected = tempfile::tempdir().expect("selected workspace");
        let replacement = tempfile::tempdir().expect("replacement workspace");
        let selected_handle =
            open_directory_for_identity(selected.path()).expect("pin selected directory");
        let replacement_path =
            std::fs::canonicalize(replacement.path()).expect("canonicalize replacement");
        let replacement_handle =
            open_pinned_directory(&replacement_path).expect("pin replacement directory");

        assert_eq!(
            verify_same_workspace_directory(&selected_handle, &replacement_handle),
            Err(WsError::Escape),
            "a path that resolves to a different directory after selection must fail closed"
        );
    }

    #[cfg(windows)]
    #[test]
    fn workspace_root_cannot_be_replaced_while_workspace_is_alive() {
        let container = tempfile::tempdir().expect("workspace container");
        let root = container.path().join("workspace");
        let moved = container.path().join("moved-workspace");
        std::fs::create_dir(&root).expect("create workspace root");

        let workspace = Workspace::open(&root).expect("open and pin workspace root");
        assert!(
            std::fs::rename(&root, &moved).is_err(),
            "the workspace root cannot be renamed while its root handle is alive"
        );
        drop(workspace);
        std::fs::rename(&root, &moved).expect("rename after workspace is dropped");
    }

    #[cfg(windows)]
    #[test]
    fn rejects_junction_parent_before_read_or_write() {
        use std::process::Command;

        let root = tempfile::tempdir().expect("workspace root");
        let outside = tempfile::tempdir().expect("outside directory");
        std::fs::write(outside.path().join("secret.txt"), "outside-secret")
            .expect("write outside file");
        let junction = root.path().join("junction");
        let output = Command::new("cmd.exe")
            .args(["/C", "mklink", "/J"])
            .arg(&junction)
            .arg(outside.path())
            .output()
            .expect("create junction command");
        assert!(
            output.status.success(),
            "junction creation failed: {}",
            String::from_utf8_lossy(&output.stderr)
        );

        let workspace = Workspace::open(root.path()).expect("open workspace");
        assert_eq!(
            workspace.resolve("junction/secret.txt"),
            Err(WsError::Escape)
        );
        assert!(workspace.read("junction/secret.txt", 1024).is_err());
        assert!(workspace
            .write("junction/created.txt", "must not escape")
            .is_err());
        assert!(!outside.path().join("created.txt").exists());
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
        assert!(workspace
            .write("escape/created.txt", "must not escape")
            .is_err());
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
