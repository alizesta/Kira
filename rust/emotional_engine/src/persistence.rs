//! Durable, character-scoped persistence for Rust-owned emotional aggregates.
use crate::identity::CharacterId;
use kira_core::validate_finite_timestamp;
use serde_json::{json, Value};
use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

pub const SIDECAR_SCHEMA_VERSION: u32 = 2;
const AGGREGATE_SCHEMA: u64 = 5;
const LEGACY_AGGREGATE_SCHEMA: u64 = 4;
const MAX_PERSISTED_BYTES: u64 = 32 * 1024 * 1024;
pub(crate) const RESTORE_CLOCK_SKEW_TOLERANCE_SECONDS: f64 = 1e-3;
const TIMESTAMP_TOLERANCE: f64 = 1e-6;
static TEMP_SEQUENCE: AtomicU64 = AtomicU64::new(0);

#[derive(Clone, Debug)]
pub struct StoredEnvelope {
    pub schema_version: u32,
    pub captured_at: f64,
    pub value: Value,
}

fn io_error(context: &str, error: io::Error) -> String {
    format!("{context}: {error}")
}

fn finite_timestamp(value: Option<f64>) -> Option<f64> {
    value.and_then(|number| validate_finite_timestamp(number).ok())
}

fn exact_keys(value: &Value, keys: &[&str]) -> bool {
    value.as_object().is_some_and(|object| {
        object.len() == keys.len() && keys.iter().all(|key| object.contains_key(*key))
    })
}

fn number(value: &Value, key: &str) -> Option<f64> {
    value.get(key).and_then(Value::as_f64)
}

fn aggregate_matches(value: &Value, id: &CharacterId, captured_at: f64) -> bool {
    value.get("schema_version").and_then(Value::as_u64) == Some(AGGREGATE_SCHEMA)
        && value.get("character_id").and_then(Value::as_str) == Some(id.as_str())
        && number(value, "captured_at")
            .is_some_and(|stored| (stored - captured_at).abs() <= TIMESTAMP_TOLERANCE)
}

fn validate_envelope(value: &Value, id: &CharacterId, now: f64) -> Result<StoredEnvelope, String> {
    let schema = value
        .get("schema_version")
        .and_then(Value::as_u64)
        .and_then(|version| u32::try_from(version).ok())
        .ok_or_else(|| "sidecar schema version is invalid".to_owned())?;
    // Canonical schema-v5 aggregate is stored directly; there is no sidecar wrapper.
    if u64::from(schema) == AGGREGATE_SCHEMA {
        if value.get("character_id").and_then(Value::as_str) != Some(id.as_str()) {
            return Err("aggregate character scope mismatch".to_owned());
        }
        let captured_at = finite_timestamp(number(value, "captured_at"))
            .ok_or_else(|| "aggregate capture timestamp is invalid".to_owned())?;
        if captured_at - now > RESTORE_CLOCK_SKEW_TOLERANCE_SECONDS {
            return Err("aggregate snapshot is from the future".to_owned());
        }
        // Normalize to the in-memory restore adapter shape. The wrapper is never written;
        // it only keeps the existing restore coordinator independent of the on-disk schema.
        return Ok(StoredEnvelope {
            schema_version: SIDECAR_SCHEMA_VERSION,
            captured_at,
            value: json!({
                "schema_version": SIDECAR_SCHEMA_VERSION,
                "character_id": id.as_str(),
                "captured_at": captured_at,
                "aggregate": value.clone(),
            }),
        });
    }
    if value.get("character_id").and_then(Value::as_str) != Some(id.as_str()) {
        return Err("sidecar character scope mismatch".to_owned());
    }
    let captured_at = finite_timestamp(number(value, "captured_at"))
        .ok_or_else(|| "sidecar capture timestamp is invalid".to_owned())?;
    if captured_at - now > RESTORE_CLOCK_SKEW_TOLERANCE_SECONDS {
        return Err("sidecar snapshot is from the future".to_owned());
    }

    match schema {
        1 => {
            if !exact_keys(
                value,
                &[
                    "schema_version",
                    "character_id",
                    "captured_at",
                    "snapshot",
                    "learning",
                ],
            ) {
                return Err("legacy sidecar envelope has unexpected fields".to_owned());
            }
            let snapshot = value
                .get("snapshot")
                .ok_or_else(|| "legacy sidecar snapshot is missing".to_owned())?;
            let learning = value
                .get("learning")
                .ok_or_else(|| "legacy sidecar learning payload is missing".to_owned())?;
            if !snapshot.is_object()
                || snapshot.get("character_id").and_then(Value::as_str) != Some(id.as_str())
                || number(snapshot, "captured_at")
                    .is_none_or(|stored| (stored - captured_at).abs() > TIMESTAMP_TOLERANCE)
                || !learning.is_object()
                || learning.get("character_id").and_then(Value::as_str) != Some(id.as_str())
            {
                return Err(
                    "legacy sidecar payload failed character or timestamp validation".to_owned(),
                );
            }
        }
        SIDECAR_SCHEMA_VERSION => {
            if !exact_keys(
                value,
                &["schema_version", "character_id", "captured_at", "aggregate"],
            ) {
                return Err("aggregate sidecar envelope has unexpected fields".to_owned());
            }
            let aggregate = value
                .get("aggregate")
                .ok_or_else(|| "aggregate sidecar body is missing".to_owned())?;
            let aggregate_schema = aggregate.get("schema_version").and_then(Value::as_u64);
            if !matches!(
                aggregate_schema,
                Some(LEGACY_AGGREGATE_SCHEMA) | Some(AGGREGATE_SCHEMA)
            ) || aggregate.get("character_id").and_then(Value::as_str) != Some(id.as_str())
                || number(aggregate, "captured_at")
                    .is_none_or(|stored| (stored - captured_at).abs() > TIMESTAMP_TOLERANCE)
            {
                return Err(
                    "legacy aggregate sidecar body failed scope or timestamp validation".to_owned(),
                );
            }
        }
        _ => return Err(format!("unsupported sidecar schema version: {schema}")),
    }

    Ok(StoredEnvelope {
        schema_version: schema,
        captured_at,
        value: value.clone(),
    })
}

