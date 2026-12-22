use crate::{Result, SupervisorError};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs::{self, File, OpenOptions},
    io::{BufReader, Read},
    path::{Component, Path, PathBuf},
};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum SandboxProfile {
    ReadOnly,
    RestrictedWorker,
    AppContainer,
    DisposableVm,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ResourceLimits {
    pub max_duration_ms: u64,
    pub max_output_bytes: u64,
    pub max_memory_bytes: u64,
    pub max_cpu_percent: u8,
    pub max_processes: u16,
    pub max_network_bytes: u64,
    pub max_file_changes: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SandboxPlan {
    pub profile: SandboxProfile,
    pub limits: ResourceLimits,
    pub network_enabled: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileEvidence {
    pub relative_path: String,
    pub length: u64,
    pub sha256: String,
}

pub const MAX_STAGED_FILE_BYTES: u64 = 67_108_864;
pub const MAX_HASHED_FILE_BYTES: u64 = 1_073_741_824;

pub fn validate_sandbox_plan(plan: &SandboxPlan) -> Result<()> {
    let limits = &plan.limits;
    if limits.max_duration_ms == 0
        || limits.max_duration_ms > 30_000
        || limits.max_output_bytes > 1_048_576
        || limits.max_memory_bytes > 536_870_912
        || limits.max_cpu_percent == 0
        || limits.max_cpu_percent > 25
        || limits.max_processes != 1
        || limits.max_network_bytes != 0
        || limits.max_file_changes != 0
    {
        return Err(SupervisorError::InvalidInput("sandbox resource limits exceed the read-only ceiling"));
    }
    if plan.network_enabled {
        return Err(SupervisorError::ProfileUnavailable("network egress is not enabled"));
    }
    if plan.profile != SandboxProfile::ReadOnly {
        return Err(SupervisorError::ProfileUnavailable(
            "Windows execution isolation is not installed or verified",
        ));
    }
    Ok(())
}

/// Returns only the requested allowlisted variables; the host environment is never copied wholesale.
pub fn filter_environment(
    source: &BTreeMap<String, String>,
    allowed_names: &[String],
) -> Result<BTreeMap<String, String>> {
    let mut allowed = BTreeSet::new();
    for name in allowed_names {
        if !valid_environment_name(name) || is_sensitive_environment_name(name) {
            return Err(SupervisorError::InvalidInput("environment allowlist contains a forbidden name"));
        }
        allowed.insert(name.as_str());
    }

    let mut filtered = BTreeMap::new();
    for (name, value) in source {
        if !allowed.contains(name.as_str()) {
            continue;
        }
        if value.len() > 4_096 || value.contains('\0') {
            return Err(SupervisorError::InvalidInput("environment value exceeds the configured limit"));
        }
        filtered.insert(name.clone(), value.clone());
    }
    Ok(filtered)
}

pub fn canonical_directory(path: &Path) -> Result<PathBuf> {
    reject_reparse_components(path)?;
    let canonical = path.canonicalize()?;
    let metadata = fs::symlink_metadata(&canonical)?;
    if !metadata.is_dir() || is_reparse_point(&metadata) {
        return Err(SupervisorError::UnsafePath);
    }
    Ok(canonical)
}

pub fn validate_stage_file(
    staging_root: &Path,
    editable_root: &Path,
    relative_path: &str,
    allowed_paths: &[String],
    expected_sha256: Option<&str>,
) -> Result<FileEvidence> {
    let root = canonical_directory(staging_root)?;
    let editable = canonical_directory(editable_root)?;
    if root.starts_with(&editable) || editable.starts_with(&root) {
        return Err(SupervisorError::UnsafePath);
    }

    let normalized = validate_relative_path(relative_path)?;
    if allowed_paths.is_empty()
        || !allowed_paths.iter().any(|allowed| {
            validate_relative_path(allowed)
                .map(|prefix| {
                    normalized == prefix
                        || normalized
                            .strip_prefix(&prefix)
                            .is_some_and(|suffix| suffix.starts_with('/'))
                })
                .unwrap_or(false)
        })
    {
        return Err(SupervisorError::UnsafePath);
    }

    let candidate = root.join(&normalized);
    reject_reparse_components(&candidate)?;
    let canonical = candidate.canonicalize()?;
    if !canonical.starts_with(&root) {
        return Err(SupervisorError::UnsafePath);
    }
    let metadata = fs::symlink_metadata(&canonical)?;
    if !metadata.is_file() || is_reparse_point(&metadata) {
        return Err(SupervisorError::UnsafePath);
    }

    let (length, hash) = sha256_file_evidence_bounded(&canonical, MAX_STAGED_FILE_BYTES)?;
    if let Some(expected) = expected_sha256 {
        if !valid_sha256(expected) || !constant_time_hex_eq(&hash, expected) {
            return Err(SupervisorError::IntegrityFailure("staged file digest does not match"));
        }
    }

    Ok(FileEvidence {
        relative_path: normalized,
        length,
        sha256: hash,
    })
}

pub fn canonical_file_under(root: &Path, relative_path: &str) -> Result<PathBuf> {
    let canonical_root = canonical_directory(root)?;
    let normalized = validate_relative_path(relative_path)?;
    let candidate = canonical_root.join(normalized);
    reject_reparse_components(&candidate)?;
    let canonical = candidate.canonicalize()?;
    if !canonical.starts_with(&canonical_root) {
        return Err(SupervisorError::UnsafePath);
    }
    let metadata = fs::symlink_metadata(&canonical)?;
    if !metadata.is_file() || is_reparse_point(&metadata) {
        return Err(SupervisorError::UnsafePath);
    }
    Ok(canonical)
}

pub fn validate_relative_path(raw: &str) -> Result<String> {
    if raw.is_empty()
        || raw.len() > 1_024
        || raw.starts_with('/')
        || raw.starts_with('\\')
        || raw.contains('\\')
        || raw.contains(':')
        || raw.contains('\0')
    {
        return Err(SupervisorError::UnsafePath);
    }
    for part in raw.split('/') {
        if part.is_empty()
            || part == "."
            || part == ".."
            || part.ends_with('.')
            || part.ends_with(' ')
            || part.chars().any(|character| {
                character <= '\u{001f}'
                    || character == '\u{007f}'
                    || matches!(character, '<' | '>' | '"' | '|' | '?' | '*')
            })
            || is_reserved_windows_device_component(part)
        {
            return Err(SupervisorError::UnsafePath);
        }
    }

    let path = Path::new(raw);
    for component in path.components() {
        match component {
            Component::Normal(_) => {}
            _ => return Err(SupervisorError::UnsafePath),
        }
    }
    Ok(raw.to_owned())
}

fn is_reserved_windows_device_component(component: &str) -> bool {
    let stem = component.split('.').next().unwrap_or_default();
    let upper = stem.to_ascii_uppercase();
    matches!(upper.as_str(), "CON" | "PRN" | "AUX" | "NUL")
        || matches!(
            upper.as_str(),
            "COM1" | "COM2" | "COM3" | "COM4" | "COM5" | "COM6" | "COM7" | "COM8" | "COM9"
                | "LPT1" | "LPT2" | "LPT3" | "LPT4" | "LPT5" | "LPT6" | "LPT7" | "LPT8" | "LPT9"
                | "COM¹" | "COM²" | "COM³" | "LPT¹" | "LPT²" | "LPT³"
        )
}

pub fn sha256_file(path: &Path) -> Result<String> {
    sha256_file_bounded(path, MAX_HASHED_FILE_BYTES)
}

/// Hash one regular file without reading beyond the caller's explicit byte budget.
/// The size is checked before and after reading to detect concurrent size changes.
pub fn sha256_file_bounded(path: &Path, max_bytes: u64) -> Result<String> {
    sha256_file_evidence_bounded(path, max_bytes).map(|(_, digest)| digest)
}

/// Hash one regular file and return the size observed through the same opened
/// handle. Callers use this pair for manifest evidence to avoid path re-open races.
pub fn sha256_file_evidence_bounded(path: &Path, max_bytes: u64) -> Result<(u64, String)> {
    if max_bytes == 0 {
        return Err(SupervisorError::InvalidInput("file hash byte limit must be positive"));
    }
    let file = open_file_without_following_reparse_points(path)?;
    let metadata = file.metadata()?;
    let initial_length = metadata.len();
    if !metadata.is_file() || initial_length > max_bytes {
        return Err(SupervisorError::InvalidInput("file exceeds the configured hash byte limit"));
    }

    let mut reader = BufReader::new(file);
    let mut digest = Sha256::new();
    let mut total = 0_u64;
    let mut buffer = [0_u8; 64 * 1024];
    loop {
        let read = reader.read(&mut buffer)?;
        if read == 0 {
            break;
        }
        total = total
            .checked_add(read as u64)
            .ok_or(SupervisorError::IntegrityFailure("file hash byte count overflow"))?;
        if total > max_bytes {
            return Err(SupervisorError::InvalidInput("file grew beyond the configured hash byte limit"));
        }
        digest.update(&buffer[..read]);
    }

    let final_length = reader.get_ref().metadata()?.len();
    if total != initial_length || final_length != initial_length {
        return Err(SupervisorError::IntegrityFailure("file size changed while hashing"));
    }
    Ok((initial_length, encode_hex(&digest.finalize())))
}

/// Open an existing regular file read-only without following its final
/// reparse/symlink component or accepting multiple hard links.
pub fn open_existing_file_read_safe(path: &Path) -> Result<File> {
    reject_reparse_components(path)?;
    open_file_without_following_reparse_points(path)
}

/// Open an existing regular file for read/write with the same final-component,
/// regular-file and single-link checks used by evidence hashing.
pub fn open_existing_file_read_write_safe(path: &Path) -> Result<File> {
    reject_reparse_components(path)?;
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        const FILE_FLAG_OPEN_REPARSE_POINT: u32 = 0x0020_0000;
        const FILE_SHARE_READ: u32 = 0x0000_0001;
        let file = OpenOptions::new()
            .read(true)
            .write(true)
            .share_mode(FILE_SHARE_READ)
            .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
            .open(path)?;
        if !file.metadata()?.is_file() || is_reparse_point(&file.metadata()?) {
            return Err(SupervisorError::UnsafePath);
        }
        reject_multiple_hard_links(&file)?;
        Ok(file)
    }
    #[cfg(unix)]
    {
        let file = OpenOptions::new().read(true).write(true).open(path)?;
        if !file.metadata()?.is_file() {
            return Err(SupervisorError::UnsafePath);
        }
        reject_multiple_hard_links(&file)?;
        Ok(file)
    }
    #[cfg(not(any(windows, unix)))]
    {
        Ok(OpenOptions::new().read(true).write(true).open(path)?)
    }
}

fn open_file_without_following_reparse_points(path: &Path) -> Result<File> {
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        const FILE_FLAG_OPEN_REPARSE_POINT: u32 = 0x0020_0000;
        let file = OpenOptions::new()
            .read(true)
            .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
            .open(path)?;
        if is_reparse_point(&file.metadata()?) {
            return Err(SupervisorError::UnsafePath);
        }
        reject_multiple_hard_links(&file)?;
        Ok(file)
    }
    #[cfg(unix)]
    {
        let file = OpenOptions::new().read(true).open(path)?;
        reject_multiple_hard_links(&file)?;
        Ok(file)
    }
    #[cfg(not(any(windows, unix)))]
    {
        Ok(OpenOptions::new().read(true).open(path)?)
    }
}

#[cfg(windows)]
fn reject_multiple_hard_links(file: &File) -> Result<()> {
    use std::os::windows::io::AsRawHandle;
    use windows_sys::Win32::{
        Foundation::HANDLE,
        Storage::FileSystem::{GetFileInformationByHandle, BY_HANDLE_FILE_INFORMATION},
    };
    let mut information = BY_HANDLE_FILE_INFORMATION::default();
    let result = unsafe {
        GetFileInformationByHandle(file.as_raw_handle() as HANDLE, &mut information)
    };
    if result == 0 {
        return Err(std::io::Error::last_os_error().into());
    }
    if information.nNumberOfLinks != 1
        || information.dwFileAttributes & 0x0000_0400 != 0
    {
        return Err(SupervisorError::UnsafePath);
    }
    Ok(())
}

#[cfg(unix)]
fn reject_multiple_hard_links(file: &File) -> Result<()> {
    use std::os::unix::fs::MetadataExt;
    if file.metadata()?.nlink() != 1 {
        return Err(SupervisorError::UnsafePath);
    }
    Ok(())
}

#[cfg(not(any(windows, unix)))]
fn reject_multiple_hard_links(_file: &File) -> Result<()> {
    Ok(())
}

pub fn sha256_bytes(bytes: &[u8]) -> String {
    encode_hex(&Sha256::digest(bytes))
}

pub fn valid_sha256(value: &str) -> bool {
    value.len() == 64 && value.bytes().all(|byte| byte.is_ascii_hexdigit())
}

fn reject_reparse_components(path: &Path) -> Result<()> {
    let absolute = if path.is_absolute() {
        path.to_path_buf()
    } else {
        std::env::current_dir()?.join(path)
    };
    if absolute
        .components()
        .any(|component| matches!(component, Component::ParentDir | Component::CurDir))
    {
        return Err(SupervisorError::UnsafePath);
    }
    let mut current = PathBuf::new();
    for component in absolute.components() {
        current.push(component.as_os_str());
        let metadata = fs::symlink_metadata(&current)?;
        if metadata.file_type().is_symlink() || is_reparse_point(&metadata) {
            return Err(SupervisorError::UnsafePath);
        }
    }
    Ok(())
}

#[cfg(windows)]
fn is_reparse_point(metadata: &fs::Metadata) -> bool {
    use std::os::windows::fs::MetadataExt;
    metadata.file_attributes() & 0x0000_0400 != 0
}

#[cfg(not(windows))]
fn is_reparse_point(_metadata: &fs::Metadata) -> bool {
    false
}

fn valid_environment_name(name: &str) -> bool {
    let mut bytes = name.bytes();
    matches!(bytes.next(), Some(b'A'..=b'Z' | b'_'))
        && bytes.all(|byte| byte.is_ascii_uppercase() || byte.is_ascii_digit() || byte == b'_')
        && name.len() <= 64
}

fn is_sensitive_environment_name(name: &str) -> bool {
    let upper = name.to_ascii_uppercase();
    [
        "PATH", "TEMP", "TMP", "HOME", "USERPROFILE", "APPDATA", "LOCALAPPDATA",
        "HOMEDRIVE", "HOMEPATH", "TOKEN", "SECRET", "PASSWORD", "CREDENTIAL",
        "COOKIE", "AUTH", "API_KEY", "PRIVATE_KEY",
    ]
    .iter()
    .any(|forbidden| upper == *forbidden || upper.contains(forbidden))
}

fn constant_time_hex_eq(expected: &str, supplied: &str) -> bool {
    if expected.len() != supplied.len() || !valid_sha256(supplied) {
        return false;
    }
    let mut difference = 0_u8;
    for (left, right) in expected.bytes().zip(supplied.bytes()) {
        difference |= left.to_ascii_lowercase() ^ right.to_ascii_lowercase();
    }
    difference == 0
}

fn encode_hex(bytes: &[u8]) -> String {
    let mut output = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        use std::fmt::Write as _;
        let _ = write!(&mut output, "{byte:02x}");
    }
    output
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        fs::{self, File},
        io::Write,
        time::{SystemTime, UNIX_EPOCH},
    };

    fn temporary_root() -> PathBuf {
        let unique = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|value| value.as_nanos())
            .unwrap_or(0);
        let path = std::env::temp_dir().join(format!("kse-supervisor-{unique}"));
        fs::create_dir_all(&path).unwrap();
        path
    }

    #[test]
    fn traversal_and_absolute_paths_are_rejected() {
        assert!(validate_relative_path("../outside").is_err());
        assert!(validate_relative_path("safe/../../outside").is_err());
        assert!(validate_relative_path("C:/outside").is_err());
        assert!(validate_relative_path("/outside").is_err());
        assert!(validate_relative_path("safe/file.txt").is_ok());
    }

    #[test]
    fn windows_reserved_names_and_ambiguous_components_are_rejected() {
        for path in [
            "CON",
            "con.txt",
            "NUL.log",
            "COM1",
            "lpt9.csv",
            "safe/trailing.",
            "safe/trailing ",
            "safe/bad<name>.txt",
            "safe/question?.txt",
        ] {
            assert!(validate_relative_path(path).is_err(), "path should be rejected: {path}");
        }
        assert!(validate_relative_path("conifer/file.txt").is_ok());
        assert!(validate_relative_path("COM10/file.txt").is_ok());
    }

    #[test]
    fn bounded_file_hash_rejects_oversized_input() {
        let root = temporary_root();
        let file = root.join("large.bin");
        assert!(fs::write(&file, b"12345").is_ok());
        assert!(sha256_file_bounded(&file, 4).is_err());
        assert!(sha256_file_bounded(&file, 5).is_ok());
        assert!(sha256_file_bounded(&file, 0).is_err());
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn stage_validation_requires_disjoint_roots_and_allowlisted_files() {
        let root = temporary_root();
        let staging = root.join("stage");
        let editable = root.join("source");
        fs::create_dir_all(&staging).unwrap();
        fs::create_dir_all(&editable).unwrap();
        let mut file = File::create(staging.join("src.rs")).unwrap();
        file.write_all(b"safe staged content").unwrap();
        let allowed = vec!["src.rs".to_owned()];
        let evidence = validate_stage_file(
            &staging,
            &editable,
            "src.rs",
            &allowed,
            None,
        );
        assert!(evidence.is_ok());
        assert!(validate_stage_file(
            &staging,
            &editable,
            "../source/private",
            &allowed,
            None
        )
        .is_err());
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn hash_evidence_returns_size_from_the_hashed_file_handle() {
        let root = temporary_root();
        let file = root.join("evidence.bin");
        assert!(fs::write(&file, b"evidence").is_ok());
        let evidence = sha256_file_evidence_bounded(&file, 128);
        assert!(evidence.is_ok());
        let (length, digest) = evidence.unwrap();
        assert_eq!(length, 8);
        assert_eq!(digest, sha256_bytes(b"evidence"));
        let _ = fs::remove_dir_all(root);
    }

    #[cfg(unix)]
    #[test]
    fn bounded_hash_rejects_hard_linked_files() {
        let root = temporary_root();
        let original = root.join("original.bin");
        let alias = root.join("alias.bin");
        assert!(fs::write(&original, b"secret").is_ok());
        assert!(fs::hard_link(&original, &alias).is_ok());
        assert!(sha256_file_bounded(&alias, 64).is_err());
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn environment_filter_never_copies_unlisted_or_secret_variables() {
        let mut source = BTreeMap::new();
        source.insert("RUST_LOG".to_owned(), "warn".to_owned());
        source.insert("GITHUB_TOKEN".to_owned(), "secret".to_owned());
        let allow = vec!["RUST_LOG".to_owned()];
        let filtered = filter_environment(&source, &allow).unwrap();
        assert_eq!(filtered.len(), 1);
        assert_eq!(filtered.get("RUST_LOG").map(String::as_str), Some("warn"));
        assert!(filter_environment(&source, &["GITHUB_TOKEN".to_owned()]).is_err());
    }

    #[test]
    fn allowlist_prefix_does_not_match_sibling_names() {
        let root = temporary_root();
        let staging = root.join("stage");
        let editable = root.join("source");
        assert!(fs::create_dir_all(&staging).is_ok());
        assert!(fs::create_dir_all(&editable).is_ok());
        assert!(fs::write(staging.join("src_evil.rs"), b"not allowed").is_ok());
        let allowed = vec!["src".to_owned()];
        assert!(validate_stage_file(
            &staging,
            &editable,
            "src_evil.rs",
            &allowed,
            None
        ).is_err());
        assert!(validate_relative_path(r"\\\\server\\share\\file").is_err());
        assert!(validate_relative_path("safe/file.txt:stream").is_err());
        let _ = fs::remove_dir_all(root);
    }

    #[cfg(unix)]
    #[test]
    fn stage_validation_rejects_symlink_escape() {
        use std::os::unix::fs::symlink;
        let root = temporary_root();
        let staging = root.join("stage");
        let editable = root.join("source");
        fs::create_dir_all(&staging).unwrap();
        fs::create_dir_all(&editable).unwrap();
        fs::write(editable.join("secret.txt"), b"secret").unwrap();
        symlink(editable.join("secret.txt"), staging.join("link.txt")).unwrap();
        assert!(validate_stage_file(
            &staging,
            &editable,
            "link.txt",
            &["link.txt".to_owned()],
            None
        )
        .is_err());
        fs::remove_dir_all(root).unwrap();
    }
}