fn read_json(path: &Path) -> Result<Option<Value>, String> {
    let mut file = match File::open(path) {
        Ok(file) => file,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(io_error("cannot open persistence file", error)),
    };
    let metadata = file
        .metadata()
        .map_err(|error| io_error("cannot inspect persistence file", error))?;
    if metadata.len() > MAX_PERSISTED_BYTES {
        return Err("persistence file exceeds the 32 MiB safety limit".to_owned());
    }
    let mut encoded = String::with_capacity(metadata.len() as usize);
    file.read_to_string(&mut encoded)
        .map_err(|error| io_error("cannot read persistence file", error))?;
    let value = serde_json::from_str(&encoded)
        .map_err(|error| format!("persistence JSON is invalid: {error}"))?;
    Ok(Some(value))
}

fn read_envelope(path: &Path, id: &CharacterId, now: f64) -> Option<StoredEnvelope> {
    let value = read_json(path).ok()??;
    validate_envelope(&value, id, now).ok()
}

fn sidecar_path(directory: &Path, id: &CharacterId) -> PathBuf {
    directory.join(format!("{}.emotion.json", id.as_str()))
}

fn backup_path(directory: &Path, id: &CharacterId) -> PathBuf {
    directory.join(format!("{}.emotion.json.bak", id.as_str()))
}

fn legacy_sidecar_path(directory: &Path, id: &CharacterId) -> PathBuf {
    directory.join(format!("{}.self_awareness.shadow.json", id.as_str()))
}

fn legacy_backup_path(directory: &Path, id: &CharacterId) -> PathBuf {
    directory.join(format!("{}.self_awareness.shadow.json.bak", id.as_str()))
}

/// Detect both current and pre-lifecycle filenames without modifying either generation.
pub fn has_sidecar_files(directory: &Path, id: &CharacterId) -> bool {
    [
        sidecar_path(directory, id),
        backup_path(directory, id),
        legacy_sidecar_path(directory, id),
        legacy_backup_path(directory, id),
    ]
    .iter()
    .any(|path| path.exists())
}

fn rollback_path(directory: &Path, id: &CharacterId) -> PathBuf {
    directory.join(format!("{}.emotion.previous.json", id.as_str()))
}

#[cfg(windows)]
fn replace_file(source: &Path, destination: &Path) -> io::Result<()> {
    use std::os::windows::ffi::OsStrExt;

    #[link(name = "Kernel32")]
    extern "system" {
        fn MoveFileExW(existing_name: *const u16, new_name: *const u16, flags: u32) -> i32;
    }

    let source_wide: Vec<u16> = source.as_os_str().encode_wide().chain(Some(0)).collect();
    let destination_wide: Vec<u16> = destination
        .as_os_str()
        .encode_wide()
        .chain(Some(0))
        .collect();
    const MOVEFILE_REPLACE_EXISTING: u32 = 0x1;
    const MOVEFILE_WRITE_THROUGH: u32 = 0x8;

    let result = unsafe {
        MoveFileExW(
            source_wide.as_ptr(),
            destination_wide.as_ptr(),
            MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH,
        )
    };
    if result == 0 {
        Err(io::Error::last_os_error())
    } else {
        Ok(())
    }
}

#[cfg(not(windows))]
fn replace_file(source: &Path, destination: &Path) -> io::Result<()> {
    fs::rename(source, destination)
}

#[cfg(unix)]
fn sync_directory(directory: &Path) -> io::Result<()> {
    File::open(directory)?.sync_all()
}

#[cfg(not(unix))]
fn sync_directory(_directory: &Path) -> io::Result<()> {
    Ok(())
}

fn atomic_write(path: &Path, encoded: &str) -> Result<(), String> {
    let parent = path
        .parent()
        .ok_or_else(|| "persistence path has no parent directory".to_owned())?;
    fs::create_dir_all(parent)
        .map_err(|error| io_error("cannot create persistence directory", error))?;

    let file_name = path
        .file_name()
        .and_then(|name| name.to_str())
        .ok_or_else(|| "persistence filename is invalid".to_owned())?;
    let mut temporary_path = None;
    let mut last_error = None;

    for _ in 0..32 {
        let sequence = TEMP_SEQUENCE.fetch_add(1, Ordering::Relaxed);
        let candidate = parent.join(format!(
            ".{file_name}.{}.{}.tmp",
            std::process::id(),
            sequence
        ));
        match OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&candidate)
        {
            Ok(mut file) => {
                if let Err(error) = file
                    .write_all(encoded.as_bytes())
                    .and_then(|_| file.sync_all())
                {
                    let _ = fs::remove_file(&candidate);
                    return Err(io_error("cannot flush temporary persistence file", error));
                }
                drop(file);
                temporary_path = Some(candidate);
                break;
            }
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {
                last_error = Some(error);
            }
            Err(error) => {
                return Err(io_error("cannot create temporary persistence file", error));
            }
        }
    }

    let temporary = temporary_path.ok_or_else(|| {
        last_error
            .map(|error| io_error("cannot allocate unique persistence file", error))
            .unwrap_or_else(|| "cannot allocate unique persistence file".to_owned())
    })?;

    if let Err(error) = replace_file(&temporary, path) {
        let _ = fs::remove_file(&temporary);
        return Err(io_error("atomic persistence replacement failed", error));
    }
    sync_directory(parent).map_err(|error| io_error("cannot sync persistence directory", error))
}

fn encode(value: &Value) -> Result<String, String> {
    serde_json::to_string(value)
        .map_err(|error| format!("persistence serialization failed: {error}"))
}

pub fn load_sidecar_candidates(
    directory: &Path,
    id: &CharacterId,
    minimum_captured_at: f64,
    now: f64,
) -> Result<Vec<StoredEnvelope>, String> {
    if !minimum_captured_at.is_finite()
        || minimum_captured_at < 0.0
        || !now.is_finite()
        || now < minimum_captured_at
    {
        return Err("recovery timestamp range is invalid".to_owned());
    }

    let mut candidates = Vec::new();
    for path in [
        sidecar_path(directory, id),
        backup_path(directory, id),
        legacy_sidecar_path(directory, id),
        legacy_backup_path(directory, id),
    ] {
        if let Some(candidate) = read_envelope(&path, id, now) {
            if candidate.captured_at >= minimum_captured_at {
                candidates.push(candidate);
            }
        }
    }
    candidates.sort_by(|left, right| {
        right
            .captured_at
            .partial_cmp(&left.captured_at)
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    Ok(candidates)
}

pub fn save_rollback_point(
    directory: &Path,
    id: &CharacterId,
    captured_at: f64,
    aggregate_payload: &str,
) -> Result<PathBuf, String> {
    if !captured_at.is_finite() || captured_at < 0.0 {
        return Err("rollback checkpoint timestamp is invalid".to_owned());
    }
    let aggregate: Value = serde_json::from_str(aggregate_payload)
        .map_err(|error| format!("rollback aggregate JSON is invalid: {error}"))?;
    if !aggregate_matches(&aggregate, id, captured_at) {
        return Err("rollback checkpoint has an invalid character scope or timestamp".to_owned());
    }
    // Rollback points use the same canonical aggregate document; no second envelope schema.
    let path = rollback_path(directory, id);
    atomic_write(&path, &encode(&aggregate)?)?;
    let read_back = read_json(&path)?
        .ok_or_else(|| "rollback checkpoint disappeared after write".to_owned())?;
    if read_back != aggregate {
        return Err("rollback checkpoint read-back did not match captured state".to_owned());
    }
    Ok(path)
}

#[cfg(test)]
pub fn save_sidecar(
    directory: &Path,
    id: &CharacterId,
    now: f64,
    aggregate_payload: &str,
) -> Result<PathBuf, String> {
    if !now.is_finite() || now < 0.0 {
        return Err("snapshot timestamp must be finite and non-negative".to_owned());
    }
    let aggregate: Value = serde_json::from_str(aggregate_payload)
        .map_err(|error| format!("native aggregate JSON is invalid: {error}"))?;
    if !aggregate_matches(&aggregate, id, now) {
        return Err("native aggregate failed persistence scope or timestamp validation".to_owned());
    }

    if aggregate.get("schema_version").and_then(Value::as_u64) != Some(AGGREGATE_SCHEMA) {
        return Err("only canonical schema-v5 aggregates may be written".to_owned());
    }
    // Persist the aggregate itself as the sole versioned document (no schema-2 sidecar wrapper).
    let encoded = encode(&aggregate)?;
    let primary = sidecar_path(directory, id);
    let backup = backup_path(directory, id);
    let candidates = load_sidecar_candidates(directory, id, 0.0, f64::MAX)?;
    if (primary.exists() || backup.exists()) && candidates.is_empty() {
        return Err(
            "existing sidecar and recovery copy are invalid; refusing overwrite".to_owned(),
        );
    }
    if candidates
        .iter()
        .any(|candidate| candidate.captured_at > now)
    {
        return Err("refusing to overwrite a newer persisted character generation".to_owned());
    }
    if let Some(previous) = candidates.first() {
        let previous_aggregate = previous.value.get("aggregate");
        let backup_value = match previous_aggregate {
            Some(aggregate)
                if aggregate.get("schema_version").and_then(Value::as_u64)
                    == Some(AGGREGATE_SCHEMA) =>
            {
                aggregate
            }
            _ => &previous.value,
        };
        atomic_write(&backup, &encode(backup_value)?)?;
    }
    atomic_write(&primary, &encoded)?;

    let written = read_json(&primary)?
        .ok_or_else(|| "persisted aggregate disappeared after atomic write".to_owned())?;
    let validated = validate_envelope(&written, id, now)?;
    if validated.schema_version != SIDECAR_SCHEMA_VERSION
        || !aggregate_matches(&written, id, now)
        || written != aggregate
    {
        return Err("persisted aggregate read-back did not match the saved generation".to_owned());
    }
    Ok(primary)
}

pub fn load_rollback_point(
    directory: &Path,
    id: &CharacterId,
    now: f64,
) -> Result<(f64, String), String> {
    if !now.is_finite() || now < 0.0 {
        return Err("rollback restore timestamp is invalid".to_owned());
    }
    let path = rollback_path(directory, id);
    let legacy_path = directory.join(format!("{}.authority.rollback.json", id.as_str()));
    let value = read_json(&path)?
        .or(read_json(&legacy_path)?)
        .ok_or_else(|| "Rust previous-generation checkpoint is missing".to_owned())?;
    if value.get("schema_version").and_then(Value::as_u64) == Some(AGGREGATE_SCHEMA) {
        let captured_at = finite_timestamp(number(&value, "captured_at"))
            .ok_or_else(|| "Rust rollback checkpoint timestamp is invalid".to_owned())?;
        if captured_at - now > RESTORE_CLOCK_SKEW_TOLERANCE_SECONDS || !aggregate_matches(&value, id, captured_at) {
            return Err(
                "canonical Rust rollback aggregate failed scope or timestamp validation".to_owned(),
            );
        }
        return Ok((captured_at, encode(&value)?));
    }
    // Read-only compatibility for rollback envelopes written before schema v5.
    if !exact_keys(
        &value,
        &["schema_version", "character_id", "captured_at", "aggregate"],
    ) || value.get("schema_version").and_then(Value::as_u64) != Some(2)
        || value.get("character_id").and_then(Value::as_str) != Some(id.as_str())
    {
        return Err("Rust rollback checkpoint failed schema or character validation".to_owned());
    }
    let captured_at = finite_timestamp(number(&value, "captured_at"))
        .ok_or_else(|| "Rust rollback checkpoint timestamp is invalid".to_owned())?;
    if captured_at - now > RESTORE_CLOCK_SKEW_TOLERANCE_SECONDS {
        return Err("Rust rollback checkpoint is from the future".to_owned());
    }
    let aggregate = value
        .get("aggregate")
        .ok_or_else(|| "Rust rollback aggregate is missing".to_owned())?;
    let schema = aggregate.get("schema_version").and_then(Value::as_u64);
    if !matches!(
        schema,
        Some(LEGACY_AGGREGATE_SCHEMA) | Some(AGGREGATE_SCHEMA)
    ) || aggregate.get("character_id").and_then(Value::as_str) != Some(id.as_str())
        || number(aggregate, "captured_at")
            .is_none_or(|stored| (stored - captured_at).abs() > TIMESTAMP_TOLERANCE)
    {
        return Err(
            "legacy Rust rollback aggregate failed scope or timestamp validation".to_owned(),
        );
    }
    Ok((captured_at, encode(aggregate)?))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU64, Ordering};

    static TEST_DIR_SEQUENCE: AtomicU64 = AtomicU64::new(0);

    fn directory() -> PathBuf {
        let sequence = TEST_DIR_SEQUENCE.fetch_add(1, Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!(
            "kira-rust-persistence-{}-{sequence}",
            std::process::id()
        ));
        fs::create_dir_all(&path).unwrap();
        path
    }

    fn character(value: &str) -> CharacterId {
        CharacterId::new(value.to_owned()).unwrap()
    }

    fn aggregate(id: &CharacterId, captured_at: f64) -> String {
        encode(&json!({
            "schema_version": AGGREGATE_SCHEMA,
            "character_id": id.as_str(),
            "captured_at": captured_at,
        }))
        .unwrap()
    }

    #[test]
    fn sidecar_save_rotates_last_good_generation_and_enforces_scope() {
        let directory = directory();
        let kira = character("kira");
        let ren = character("ren");

        save_sidecar(&directory, &kira, 10.0, &aggregate(&kira, 10.0)).unwrap();
        let first_generation = read_json(&sidecar_path(&directory, &kira))
            .unwrap()
            .unwrap();
        assert_eq!(
            first_generation["schema_version"].as_u64(),
            Some(AGGREGATE_SCHEMA)
        );
        assert!(first_generation.get("aggregate").is_none());
        save_sidecar(&directory, &kira, 11.0, &aggregate(&kira, 11.0)).unwrap();
        let backup = read_json(&backup_path(&directory, &kira)).unwrap().unwrap();
        assert_eq!(backup["schema_version"].as_u64(), Some(AGGREGATE_SCHEMA));
        assert!(backup.get("aggregate").is_none());

        let candidates = load_sidecar_candidates(&directory, &kira, 0.0, 20.0).unwrap();
        assert_eq!(candidates.len(), 2);
        assert_eq!(candidates[0].captured_at, 11.0);
        assert_eq!(candidates[1].captured_at, 10.0);
        assert!(load_sidecar_candidates(&directory, &ren, 0.0, 20.0)
            .unwrap()
            .is_empty());
        assert!(save_sidecar(&directory, &kira, 9.0, &aggregate(&kira, 9.0)).is_err());

        fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn sidecar_loader_accepts_small_clock_skew_but_rejects_larger_future_generations() {
        let close_directory = directory();
        let kira = character("kira");
        save_sidecar(
            &close_directory,
            &kira,
            10.0005,
            &aggregate(&kira, 10.0005),
        )
        .unwrap();
        let close = load_sidecar_candidates(&close_directory, &kira, 0.0, 10.0).unwrap();
        assert_eq!(close.len(), 1);
        assert_eq!(close[0].captured_at, 10.0005);
        fs::remove_dir_all(close_directory).unwrap();

        let future_directory = directory();
        save_sidecar(
            &future_directory,
            &kira,
            10.01,
            &aggregate(&kira, 10.01),
        )
        .unwrap();
        assert!(load_sidecar_candidates(&future_directory, &kira, 0.0, 10.0)
            .unwrap()
            .is_empty());
        fs::remove_dir_all(future_directory).unwrap();
    }

    #[test]
    fn corrupt_primary_recovers_from_last_known_good_backup() {
        let directory = directory();
        let kira = character("kira");

        save_sidecar(&directory, &kira, 10.0, &aggregate(&kira, 10.0)).unwrap();
        save_sidecar(&directory, &kira, 11.0, &aggregate(&kira, 11.0)).unwrap();
        fs::write(sidecar_path(&directory, &kira), b"{corrupt").unwrap();

        let candidates = load_sidecar_candidates(&directory, &kira, 0.0, 20.0).unwrap();
        assert_eq!(candidates.len(), 1);
        assert_eq!(candidates[0].captured_at, 10.0);
        assert_eq!(candidates[0].schema_version, SIDECAR_SCHEMA_VERSION);

        fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn corrupt_primary_and_backup_are_never_silently_overwritten() {
        let directory = directory();
        let kira = character("kira");
        let primary = sidecar_path(&directory, &kira);
        let backup = backup_path(&directory, &kira);
        fs::create_dir_all(&directory).unwrap();
        fs::write(&primary, b"{bad primary").unwrap();
        fs::write(&backup, b"{bad backup").unwrap();

        assert!(save_sidecar(&directory, &kira, 12.0, &aggregate(&kira, 12.0)).is_err());
        assert_eq!(fs::read(&primary).unwrap(), b"{bad primary");
        assert_eq!(fs::read(&backup).unwrap(), b"{bad backup");

        fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn previous_generation_checkpoint_is_character_scoped() {
        let directory = directory();
        let kira = character("kira");
        let ren = character("ren");

        save_rollback_point(&directory, &kira, 10.0, &aggregate(&kira, 10.0)).unwrap();
        let (captured_at, restored) = load_rollback_point(&directory, &kira, 20.0).unwrap();
        assert_eq!(captured_at, 10.0);
        let restored: Value = serde_json::from_str(&restored).unwrap();
        assert!(aggregate_matches(&restored, &kira, 10.0));
        assert!(load_rollback_point(&directory, &ren, 20.0).is_err());

        fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn legacy_schema_two_sidecar_wrapper_is_readable_without_rewriting_source() {
        let directory = directory();
        let kira = character("kira");
        let legacy_aggregate = json!({
            "schema_version": LEGACY_AGGREGATE_SCHEMA,
            "character_id": kira.as_str(),
            "captured_at": 20.0,
            "snapshot": {},
            "learning_json": "{}"
        });
        let envelope = json!({
            "schema_version": SIDECAR_SCHEMA_VERSION,
            "character_id": kira.as_str(),
            "captured_at": 20.0,
            "aggregate": legacy_aggregate
        });
        let path = sidecar_path(&directory, &kira);
        atomic_write(&path, &encode(&envelope).unwrap()).unwrap();

        let candidates = load_sidecar_candidates(&directory, &kira, 0.0, 30.0).unwrap();
        assert_eq!(candidates.len(), 1);
        assert_eq!(candidates[0].schema_version, SIDECAR_SCHEMA_VERSION);
        assert_eq!(
            candidates[0].value["aggregate"]["schema_version"].as_u64(),
            Some(LEGACY_AGGREGATE_SCHEMA)
        );
        assert_eq!(read_json(&path).unwrap().unwrap(), envelope);

        fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn legacy_schema_one_sidecar_shape_is_recognized_without_rewriting_source() {
        let directory = directory();
        let kira = character("kira");
        let envelope = json!({
            "schema_version": 1,
            "character_id": kira.as_str(),
            "captured_at": 21.0,
            "snapshot": {
                "character_id": kira.as_str(),
                "captured_at": 21.0
            },
            "learning": {
                "schema_version": 1,
                "character_id": kira.as_str()
            }
        });
        let path = legacy_sidecar_path(&directory, &kira);
        atomic_write(&path, &encode(&envelope).unwrap()).unwrap();

        let candidates = load_sidecar_candidates(&directory, &kira, 0.0, 30.0).unwrap();
        assert_eq!(candidates.len(), 1);
        assert_eq!(candidates[0].schema_version, 1);
        assert_eq!(read_json(&path).unwrap().unwrap(), envelope);

        fs::remove_dir_all(directory).unwrap();
    }
}
