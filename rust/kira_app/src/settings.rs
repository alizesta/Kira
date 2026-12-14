//! Rust-owned, schema-driven settings domain (KRP-020).
//!
//! The settings document deliberately keeps the legacy settings.json root shape and v11
//! setting keys. The repository provides optimistic revision checks and atomic replacement;
//! secret values are protected before entering that document. Production composition must
//! supply the generated schema and the single capability authorizer owned by KRP-019.

use base64::Engine as _;
use kira_core::boundary::IntoEnvelope;
use kira_core::CharacterId;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Number, Value};
use std::collections::BTreeMap;
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{SystemTime, UNIX_EPOCH};

pub const CURRENT_SETTINGS_SCHEMA_VERSION: u32 = 12;
pub const MAX_SETTING_KEY_LEN: usize = 256;
pub const MAX_SECRET_LEN: usize = 2560;

/// Validate and normalize a credential exactly once before it enters the vault.
fn normalize_secret(value: &[u8]) -> Result<&[u8], SettingsError> {
    let text = std::str::from_utf8(value).map_err(|_| SettingsError::InvalidValue {
        key: "secret".into(),
        reason: "encoding",
    })?;
    let trimmed = text.trim_matches(|character: char| character.is_ascii_whitespace());
    let without_bom = trimmed.strip_prefix('\u{feff}').unwrap_or(trimmed);
    let normalized = without_bom.trim_matches(|character: char| character.is_ascii_whitespace());
    if normalized.chars().any(char::is_control) {
        return Err(SettingsError::InvalidValue {
            key: "secret".into(),
            reason: "control_character",
        });
    }
    if normalized.len() > MAX_SECRET_LEN {
        return Err(SettingsError::SecretTooLong);
    }
    Ok(normalized.as_bytes())
}

pub const MAX_READ_KEYS: usize = 128;
pub const MAX_SEARCH_RESULTS: usize = 200;
pub const MAX_SEARCH_QUERY_BYTES: usize = 512;

static TEMP_FILE_SEQUENCE: AtomicU64 = AtomicU64::new(1);
const SETTINGS_BACKUP_RETENTION: usize = 10;

const RETIRED_GROQ_MODELS: &[(&str, &str)] = &[
    ("llama-3.3-70b-versatile", "openai/gpt-oss-120b"),
    ("llama-3.1-8b-instant", "openai/gpt-oss-20b"),
];

const RUNTIME_ONLY_KEYS: &[&str] = &[
    "api_registry",
    "ollama_models",
    "model_catalog_refreshed_at",
    "model_tests",
    "route_notes",
    "character_initiative_history",
];

const RETIRED_V0_KEYS: &[&str] = &[
    "web_engine",
    "web_read_pages",
    "voice_fa",
    "voice_en",
    "voice_ja",
    "voice_pitch",
    "voice_style",
    "voice_style_degree",
    "cloud_voice_provider",
    "cloud_voice_id",
    "cloud_voices",
];

const RETIRED_PROFILE_V0_KEYS: &[&str] = &[
    "voice_fa",
    "voice_en",
    "voice_ja",
    "voice_pitch",
    "voice_style",
    "voice_style_degree",
    "cloud_voice_provider",
    "cloud_voice_id",
];

const RETIRED_V5_KEYS: &[&str] = &[
    "appearance_glow_adjusted",
    "appearance_neon_shooter_v1",
];

const UI_ACCESSIBILITY_KEYS: &[&str] = &[
    "ui_high_contrast",
    "ui_reduce_transparency",
    "ui_reduce_motion",
    "ui_font_scale",
];

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SettingScope {
    Global,
    Character,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ApplyMode {
    Live,
    NextUse,
    Restart,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SettingValueType {
    Boolean,
    Integer,
    Number,
    String,
    Array,
    Object,
    Any,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SettingSpec {
    pub key: String,
    #[serde(rename = "type")]
    pub value_type: SettingValueType,
    pub default: Value,
    pub scope: SettingScope,
    #[serde(default, rename = "min")]
    pub minimum: Option<f64>,
    #[serde(default, rename = "max")]
    pub maximum: Option<f64>,
    #[serde(default)]
    pub choices: Vec<Value>,
    #[serde(default)]
    pub label_key: String,
    #[serde(default)]
    pub help_key: String,
    pub group: String,
    #[serde(default)]
    pub requires: Vec<String>,
    pub apply_mode: ApplyMode,
    #[serde(default)]
    pub sensitive: bool,
}

impl SettingSpec {
    fn validate(&self, value: &Value) -> Result<(), SettingsError> {
        if !matches_type(value, self.value_type) {
            return Err(SettingsError::InvalidValue {
                key: self.key.clone(),
                reason: "type",
            });
        }
        if !self.choices.is_empty() && !self.choices.iter().any(|choice| choice == value) {
            return Err(SettingsError::InvalidValue {
                key: self.key.clone(),
                reason: "choice",
            });
        }
        if let Some(number) = value.as_f64() {
            if self.minimum.is_some_and(|minimum| number < minimum) {
                return Err(SettingsError::InvalidValue {
                    key: self.key.clone(),
                    reason: "minimum",
                });
            }
            if self.maximum.is_some_and(|maximum| number > maximum) {
                return Err(SettingsError::InvalidValue {
                    key: self.key.clone(),
                    reason: "maximum",
                });
            }
        }
        Ok(())
    }

    fn public_metadata(&self) -> Value {
        let mut object = Map::new();
        object.insert("key".into(), Value::String(self.key.clone()));
        object.insert(
            "type".into(),
            Value::String(match self.value_type {
                SettingValueType::Boolean => "boolean",
                SettingValueType::Integer => "integer",
                SettingValueType::Number => "number",
                SettingValueType::String => "string",
                SettingValueType::Array => "array",
                SettingValueType::Object => "object",
                SettingValueType::Any => "any",
            }.into()),
        );
        object.insert(
            "default".into(),
            if self.sensitive {
                Value::String(String::new())
            } else {
                self.default.clone()
            },
        );
        object.insert(
            "scope".into(),
            Value::String(match self.scope {
                SettingScope::Global => "global",
                SettingScope::Character => "character",
            }.into()),
        );
        object.insert(
            "min".into(),
            self.minimum.and_then(Number::from_f64).map(Value::Number).unwrap_or(Value::Null),
        );
        object.insert(
            "max".into(),
            self.maximum.and_then(Number::from_f64).map(Value::Number).unwrap_or(Value::Null),
        );
        object.insert("choices".into(), Value::Array(self.choices.clone()));
        object.insert("label_key".into(), Value::String(self.label_key.clone()));
        object.insert("help_key".into(), Value::String(self.help_key.clone()));
        object.insert("group".into(), Value::String(self.group.clone()));
        object.insert(
            "requires".into(),
            Value::Array(self.requires.iter().cloned().map(Value::String).collect()),
        );
        object.insert(
            "apply_mode".into(),
            Value::String(match self.apply_mode {
                ApplyMode::Live => "live",
                ApplyMode::NextUse => "next_use",
                ApplyMode::Restart => "restart",
            }.into()),
        );
        object.insert("sensitive".into(), Value::Bool(self.sensitive));
        Value::Object(object)
    }
}

#[derive(Clone, Debug)]
pub struct SettingsSchema {
    version: u32,
    defaults: Value,
    specs: Vec<SettingSpec>,
    index: BTreeMap<String, usize>,
    groups: Vec<String>,
}

#[derive(Deserialize)]
struct SettingsSchemaFile {
    schema_version: u32,
    defaults: Value,
    specs: Vec<SettingSpec>,
}

impl SettingsSchema {
    pub fn new(
        version: u32,
        defaults: Value,
        specs: Vec<SettingSpec>,
    ) -> Result<Self, SettingsError> {
        if version == 0
            || !defaults.is_object()
            || read_path(&defaults, "settings_version").and_then(Value::as_u64)
                != Some(u64::from(version))
        {
            return Err(SettingsError::InvalidSchema);
        }
        let mut index = BTreeMap::new();
        let mut groups = Vec::new();
        for (position, spec) in specs.iter().enumerate() {
            if !valid_setting_path(&spec.key)
                || spec.group.is_empty()
                || spec.group.len() > 64
                || spec.minimum.is_some_and(|v| !v.is_finite())
                || spec.maximum.is_some_and(|v| !v.is_finite())
                || spec.minimum.zip(spec.maximum).is_some_and(|(lo, hi)| lo > hi)
                || ((spec.minimum.is_some() || spec.maximum.is_some())
                    && spec.default.as_f64().is_none())
                || spec.choices.iter().any(|choice| !matches_type(choice, spec.value_type))
                || (spec.sensitive
                    && (spec.scope != SettingScope::Global
                        || spec.value_type != SettingValueType::String
                        || spec.default.as_str() != Some("")))
                || (is_sensitive_setting_name(&spec.key) && !spec.sensitive)
                || spec.validate(&spec.default).is_err()
            {
                return Err(SettingsError::InvalidSchema);
            }
            match spec.scope {
                SettingScope::Global => {
                    if read_path(&defaults, &spec.key) != Some(&spec.default) {
                        return Err(SettingsError::InvalidSchema);
                    }
                }
                SettingScope::Character => {
                    if !read_path(&defaults, &spec.key).is_some_and(Value::is_object) {
                        return Err(SettingsError::InvalidSchema);
                    }
                }
            }
            if index.insert(spec.key.clone(), position).is_some() {
                return Err(SettingsError::InvalidSchema);
            }
            if !groups.contains(&spec.group) {
                groups.push(spec.group.clone());
            }
        }
        Ok(Self {
            version,
            defaults,
            specs,
            index,
            groups,
        })
    }

    /// Loads the build-generated projection of kira/settings_schema.py and settings_catalog.py.
    /// The generator is developer tooling; the installed application does not execute Python.
    pub fn from_json(input: &str) -> Result<Self, SettingsError> {
        let file: SettingsSchemaFile =
            serde_json::from_str(input).map_err(|_| SettingsError::InvalidSchema)?;
        if file.schema_version != CURRENT_SETTINGS_SCHEMA_VERSION {
            return Err(SettingsError::InvalidSchema);
        }
        Self::new(file.schema_version, file.defaults, file.specs)
    }

    pub fn version(&self) -> u32 {
        self.version
    }

    pub fn resolve(&self, key: &str) -> Option<&SettingSpec> {
        self.index.get(key).and_then(|position| self.specs.get(*position))
    }

    pub fn groups(&self) -> &[String] {
        &self.groups
    }

    pub fn catalog(&self) -> Vec<Value> {
        self.specs.iter().map(SettingSpec::public_metadata).collect()
    }

    pub fn search(&self, query: &str, limit: usize) -> Result<Vec<Value>, SettingsError> {
        if !(1..=MAX_SEARCH_RESULTS).contains(&limit) {
            return Err(SettingsError::InvalidSearchLimit);
        }
        if query.len() > MAX_SEARCH_QUERY_BYTES {
            return Err(SettingsError::InvalidSearchQuery);
        }
        let needle = normalize_search(query);
        if needle.is_empty() {
            return Ok(self.catalog().into_iter().take(limit).collect());
        }
        let mut matches = Vec::new();
        for spec in &self.specs {
            let haystack = normalize_search(&format!(
                "{} {} {} {}",
                spec.key, spec.group, spec.label_key, spec.help_key
            ));
            if haystack.contains(&needle)
                || needle.split_whitespace().all(|part| haystack.contains(part))
            {
                matches.push(spec.public_metadata());
                if matches.len() == limit {
                    break;
                }
            }
        }
        Ok(matches)
    }
}

#[derive(Clone, Debug)]
pub struct SettingsSnapshot {
    pub settings: Value,
    pub revision: u64,
}

pub trait SettingsRepository: Send {
    fn load(&mut self) -> Result<Option<SettingsSnapshot>, SettingsError>;
    /// Must atomically replace the single settings document, and reject a stale revision.
    fn commit(
        &mut self,
        expected_revision: u64,
        settings: &Value,
    ) -> Result<u64, SettingsError>;
    /// Called only after load reports a malformed file. Implementations must preserve its bytes
    /// before making the original path available for a clean schema-default document.
    fn preserve_corrupt(&mut self) -> Result<(), SettingsError>;
}

/// Atomic JSON repository that retains the historical settings.json root shape. Its owner is the
/// single Runtime service; callers must not construct parallel writers for the same path.
fn prune_settings_backups(parent: &Path, prefix: &str) {
    let Ok(entries) = fs::read_dir(parent) else {
        return;
    };
    let mut backups = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        let name = entry.file_name();
        if !name.to_string_lossy().starts_with(prefix) || !entry.file_type().map(|kind| kind.is_file()).unwrap_or(false) {
            continue;
        }
        let modified = entry
            .metadata()
            .and_then(|metadata| metadata.modified())
            .unwrap_or(UNIX_EPOCH);
        backups.push((modified, path));
    }
    backups.sort_by(|left, right| right.0.cmp(&left.0));
    for (_, stale) in backups.into_iter().skip(SETTINGS_BACKUP_RETENTION) {
        // Retention is best-effort after the atomic settings commit. A cleanup
        // failure must not report a failed write after the new settings are live.
        let _ = fs::remove_file(stale);
    }
}

pub struct JsonFileSettingsRepository {
    path: PathBuf,
}

impl JsonFileSettingsRepository {
    pub fn new(path: impl Into<PathBuf>) -> Self {
        Self { path: path.into() }
    }

    fn read_bytes(&self) -> Result<Option<Vec<u8>>, SettingsError> {
        match fs::read(&self.path) {
            Ok(bytes) => Ok(Some(bytes)),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(_) => Err(SettingsError::Persistence),
        }
    }

    fn corrupt_backup_path(&self) -> PathBuf {
        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|duration| duration.as_millis())
            .unwrap_or(0);
        let name = self.path.file_name().and_then(|name| name.to_str()).unwrap_or("settings.json");
        let sequence = TEMP_FILE_SEQUENCE.fetch_add(1, Ordering::Relaxed);
        self.path.with_file_name(format!(
            "{name}.corrupt-{stamp}-{}-{sequence}",
            std::process::id()
        ))
    }
}

impl SettingsRepository for JsonFileSettingsRepository {
    fn load(&mut self) -> Result<Option<SettingsSnapshot>, SettingsError> {
        let Some(bytes) = self.read_bytes()? else {
            return Ok(None);
        };
        let settings: Value =
            serde_json::from_slice(&bytes).map_err(|_| SettingsError::CorruptDocument)?;
        if !settings.is_object() {
            return Err(SettingsError::CorruptDocument);
        }
        Ok(Some(SettingsSnapshot {
            revision: revision_of(&bytes),
            settings,
        }))
    }

    fn commit(
        &mut self,
        expected_revision: u64,
        settings: &Value,
    ) -> Result<u64, SettingsError> {
        if !settings.is_object() {
            return Err(SettingsError::CorruptDocument);
        }
        let current_bytes = self.read_bytes()?;
        let current_revision = current_bytes.as_deref().map(revision_of).unwrap_or(0);
        if current_revision != expected_revision {
            return Err(SettingsError::ConcurrentUpdate);
        }

        let parent = self.path.parent().unwrap_or_else(|| Path::new("."));
        fs::create_dir_all(parent).map_err(|_| SettingsError::Persistence)?;

        if let Some(bytes) = current_bytes.as_deref() {
            let backup = self.path.with_file_name(format!(
                "{}.backup-{current_revision:016x}",
                self.path.file_name().and_then(|name| name.to_str()).unwrap_or("settings.json")
            ));
            if !backup.exists() {
                write_new_synced(&backup, bytes)?;
            }
            let verified = fs::read(&backup).map_err(|_| SettingsError::Persistence)?;
            if verified != bytes {
                return Err(SettingsError::BackupVerification);
            }
        }

        let serialized =
            serde_json::to_vec_pretty(settings).map_err(|_| SettingsError::Serialization)?;
        let sequence = TEMP_FILE_SEQUENCE.fetch_add(1, Ordering::Relaxed);
        let temp = self.path.with_file_name(format!(
            ".{}.{}.{}.tmp",
            self.path.file_name().and_then(|name| name.to_str()).unwrap_or("settings"),
            std::process::id(),
            sequence
        ));
        write_new_synced(&temp, &serialized)?;
        if replace_file_atomically(&temp, &self.path).is_err() {
            let _ = fs::remove_file(&temp);
            return Err(SettingsError::AtomicReplace);
        }
        #[cfg(unix)]
        if let Ok(directory) = fs::File::open(parent) {
            directory.sync_all().map_err(|_| SettingsError::Persistence)?;
        }
        let backup_prefix = format!(
            "{}.backup-",
            self.path.file_name().and_then(|name| name.to_str()).unwrap_or("settings.json")
        );
        prune_settings_backups(parent, &backup_prefix);
        Ok(revision_of(&serialized))
    }

    fn preserve_corrupt(&mut self) -> Result<(), SettingsError> {
        let Some(bytes) = self.read_bytes()? else {
            return Ok(());
        };
        let backup = self.corrupt_backup_path();
        write_new_synced(&backup, &bytes)?;
        let verified = fs::read(&backup).map_err(|_| SettingsError::Persistence)?;
        if verified != bytes {
            return Err(SettingsError::BackupVerification);
        }
        fs::remove_file(&self.path).map_err(|_| SettingsError::Persistence)?;
        Ok(())
    }
}


#[cfg(windows)]
fn replace_file_atomically(source: &Path, destination: &Path) -> std::io::Result<()> {
    use std::os::windows::ffi::OsStrExt;
    const MOVEFILE_REPLACE_EXISTING: u32 = 0x1;
    const MOVEFILE_WRITE_THROUGH: u32 = 0x8;
    let source_wide: Vec<u16> = source.as_os_str().encode_wide().chain(Some(0)).collect();
    let destination_wide: Vec<u16> = destination.as_os_str().encode_wide().chain(Some(0)).collect();
    let result = unsafe {
        MoveFileExW(
            source_wide.as_ptr(),
            destination_wide.as_ptr(),
            MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH,
        )
    };
    if result == 0 {
        Err(std::io::Error::last_os_error())
    } else {
        Ok(())
    }
}

#[cfg(not(windows))]
fn replace_file_atomically(source: &Path, destination: &Path) -> std::io::Result<()> {
    fs::rename(source, destination)
}

fn write_new_synced(path: &Path, bytes: &[u8]) -> Result<(), SettingsError> {
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)
        .map_err(|_| SettingsError::Persistence)?;
    file.write_all(bytes).map_err(|_| SettingsError::Persistence)?;
    file.sync_all().map_err(|_| SettingsError::Persistence)?;
    Ok(())
}

fn revision_of(bytes: &[u8]) -> u64 {
    // A compact concurrency token, not a security digest. File integrity is checked separately.
    let mut hash = 0xcbf29ce484222325u64;
    for byte in bytes {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x100000001b3);
    }
    hash
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SettingsOperation {
    Write,
    Reset,
    WriteSecret,
    Import,
}

/// Delegates sensitive/protected mutation decisions to the one KRP-019 capability authority.
pub trait SettingsAuthorizer: Send + Sync {
    fn authorize(&self, key: &str, operation: SettingsOperation) -> Result<(), SettingsError>;
}

impl<A> SettingsAuthorizer for Arc<Mutex<A>>
where
    A: SettingsAuthorizer,
{
    fn authorize(&self, key: &str, operation: SettingsOperation) -> Result<(), SettingsError> {
        self.lock()
            .map_err(|_| SettingsError::LockPoisoned)?
            .authorize(key, operation)
    }
}

/// OS vault boundary. Secret bytes are provided only inside a provider-owned closure and are
/// never returned by SettingsService or included in events, metadata, exports or error messages.
pub trait SecretStore: Send + Sync {
    fn protect(&self, plaintext: &[u8]) -> Result<String, SettingsError>;
    fn is_configured(&self, protected: &str) -> bool;

    fn with_secret<T>(
        &self,
        protected: &str,
        consume: impl FnOnce(&[u8]) -> T,
    ) -> Result<T, SettingsError>;
}

/// Local (pre-network) state of a stored secret.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SecretState {
    NotConfigured,
    Readable,
    Unreadable,
}

#[derive(Debug)]
pub struct SecretMaterial {
    bytes: Vec<u8>,
}

impl SecretMaterial {
    fn new(bytes: Vec<u8>) -> Self {
        Self { bytes }
    }

    pub fn expose_to_provider(&self) -> &[u8] {
        &self.bytes
    }
}

impl Drop for SecretMaterial {
    fn drop(&mut self) {
        for byte in &mut self.bytes {
            // Prevent the compiler from optimizing the clearing write away.
            unsafe { std::ptr::write_volatile(byte, 0) };
        }
    }
}

/// Windows DPAPI adapter compatible with the existing dpapi:<base64> settings representation.
/// Other platforms fail closed; an insecure plaintext fallback is never used.
#[derive(Clone, Copy, Debug, Default)]
pub struct DpapiSecretStore;

impl SecretStore for DpapiSecretStore {
    fn protect(&self, plaintext: &[u8]) -> Result<String, SettingsError> {
        if plaintext.len() > MAX_SECRET_LEN {
            return Err(SettingsError::SecretTooLong);
        }
        #[cfg(windows)]
        {
            let encrypted = dpapi_protect(plaintext)?;
            let encoded = base64::engine::general_purpose::STANDARD.encode(encrypted);
            Ok(format!("dpapi:{encoded}"))
        }
        #[cfg(not(windows))]
        {
            let _ = plaintext;
            Err(SettingsError::SecretVaultUnavailable)
        }
    }

    fn is_configured(&self, protected: &str) -> bool {
        // Structural validity is insufficient: DPAPI ciphertext may be corrupt
        // or bound to another Windows user. Probe actual readability and wipe
        // the decrypted SecretMaterial immediately after the check.
        self.with_secret(protected, |bytes| !bytes.is_empty())
            .unwrap_or(false)
    }

    fn with_secret<T>(
        &self,
        protected: &str,
        consume: impl FnOnce(&[u8]) -> T,
    ) -> Result<T, SettingsError> {
        let encoded = protected
            .strip_prefix("dpapi:")
            .filter(|value| !value.is_empty() && value.len() <= 8192)
            .ok_or(SettingsError::SecretUnavailable)?;
        let encrypted = base64::engine::general_purpose::STANDARD
            .decode(encoded)
            .map_err(|_| SettingsError::SecretUnavailable)?;
        #[cfg(windows)]
        {
            let material = SecretMaterial::new(dpapi_unprotect(&encrypted)?);
            Ok(consume(material.expose_to_provider()))
        }
        #[cfg(not(windows))]
        {
            let _ = (encrypted, consume);
            Err(SettingsError::SecretVaultUnavailable)
        }
    }
}

#[cfg(windows)]
#[link(name = "Kernel32")]
extern "system" {
    fn MoveFileExW(existing_name: *const u16, new_name: *const u16, flags: u32) -> i32;
}

#[cfg(windows)]
#[repr(C)]
struct DataBlob {
    cb_data: u32,
    pb_data: *mut u8,
}

#[cfg(windows)]
#[link(name = "Crypt32")]
extern "system" {
    fn CryptProtectData(
        data_in: *const DataBlob,
        description: *const u16,
        optional_entropy: *const DataBlob,
        reserved: *mut std::ffi::c_void,
        prompt: *mut std::ffi::c_void,
        flags: u32,
        data_out: *mut DataBlob,
    ) -> i32;
    fn CryptUnprotectData(
        data_in: *const DataBlob,
        description: *mut *mut u16,
        optional_entropy: *const DataBlob,
        reserved: *mut std::ffi::c_void,
        prompt: *mut std::ffi::c_void,
        flags: u32,
        data_out: *mut DataBlob,
    ) -> i32;
}

#[cfg(windows)]
#[link(name = "Kernel32")]
extern "system" {
    fn LocalFree(memory: *mut std::ffi::c_void) -> *mut std::ffi::c_void;
}

#[cfg(windows)]
fn dpapi_protect(plaintext: &[u8]) -> Result<Vec<u8>, SettingsError> {
    let length = u32::try_from(plaintext.len()).map_err(|_| SettingsError::SecretTooLong)?;
    let input = DataBlob {
        cb_data: length,
        pb_data: plaintext.as_ptr() as *mut u8,
    };
    let description: Vec<u16> = "Kira setting secret\0".encode_utf16().collect();
    let mut output = DataBlob {
        cb_data: 0,
        pb_data: std::ptr::null_mut(),
    };
    let succeeded = unsafe {
        CryptProtectData(
            &input,
            description.as_ptr(),
            std::ptr::null(),
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            1,
            &mut output,
        )
    };
    if succeeded == 0 || output.pb_data.is_null() {
        return Err(SettingsError::SecretProtection);
    }
    let bytes = unsafe { std::slice::from_raw_parts(output.pb_data, output.cb_data as usize) }.to_vec();
    unsafe { LocalFree(output.pb_data.cast()) };
    Ok(bytes)
}

#[cfg(windows)]
fn dpapi_unprotect(encrypted: &[u8]) -> Result<Vec<u8>, SettingsError> {
    let length = u32::try_from(encrypted.len()).map_err(|_| SettingsError::SecretUnavailable)?;
    let input = DataBlob {
        cb_data: length,
        pb_data: encrypted.as_ptr() as *mut u8,
    };
    let mut output = DataBlob {
        cb_data: 0,
        pb_data: std::ptr::null_mut(),
    };
    let succeeded = unsafe {
        CryptUnprotectData(
            &input,
            std::ptr::null_mut(),
            std::ptr::null(),
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            1,
            &mut output,
        )
    };
    if succeeded == 0 || output.pb_data.is_null() {
        return Err(SettingsError::SecretUnavailable);
    }
    let bytes = unsafe { std::slice::from_raw_parts(output.pb_data, output.cb_data as usize) }.to_vec();
    unsafe {
        let plaintext = std::slice::from_raw_parts_mut(output.pb_data, output.cb_data as usize);
        for byte in plaintext {
            std::ptr::write_volatile(byte, 0);
        }
        LocalFree(output.pb_data.cast());
    }
    Ok(bytes)
}

pub trait SettingsChangeSink: Send + Sync {
    fn publish(&self, change: SettingsChanged);
}

pub struct SettingsEventSink {
    hub: Arc<crate::events::EventHub<SettingsChanged>>,
}

impl SettingsEventSink {
    pub fn new(hub: Arc<crate::events::EventHub<SettingsChanged>>) -> Self {
        Self { hub }
    }
}

impl SettingsChangeSink for SettingsEventSink {
    fn publish(&self, change: SettingsChanged) {
        self.hub.publish(change);
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SettingsChanged {
    pub key: String,
    pub character_id: Option<String>,
    pub apply_mode: ApplyMode,
    pub revision: u64,
}

/// Registers the single Settings owner with the application Runtime. The authorizer is
/// injected by the capability layer; this adapter deliberately has no permissive default.
pub struct SettingsRuntimeService<A> {
    path: PathBuf,
    authorizer: Arc<Mutex<A>>,
    events: Option<Arc<dyn SettingsChangeSink>>,
    shared: Arc<Mutex<Option<SettingsService<JsonFileSettingsRepository, DpapiSecretStore, Arc<Mutex<A>>>>>>,
}

pub struct SettingsHandle<A> {
    shared: Arc<Mutex<Option<SettingsService<JsonFileSettingsRepository, DpapiSecretStore, Arc<Mutex<A>>>>>>,
}

impl<A> Clone for SettingsHandle<A> {
    fn clone(&self) -> Self {
        Self { shared: Arc::clone(&self.shared) }
    }
}

impl<A> SettingsHandle<A>
where
    A: SettingsAuthorizer,
{
    /// Runs one operation against the sole Settings owner. The handle is unavailable until
    /// Runtime recovery completes and becomes unavailable again after Runtime shutdown.
    pub fn with<T>(
        &self,
        operation: impl FnOnce(
            &mut SettingsService<JsonFileSettingsRepository, DpapiSecretStore, Arc<Mutex<A>>>,
        ) -> Result<T, SettingsError>,
    ) -> Result<T, SettingsError> {
        let mut guard = self.shared.lock().map_err(|_| SettingsError::LockPoisoned)?;
        let service = guard.as_mut().ok_or(SettingsError::NotReady)?;
        operation(service)
    }
}

/// Narrow application-owned read port for consumers that must not receive the mutable
/// Settings service or its persistence/vault adapters.
pub trait SettingsReader: Send + Sync {
    fn get_many(
        &self,
        keys: &[String],
        character_id: Option<&str>,
    ) -> Result<BTreeMap<String, Value>, SettingsError>;
}

impl<A> SettingsReader for SettingsHandle<A>
where
    A: SettingsAuthorizer + 'static,
{
    fn get_many(
        &self,
        keys: &[String],
        character_id: Option<&str>,
    ) -> Result<BTreeMap<String, Value>, SettingsError> {
        self.with(|settings| settings.get_many(keys, character_id))
    }
}

impl<A> SettingsRuntimeService<A>
where
    A: SettingsAuthorizer,
{
    pub fn new(path: impl Into<PathBuf>, authorizer: A) -> Self {
        Self {
            path: path.into(),
            authorizer: Arc::new(Mutex::new(authorizer)),
            events: None,
            shared: Arc::new(Mutex::new(None)),
        }
    }

    pub fn handle(&self) -> SettingsHandle<A> {
        SettingsHandle { shared: Arc::clone(&self.shared) }
    }

    pub fn with_events(mut self, events: Arc<dyn SettingsChangeSink>) -> Self {
        self.events = Some(events);
        self
    }
}

impl<A> crate::Service for SettingsRuntimeService<A>
where
    A: SettingsAuthorizer + 'static,
{
    fn name(&self) -> &'static str { "settings" }

    fn recover(&mut self) -> Result<(), String> {
        if self.shared.lock().map_err(|_| "settings lock is poisoned".to_owned())?.is_some() {
            return Ok(());
        }
        let schema = SettingsSchema::from_json(include_str!("../settings_schema_v12.json"))
        .map_err(|error| error.to_string())?;
        let repository = JsonFileSettingsRepository::new(self.path.clone());
        // Keep the injected authority owned by the Runtime service as well as the recovered
        // Settings service. A failed recovery is retryable because Runtime remains Built.
        let service = SettingsService::open(
            repository,
            DpapiSecretStore,
            Arc::clone(&self.authorizer),
            schema,
            self.events.clone(),
        ).map_err(|error| error.to_string())?;
        let mut guard = self.shared.lock().map_err(|_| "settings lock is poisoned".to_owned())?;
        *guard = Some(service);
        Ok(())
    }

    fn start(&mut self) -> Result<(), String> {
        self.shared.lock().map_err(|_| "settings lock is poisoned".to_owned())?
            .as_ref()
            .map(|_| ())
            .ok_or_else(|| "settings recovery did not initialize its owner".to_owned())
    }

    fn stop(&mut self) {
        if let Ok(mut guard) = self.shared.lock() {
            let _ = guard.take();
        }
    }
}

pub struct SettingsService<R, S, A> {
    repository: R,
    secret_store: S,
    authorizer: A,
    schema: SettingsSchema,
    settings: Value,
    revision: u64,
    warnings: Vec<String>,
    events: Option<Arc<dyn SettingsChangeSink>>,
}

impl<R, S, A> SettingsService<R, S, A>
where
    R: SettingsRepository,
    S: SecretStore,
    A: SettingsAuthorizer,
{
    pub fn open(
        mut repository: R,
        secret_store: S,
        authorizer: A,
        schema: SettingsSchema,
        events: Option<Arc<dyn SettingsChangeSink>>,
    ) -> Result<Self, SettingsError> {
        let mut warnings = Vec::new();
        let loaded = match repository.load() {
            Ok(value) => value,
            Err(SettingsError::CorruptDocument) => {
                repository.preserve_corrupt()?;
                warnings.push("The corrupt settings file was preserved; defaults were restored.".into());
                None
            }
            Err(error) => return Err(error),
        };

        let (mut settings, mut revision, mut changed) = match loaded {
            Some(snapshot) => (snapshot.settings, snapshot.revision, false),
            None => (schema.defaults.clone(), 0, true),
        };
        let source_version = match read_schema_version(&settings) {
            Ok(version) => version,
            Err(SettingsError::CorruptDocument) => {
                repository.preserve_corrupt()?;
                warnings.push("Settings schema metadata was corrupt; the original file was preserved and defaults restored.".into());
                settings = schema.defaults.clone();
                revision = 0;
                changed = true;
                schema.version
            }
            Err(error) => return Err(error),
        };
        if source_version > schema.version {
            return Err(SettingsError::FutureSchema(source_version));
        }
        if source_version < schema.version {
            migrate_settings(&mut settings, source_version, &schema, &mut warnings)?;
            changed = true;
        }

        let defaults_before = settings.clone();
        merge_defaults(&mut settings, &schema.defaults);
        if settings != defaults_before {
            changed = true;
        }
        if protect_legacy_secrets(&mut settings, &schema, &secret_store)? {
            changed = true;
            warnings.push("Legacy plaintext credentials were moved into the OS secret vault.".into());
        }
        if validate_known_settings(&mut settings, &schema, &mut warnings) {
            changed = true;
        }
        set_schema_version(&mut settings, schema.version);
        if changed {
            revision = repository.commit(revision, &settings)?;
        }

        Ok(Self {
            repository,
            secret_store,
            authorizer,
            schema,
            settings,
            revision,
            warnings,
            events,
        })
    }

    pub fn schema_version(&self) -> u32 {
        self.schema.version
    }

    pub fn revision(&self) -> u64 {
        self.revision
    }

    pub fn warnings(&self) -> &[String] {
        &self.warnings
    }

    pub fn catalog(&self) -> Vec<Value> {
        self.schema.catalog()
    }

    pub fn search(&self, query: &str, limit: usize) -> Result<Vec<Value>, SettingsError> {
        self.schema.search(query, limit)
    }

    pub fn get(&self, key: &str, character_id: Option<&str>) -> Result<Value, SettingsError> {
        let spec = self.schema.resolve(key).ok_or_else(|| SettingsError::UnknownKey(key.into()))?;
        if spec.sensitive {
            let stored = read_path(&self.settings, key).and_then(Value::as_str).unwrap_or("");
            return Ok(serde_json::json!({"configured": self.secret_store.is_configured(stored)}));
        }
        if spec.scope == SettingScope::Character {
            let character = validate_character_id(character_id)?;
            let profiles = read_path(&self.settings, key);
            return Ok(profiles
                .and_then(|value| value.get(character.as_str()).cloned())
                .unwrap_or_else(|| spec.default.clone()));
        }
        Ok(read_path(&self.settings, key).cloned().unwrap_or_else(|| spec.default.clone()))
    }

    pub fn get_many(
        &self,
        keys: &[String],
        character_id: Option<&str>,
    ) -> Result<BTreeMap<String, Value>, SettingsError> {
        if keys.len() > MAX_READ_KEYS {
            return Err(SettingsError::TooManyKeys);
        }
        let mut result = BTreeMap::new();
        for key in keys {
            result.insert(key.clone(), self.get(key, character_id)?);
        }
        Ok(result)
    }

    pub fn set(
        &mut self,
        key: &str,
        value: Value,
        character_id: Option<&str>,
    ) -> Result<SettingsWriteResult, SettingsError> {
        let spec = self.schema.resolve(key).ok_or_else(|| SettingsError::UnknownKey(key.into()))?;
        if spec.sensitive {
            return Err(SettingsError::SecretRequiresDedicatedOperation);
        }
        let scope = spec.scope;
        let apply_mode = spec.apply_mode;
        spec.validate(&value)?;
        let character = if scope == SettingScope::Character {
            Some(validate_character_id(character_id)?.to_string())
        } else {
            None
        };
        self.authorizer.authorize(key, SettingsOperation::Write)?;
        let mut next = self.settings.clone();
        if let Some(character) = character.as_deref() {
            write_character_value(&mut next, key, character, value.clone())?;
        } else {
            write_path(&mut next, key, value.clone())?;
        }
        self.persist(next)?;
        self.publish_change(key, character, apply_mode);
        Ok(SettingsWriteResult {
            key: key.into(),
            value,
            scope,
            apply_mode,
            revision: self.revision,
        })
    }

    /// Validates and authorizes a group of ordinary setting writes, persists them in one
    /// revision, then publishes metadata-only events for the keys that actually changed.
    /// No in-memory value or event is changed when validation, authorization or persistence fails.
    pub fn set_many(
        &mut self,
        values: &BTreeMap<String, Value>,
        character_id: Option<&str>,
    ) -> Result<Vec<SettingsWriteResult>, SettingsError> {
        if values.len() > MAX_READ_KEYS {
            return Err(SettingsError::TooManyKeys);
        }

        let mut writes = Vec::with_capacity(values.len());
        for (key, value) in values {
            let spec = self.schema.resolve(key)
                .ok_or_else(|| SettingsError::UnknownKey(key.clone()))?;
            if spec.sensitive {
                return Err(SettingsError::SecretRequiresDedicatedOperation);
            }
            spec.validate(value)?;
            let character = if spec.scope == SettingScope::Character {
                Some(validate_character_id(character_id)?.to_string())
            } else {
                None
            };
            let previous = self.get(key, character.as_deref())?;
            writes.push((
                key.clone(),
                value.clone(),
                spec.scope,
                spec.apply_mode,
                character,
                previous,
            ));
        }

        // Authorize the complete batch before constructing or persisting any mutation.
        for (key, _, _, _, _, _) in &writes {
            self.authorizer.authorize(key, SettingsOperation::Write)?;
        }

        let mut next = self.settings.clone();
        for (key, value, _, _, character, _) in &writes {
            if let Some(character) = character.as_deref() {
                write_character_value(&mut next, key, character, value.clone())?;
            } else {
                write_path(&mut next, key, value.clone())?;
            }
        }

        if next != self.settings {
            self.persist(next)?;
            for (key, value, _, apply_mode, character, previous) in &writes {
                if value != previous {
                    self.publish_change(key, character.clone(), *apply_mode);
                }
            }
        }

        Ok(writes.into_iter().map(|(key, value, scope, apply_mode, _, _)| {
            SettingsWriteResult {
                key,
                value,
                scope,
                apply_mode,
                revision: self.revision,
            }
        }).collect())
    }

    pub fn set_secret(
        &mut self,
        key: &str,
        value: &[u8],
        provider_id: Option<&str>,
    ) -> Result<SecretWriteResult, SettingsError> {
        let value = normalize_secret(value)?;
        let (target, apply_mode) = self.resolve_secret_target(key, provider_id)?;
        let protected = if value.is_empty() {
            String::new()
        } else {
            self.secret_store.protect(value)?
        };
        let configured = self.secret_store.is_configured(&protected);
        if !value.is_empty() && !configured {
            return Err(SettingsError::SecretProtection);
        }
        self.authorizer.authorize(&target, SettingsOperation::WriteSecret)?;
        let mut next = self.settings.clone();
        write_path(&mut next, &target, Value::String(protected))?;
        self.persist(next)?;
        self.publish_change(&target, None, apply_mode);
        Ok(SecretWriteResult {
            key: target,
            configured,
            revision: self.revision,
        })
    }

    /// Re-wraps every configured secret using the active SecretStore protection context.
    /// All values are staged and validated before a single atomic settings commit.
    pub fn reprotect_secrets(&mut self) -> Result<usize, SettingsError> {
        let mut next = self.settings.clone();
        let mut paths = Vec::new();
        reprotect_secrets(&mut next, "", &self.schema, &self.secret_store, &mut paths)?;
        for path in &paths {
            self.authorizer.authorize(path, SettingsOperation::WriteSecret)?;
        }
        if !paths.is_empty() {
            self.persist(next)?;
            for path in &paths {
                let apply_mode = self.schema.resolve(path)
                    .map(|spec| spec.apply_mode)
                    .unwrap_or(ApplyMode::Restart);
                self.publish_change(path, None, apply_mode);
            }
        }
        Ok(paths.len())
    }

    /// Registers a runtime (user-added) provider so its secret can be stored. Idempotent.
    pub fn register_provider(&mut self, provider_id: &str) -> Result<(), SettingsError> {
        if !valid_provider_id(provider_id) {
            return Err(SettingsError::InvalidProvider);
        }
        let path = format!("providers.{provider_id}");
        if read_path(&self.settings, &path).is_some_and(Value::is_object) {
            return Ok(());
        }
        let mut next = self.settings.clone();
        write_path(&mut next, &path, serde_json::json!({}))?;
        self.persist(next)
    }

    /// Retires a custom provider and its encrypted credentials from persistent settings.
    /// Built-in/invalid provider IDs are never accepted.
    pub fn remove_provider(&mut self, provider_id: &str) -> Result<bool, SettingsError> {
        if !valid_provider_id(provider_id) {
            return Err(SettingsError::InvalidProvider);
        }
        let mut next = self.settings.clone();
        let removed = remove_path(&mut next, &format!("providers.{provider_id}"))?;
        if removed {
            self.persist(next)?;
        }
        Ok(removed)
    }

    /// Returns only non-secret legacy routing metadata for Host route migration.
    /// Provider credentials are deliberately excluded from this snapshot.
    pub fn legacy_provider_routing_settings(&self) -> (Value, Value) {
        let providers = read_path(&self.settings, "providers")
            .and_then(Value::as_object)
            .map(|items| {
                let mut safe = Map::new();
                for (id, provider) in items {
                    let Some(source) = provider.as_object() else { continue };
                    let mut metadata = Map::new();
                    for key in ["base_url", "label", "name", "local", "enabled"] {
                        if let Some(value) = source.get(key) {
                            metadata.insert(key.to_owned(), value.clone());
                        }
                    }
                    safe.insert(id.clone(), Value::Object(metadata));
                }
                Value::Object(safe)
            })
            .unwrap_or(Value::Null);
        let routes = read_path(&self.settings, "routes")
            .and_then(Value::as_array)
            .map(|items| {
                Value::Array(items.iter().filter_map(|route| {
                    let source = route.as_object()?;
                    let mut metadata = Map::new();
                    for key in ["id", "provider", "model", "enabled", "timeout", "cooldown"] {
                        if let Some(value) = source.get(key) {
                            metadata.insert(key.to_owned(), value.clone());
                        }
                    }
                    Some(Value::Object(metadata))
                }).collect())
            })
            .unwrap_or(Value::Null);
        (providers, routes)
    }

    /// Provider-only access: for provider drivers in the host; never expose it as an IPC/Tauri command.
    pub fn with_secret_for_provider<T>(
        &self,
        key: &str,
        consume: impl FnOnce(&[u8]) -> T,
    ) -> Result<T, SettingsError> {
        let schema_marks_sensitive = self.schema.resolve(key).is_some_and(|spec| spec.sensitive);
        let registered_custom_provider_secret = key
            .strip_prefix("providers.")
            .and_then(|path| path.strip_suffix(".api_key"))
            .is_some_and(|provider_id| {
                valid_provider_id(provider_id)
                    && read_path(&self.settings, &format!("providers.{provider_id}"))
                        .is_some_and(Value::is_object)
            });
        if !schema_marks_sensitive && !registered_custom_provider_secret {
            return Err(SettingsError::SecretUnavailable);
        }
        let stored = read_path(&self.settings, key)
            .and_then(Value::as_str)
            .ok_or(SettingsError::SecretUnavailable)?;
        self.secret_store.with_secret(stored, consume)
    }

    /// Presence/readability of one stored secret, without exposing it (SEC-001).
    /// Empty or absent = `NotConfigured`; stored but not decryptable here = `Unreadable`.
    pub fn secret_state(&self, key: &str) -> SecretState {
        let stored = read_path(&self.settings, key)
            .and_then(Value::as_str)
            .unwrap_or("");
        if stored.is_empty() {
            return SecretState::NotConfigured;
        }
        match self.secret_store.with_secret(stored, |bytes| !bytes.is_empty()) {
            Ok(true) => SecretState::Readable,
            _ => SecretState::Unreadable,
        }
    }

    pub fn reset(
        &mut self,
        key: Option<&str>,
        group: Option<&str>,
        character_id: Option<&str>,
    ) -> Result<SettingsResetResult, SettingsError> {
        if key.is_some() == group.is_some() {
            return Err(SettingsError::ResetTargetRequired);
        }
        let targets: Vec<&SettingSpec> = if let Some(key) = key {
            vec![self.schema.resolve(key).ok_or_else(|| SettingsError::UnknownKey(key.into()))?]
        } else {
            let group = group.ok_or(SettingsError::ResetTargetRequired)?;
            if !self.schema.groups().iter().any(|known| known == group) {
                return Err(SettingsError::UnknownGroup);
            }
            self.schema.specs.iter().filter(|spec| spec.group == group).collect()
        };
        let mut next = self.settings.clone();
        let mut changed = Vec::new();
        for spec in targets {
            if spec.sensitive {
                continue;
            }
            if spec.scope == SettingScope::Character {
                let character = validate_character_id(character_id)?;
                if remove_character_value(&mut next, &spec.key, character.as_str())? {
                    self.authorizer.authorize(&spec.key, SettingsOperation::Reset)?;
                    changed.push((spec.key.clone(), Some(character.to_string()), spec.apply_mode));
                }
            } else if read_path(&next, &spec.key).is_some_and(|value| value != &spec.default) {
                self.authorizer.authorize(&spec.key, SettingsOperation::Reset)?;
                write_path(&mut next, &spec.key, spec.default.clone())?;
                changed.push((spec.key.clone(), None, spec.apply_mode));
            }
        }
        if !changed.is_empty() {
            self.persist(next)?;
            for (key, character, apply_mode) in &changed {
                self.publish_change(key, character.clone(), *apply_mode);
            }
        }
        Ok(SettingsResetResult {
            key: key.map(str::to_owned),
            group: group.map(str::to_owned),
            reset: changed.into_iter().map(|(key, _, _)| key).collect(),
            revision: self.revision,
        })
    }

    pub fn export(&self) -> Value {
        let mut settings = self.settings.clone();
        redact_export(&mut settings, "", &self.schema);
        let mut object = Map::new();
        object.insert("format".into(), Value::String("kira-settings".into()));
        object.insert("schema_version".into(), Value::from(self.schema.version));
        object.insert("settings".into(), settings);
        Value::Object(object)
    }

    /// Imports a versioned settings export in one repository transaction. Existing secrets
    /// are retained; credentials in imported documents are always discarded.
    pub fn import(&mut self, document: &Value) -> Result<SettingsImportResult, SettingsError> {
        if document.get("format").and_then(Value::as_str) != Some("kira-settings") {
            return Err(SettingsError::InvalidImport);
        }
        let envelope_version = document
            .get("schema_version")
            .and_then(Value::as_u64)
            .and_then(|value| u32::try_from(value).ok())
            .ok_or(SettingsError::InvalidImport)?;
        let mut imported = document
            .get("settings")
            .cloned()
            .filter(|value| value.is_object())
            .ok_or(SettingsError::InvalidImport)?;
        let source_version = read_schema_version(&imported)?;
        if source_version != envelope_version {
            return Err(SettingsError::InvalidImport);
        }
        if source_version > self.schema.version {
            return Err(SettingsError::FutureSchema(source_version));
        }

        let mut warnings = Vec::new();
        migrate_settings(&mut imported, source_version, &self.schema, &mut warnings)?;
        merge_defaults(&mut imported, &self.schema.defaults);
        strip_imported_secrets(&mut imported, "", &self.schema);
        restore_existing_secrets(&self.settings, &mut imported, "", &self.schema)?;
        // Re-merge after restoring secrets because a malformed imported parent object may
        // have been replaced with a safe object while preserving existing credentials.
        merge_defaults(&mut imported, &self.schema.defaults);
        let _ = validate_known_settings(&mut imported, &self.schema, &mut warnings);
        set_schema_version(&mut imported, self.schema.version);

        let mut changed_keys = Vec::new();
        collect_changed_paths(&self.settings, &imported, "", &mut changed_keys);
        for key in &changed_keys {
            self.authorizer.authorize(key, SettingsOperation::Import)?;
        }

        if imported != self.settings {
            self.persist(imported)?;
            for key in &changed_keys {
                let apply_mode = self.schema.resolve(key)
                    .map(|spec| spec.apply_mode)
                    .unwrap_or(ApplyMode::NextUse);
                self.publish_change(key, None, apply_mode);
            }
        }
        Ok(SettingsImportResult {
            imported_keys: changed_keys,
            revision: self.revision,
            warnings,
        })
    }

    fn resolve_secret_target(
        &self,
        key: &str,
        provider_id: Option<&str>,
    ) -> Result<(String, ApplyMode), SettingsError> {
        match key {
            "tavily_api_key" => {
                let spec = self.schema.resolve(key).ok_or_else(|| SettingsError::UnknownKey(key.into()))?;
                if !spec.sensitive {
                    return Err(SettingsError::InvalidSchema);
                }
                Ok((key.into(), spec.apply_mode))
            }
            "provider_api_key" => {
                let provider_id = provider_id.ok_or(SettingsError::ProviderRequired)?;
                if !valid_provider_id(provider_id) {
                    return Err(SettingsError::InvalidProvider);
                }
                let provider_path = format!("providers.{provider_id}");
                if read_path(&self.settings, &provider_path).and_then(Value::as_object).is_none() {
                    return Err(SettingsError::UnknownProvider);
                }
                let target = format!("{provider_path}.api_key");
                let apply_mode = self.schema.resolve(&target)
                    .filter(|spec| spec.sensitive)
                    .map(|spec| spec.apply_mode)
                    .unwrap_or(ApplyMode::NextUse);
                Ok((target, apply_mode))
            }
            _ => Err(SettingsError::UnsupportedSecretSetting),
        }
    }

    fn persist(&mut self, next: Value) -> Result<(), SettingsError> {
        let revision = self.repository.commit(self.revision, &next)?;
        self.settings = next;
        self.revision = revision;
        Ok(())
    }

    fn publish_change(&self, key: &str, character_id: Option<String>, apply_mode: ApplyMode) {
        if let Some(events) = &self.events {
            events.publish(SettingsChanged {
                key: key.into(),
                character_id,
                apply_mode,
                revision: self.revision,
            });
        }
    }
}

#[derive(Clone, Debug)]
pub struct SettingsWriteResult {
    pub key: String,
    pub value: Value,
    pub scope: SettingScope,
    pub apply_mode: ApplyMode,
    pub revision: u64,
}

#[derive(Clone, Debug)]
pub struct SecretWriteResult {
    pub key: String,
    pub configured: bool,
    pub revision: u64,
}

#[derive(Clone, Debug)]
pub struct SettingsResetResult {
    pub key: Option<String>,
    pub group: Option<String>,
    pub reset: Vec<String>,
    pub revision: u64,
}

#[derive(Clone, Debug)]
pub struct SettingsImportResult {
    pub imported_keys: Vec<String>,
    pub revision: u64,
    pub warnings: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SettingsError {
    InvalidSchema,
    InvalidImport,
    NotReady,
    LockPoisoned,
    CorruptDocument,
    FutureSchema(u32),
    UnknownKey(String),
    InvalidValue { key: String, reason: &'static str },
    InvalidCharacter,
    InvalidSearchLimit,
    InvalidSearchQuery,
    TooManyKeys,
    SecretRequiresDedicatedOperation,
    SecretTooLong,
    SecretVaultUnavailable,
    SecretUnavailable,
    SecretProtection,
    UnsupportedSecretSetting,
    ProviderRequired,
    InvalidProvider,
    UnknownProvider,
    ResetTargetRequired,
    UnknownGroup,
    Unauthorized,
    ConcurrentUpdate,
    BackupVerification,
    AtomicReplace,
    Persistence,
    Serialization,
}

impl std::fmt::Display for SettingsError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(match self {
            Self::InvalidSchema => "invalid settings schema",
            Self::InvalidImport => "settings import document is invalid",
            Self::NotReady => "settings service is not ready",
            Self::LockPoisoned => "settings service lock is unavailable",
            Self::CorruptDocument => "settings document is corrupt",
            Self::FutureSchema(_) => "settings schema is newer than this application",
            Self::UnknownKey(_) => "unknown setting",
            Self::InvalidValue { .. } => "setting value is invalid",
            Self::InvalidCharacter => "character scope is invalid",
            Self::InvalidSearchLimit => "settings search limit is invalid",
            Self::InvalidSearchQuery => "settings search query is too long",
            Self::TooManyKeys => "too many settings requested",
            Self::SecretRequiresDedicatedOperation => "secret must use the dedicated secret operation",
            Self::SecretTooLong => "secret exceeds the allowed size",
            Self::SecretVaultUnavailable => "secure secret storage is unavailable",
            Self::SecretUnavailable => "secret is unavailable",
            Self::SecretProtection => "secret protection failed",
            Self::UnsupportedSecretSetting => "secret setting is not supported",
            Self::ProviderRequired => "provider identity is required",
            Self::InvalidProvider => "provider identity is invalid",
            Self::UnknownProvider => "provider is not registered",
            Self::ResetTargetRequired => "one settings reset target is required",
            Self::UnknownGroup => "settings group is unknown",
            Self::Unauthorized => "settings mutation is not authorized",
            Self::ConcurrentUpdate => "settings changed concurrently",
            Self::BackupVerification => "settings backup verification failed",
            Self::AtomicReplace => "settings atomic replacement failed",
            Self::Persistence => "settings persistence failed",
            Self::Serialization => "settings serialization failed",
        })
    }
}

impl std::error::Error for SettingsError {}

impl IntoEnvelope for SettingsError {
    fn code(&self) -> &'static str {
        match self {
            Self::UnknownKey(_) => "settings.unknown_key",
            Self::InvalidValue { .. } | Self::InvalidCharacter | Self::InvalidSearchLimit
            | Self::InvalidSearchQuery | Self::TooManyKeys | Self::InvalidProvider | Self::ProviderRequired
            | Self::UnsupportedSecretSetting | Self::SecretTooLong | Self::ResetTargetRequired | Self::UnknownGroup => "settings.invalid",
            Self::Unauthorized | Self::SecretRequiresDedicatedOperation => "settings.denied",
            Self::FutureSchema(_) => "settings.future_schema",
            Self::SecretVaultUnavailable | Self::SecretUnavailable | Self::SecretProtection => "settings.secret_unavailable",
            Self::ConcurrentUpdate => "settings.conflict",
            Self::InvalidSchema | Self::CorruptDocument => "settings.schema",
            Self::InvalidImport => "settings.invalid",
            Self::NotReady => "app.not_ready",
            Self::LockPoisoned => "internal_error",
            _ => "settings.persistence",
        }
    }

    fn safe_message(&self) -> &'static str {
        match self {
            Self::UnknownKey(_) => "The requested setting is not available.",
            Self::InvalidValue { .. } | Self::InvalidCharacter | Self::InvalidSearchLimit
            | Self::InvalidSearchQuery | Self::TooManyKeys | Self::InvalidProvider | Self::ProviderRequired
            | Self::UnsupportedSecretSetting | Self::SecretTooLong | Self::ResetTargetRequired | Self::UnknownGroup => "The settings request is invalid.",
            Self::Unauthorized | Self::SecretRequiresDedicatedOperation => "The settings change is not authorized.",
            Self::FutureSchema(_) => "Settings were created by a newer application version.",
            Self::SecretVaultUnavailable | Self::SecretUnavailable | Self::SecretProtection => "Secure credential storage is unavailable.",
            Self::ConcurrentUpdate => "Settings changed in another operation; reload before retrying.",
            Self::InvalidSchema | Self::CorruptDocument => "Settings could not be loaded safely.",
            Self::InvalidImport => "The settings import file is invalid.",
            Self::NotReady => "Settings are not ready yet.",
            Self::LockPoisoned => "Settings are temporarily unavailable.",
            _ => "Settings could not be saved safely.",
        }
    }
}

fn valid_provider_id(provider_id: &str) -> bool {
    !provider_id.is_empty()
        && provider_id.len() <= 128
        && provider_id.trim() == provider_id
        && provider_id
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-'))
}

fn valid_setting_path(key: &str) -> bool {
    !key.is_empty()
        && key.len() <= MAX_SETTING_KEY_LEN
        && key.split('.').all(|part| {
            !part.is_empty()
                && part.bytes().all(|byte| {
                    byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-')
                })
        })
}

fn matches_type(value: &Value, value_type: SettingValueType) -> bool {
    match value_type {
        SettingValueType::Boolean => value.is_boolean(),
        SettingValueType::Integer => value.as_i64().is_some() || value.as_u64().is_some(),
        SettingValueType::Number => value.as_f64().is_some_and(|number| number.is_finite()),
        SettingValueType::String => value.is_string(),
        SettingValueType::Array => value.is_array(),
        SettingValueType::Object => value.is_object(),
        SettingValueType::Any => true,
    }
}

fn normalize_search(value: &str) -> String {
    value
        .to_ascii_lowercase()
        .replace('_', " ")
        .replace('.', " ")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

fn validate_character_id(value: Option<&str>) -> Result<CharacterId, SettingsError> {
    let value = value.ok_or(SettingsError::InvalidCharacter)?;
    if value.trim() != value {
        return Err(SettingsError::InvalidCharacter);
    }
    CharacterId::new(value.to_owned()).map_err(|_| SettingsError::InvalidCharacter)
}

fn read_schema_version(settings: &Value) -> Result<u32, SettingsError> {
    let raw = settings.get("settings_version");
    let version = match raw {
        None => return Ok(0),
        Some(Value::Bool(_)) | Some(Value::Null) => return Err(SettingsError::CorruptDocument),
        Some(Value::String(value)) => value.parse::<u32>().ok(),
        Some(Value::Number(number)) => number
            .as_u64()
            .and_then(|value| u32::try_from(value).ok())
            .or_else(|| number.as_f64().filter(|value| value.is_finite() && *value >= 0.0 && value.fract() == 0.0 && *value <= u32::MAX as f64).map(|value| value as u32)),
        _ => None,
    };
    version.ok_or(SettingsError::CorruptDocument)
}

fn set_schema_version(settings: &mut Value, version: u32) {
    if let Some(object) = settings.as_object_mut() {
        object.insert("settings_version".into(), Value::from(version));
    }
}

fn merge_defaults(target: &mut Value, defaults: &Value) {
    let (Some(target_map), Some(default_map)) = (target.as_object_mut(), defaults.as_object()) else {
        return;
    };
    for (key, default_value) in default_map {
        match target_map.get_mut(key) {
            Some(existing) if existing.is_object() && default_value.is_object() => {
                merge_defaults(existing, default_value);
            }
            Some(existing) if default_value.is_object() => {
                // A malformed parent blocks every nested schema path. Replace only that
                // subtree with its canonical object defaults; keep unrelated sibling keys.
                *existing = default_value.clone();
            }
            Some(_) => {}
            None => {
                target_map.insert(key.clone(), default_value.clone());
            }
        }
    }
}

fn read_path<'a>(root: &'a Value, path: &str) -> Option<&'a Value> {
    let mut value = root;
    for part in path.split('.') {
        value = value.get(part)?;
    }
    Some(value)
}

fn write_path(root: &mut Value, path: &str, value: Value) -> Result<(), SettingsError> {
    let parts: Vec<&str> = path.split('.').collect();
    if parts.is_empty() || parts.iter().any(|part| part.is_empty()) {
        return Err(SettingsError::InvalidSchema);
    }
    let mut current = root.as_object_mut().ok_or(SettingsError::InvalidSchema)?;
    for part in &parts[..parts.len() - 1] {
        let child = current.entry((*part).to_owned()).or_insert_with(|| Value::Object(Map::new()));
        if !child.is_object() {
            return Err(SettingsError::InvalidValue {
                key: path.into(),
                reason: "path",
            });
        }
        current = child.as_object_mut().ok_or(SettingsError::InvalidSchema)?;
    }
    current.insert(parts[parts.len() - 1].to_owned(), value);
    Ok(())
}

fn write_character_value(
    settings: &mut Value,
    key: &str,
    character: &str,
    value: Value,
) -> Result<(), SettingsError> {
    let profiles = read_path(settings, key).cloned().unwrap_or_else(|| Value::Object(Map::new()));
    if !profiles.is_object() {
        return Err(SettingsError::InvalidValue {
            key: key.into(),
            reason: "scope",
        });
    }
    let mut profiles = profiles;
    profiles
        .as_object_mut()
        .ok_or(SettingsError::InvalidSchema)?
        .insert(character.into(), value);
    write_path(settings, key, profiles)
}

fn remove_path(root: &mut Value, path: &str) -> Result<bool, SettingsError> {
    let parts: Vec<&str> = path.split('.').collect();
    if parts.is_empty() || parts.iter().any(|part| part.is_empty()) {
        return Err(SettingsError::InvalidSchema);
    }
    let mut current = root.as_object_mut().ok_or(SettingsError::InvalidSchema)?;
    for part in &parts[..parts.len() - 1] {
        let Some(child) = current.get_mut(*part) else { return Ok(false) };
        let Some(object) = child.as_object_mut() else {
            return Err(SettingsError::InvalidValue { key: path.into(), reason: "path" });
        };
        current = object;
    }
    Ok(current.remove(parts[parts.len() - 1]).is_some())
}

fn remove_character_value(
    settings: &mut Value,
    key: &str,
    character: &str,
) -> Result<bool, SettingsError> {
    let Some(profiles) = read_path(settings, key).cloned() else {
        return Ok(false);
    };
    let Some(mut profiles) = profiles.as_object().cloned() else {
        return Err(SettingsError::InvalidValue {
            key: key.into(),
            reason: "scope",
        });
    };
    let removed = profiles.remove(character).is_some();
    if removed {
        write_path(settings, key, Value::Object(profiles))?;
    }
    Ok(removed)
}

fn is_sensitive_setting_name(key: &str) -> bool {
    key.split('.').any(|part| {
        let part = part.to_ascii_lowercase();
        matches!(
            part.as_str(),
            "api_key" | "apikey" | "secret" | "client_secret" | "password" | "passwd"
                | "access_token" | "refresh_token" | "credential" | "credentials" | "private_key"
        ) || part.ends_with("_api_key")
            || part.ends_with("_token")
            || part.ends_with("_secret")
            || part.ends_with("_password")
    })
}

fn protect_legacy_secrets<S: SecretStore>(
    settings: &mut Value,
    schema: &SettingsSchema,
    secret_store: &S,
) -> Result<bool, SettingsError> {
    fn visit<S: SecretStore>(
        value: &mut Value,
        prefix: &str,
        schema: &SettingsSchema,
        secret_store: &S,
        changed: &mut bool,
    ) -> Result<(), SettingsError> {
        match value {
            Value::Object(object) => {
                let keys: Vec<String> = object.keys().cloned().collect();
                for key in keys {
                    let path = if prefix.is_empty() {
                        key.clone()
                    } else {
                        format!("{prefix}.{key}")
                    };
                    // Always descend through containers. Sensitivity is evaluated against
                    // the complete dotted path at string leaves, so a parent such as
                    // "credentials" cannot hide plaintext descendants from migration.
                    if let Some(child) = object.get_mut(&key) {
                        visit(child, &path, schema, secret_store, changed)?;
                    }
                }
            }
            Value::Array(items) => {
                for item in items {
                    visit(item, prefix, schema, secret_store, changed)?;
                }
            }
            Value::String(current) => {
                let sensitive = is_sensitive_setting_name(prefix)
                    || schema.resolve(prefix).is_some_and(|spec| spec.sensitive);
                if sensitive {
                    if current.starts_with("dpapi:") && !secret_store.is_configured(current) {
                        // Never reinterpret a malformed legacy ciphertext as plaintext.
                        return Err(SettingsError::SecretUnavailable);
                    }
                    if !current.is_empty() && !secret_store.is_configured(current) {
                        let protected = secret_store.protect(current.as_bytes())?;
                        if !secret_store.is_configured(&protected) {
                            return Err(SettingsError::SecretProtection);
                        }
                        *current = protected;
                        *changed = true;
                    }
                }
            }
            _ => {}
        }
        Ok(())
    }

    let mut changed = false;
    visit(settings, "", schema, secret_store, &mut changed)?;
    Ok(changed)
}

/// Re-protect every configured secret with the currently active OS vault context.
/// The walk is staged in memory and committed once, so a failed decrypt/protect never
/// leaves a partially rotated settings document.
fn reprotect_secrets<S: SecretStore>(
    settings: &mut Value,
    prefix: &str,
    schema: &SettingsSchema,
    secret_store: &S,
    changed_paths: &mut Vec<String>,
) -> Result<(), SettingsError> {
    match settings {
        Value::Object(object) => {
            let keys: Vec<String> = object.keys().cloned().collect();
            for key in keys {
                let path = if prefix.is_empty() { key.clone() } else { format!("{prefix}.{key}") };
                if let Some(value) = object.get_mut(&key) {
                    reprotect_secrets(value, &path, schema, secret_store, changed_paths)?;
                }
            }
        }
        Value::Array(items) => {
            for item in items {
                reprotect_secrets(item, prefix, schema, secret_store, changed_paths)?;
            }
        }
        Value::String(stored) => {
            let sensitive = is_sensitive_setting_name(prefix)
                || schema.resolve(prefix).is_some_and(|spec| spec.sensitive);
            if !sensitive || stored.is_empty() {
                return Ok(());
            }
            if !secret_store.is_configured(stored) {
                return Err(SettingsError::SecretUnavailable);
            }
            let replacement = secret_store.with_secret(stored, |plaintext| {
                secret_store.protect(plaintext)
            })??;
            if !secret_store.is_configured(&replacement) {
                return Err(SettingsError::SecretProtection);
            }
            if *stored != replacement {
                *stored = replacement;
                changed_paths.push(prefix.to_owned());
            } else {
                // Count configured secrets even when the vault adapter emits deterministic
                // ciphertext (useful for providers whose protection format is versioned).
                changed_paths.push(prefix.to_owned());
            }
        }
        _ => {}
    }
    Ok(())
}

fn validate_known_settings(
    settings: &mut Value,
    schema: &SettingsSchema,
    warnings: &mut Vec<String>,
) -> bool {
    let mut repaired = false;
    for spec in &schema.specs {
        if spec.scope == SettingScope::Character {
            let Some(profiles) = read_path(settings, &spec.key).cloned() else {
                continue;
            };
            let Some(profiles) = profiles.as_object() else {
                let _ = write_path(settings, &spec.key, Value::Object(Map::new()));
                warnings.push(format!("Invalid character setting container repaired: {}", spec.key));
                repaired = true;
                continue;
            };
            let mut next_profiles = profiles.clone();
            let mut profiles_repaired = false;
            for (character, value) in profiles {
                if CharacterId::new(character.clone()).is_err() {
                    // Preserve unknown/legacy profile identifiers rather than deleting user data.
                    warnings.push(format!("Unrecognized character setting scope preserved: {}", spec.key));
                    continue;
                }
                if spec.validate(value).is_err() {
                    next_profiles.remove(character);
                    warnings.push(format!("Invalid character setting repaired: {}", spec.key));
                    profiles_repaired = true;
                }
            }
            if profiles_repaired {
                let _ = write_path(settings, &spec.key, Value::Object(next_profiles));
                repaired = true;
            }
            continue;
        }
        if let Some(value) = read_path(settings, &spec.key).cloned() {
            if spec.validate(&value).is_err() {
                let _ = write_path(settings, &spec.key, spec.default.clone());
                warnings.push(format!("Invalid setting repaired: {}", spec.key));
                repaired = true;
            }
        }
    }
    repaired
}

fn migrate_settings(
    settings: &mut Value,
    source_version: u32,
    schema: &SettingsSchema,
    warnings: &mut Vec<String>,
) -> Result<(), SettingsError> {
    if source_version > schema.version {
        return Err(SettingsError::FutureSchema(source_version));
    }
    for version in source_version..schema.version {
        match version {
            0 => migrate_v0_to_v1(settings),
            1 => migrate_v1_to_v2(settings, warnings),
            2 => migrate_v2_to_v3(settings, warnings),
            3 => migrate_v3_to_v4(settings),
            4 => remove_keys(settings, &["voice_engine_migrated"]),
            5 => remove_keys(settings, RETIRED_V5_KEYS),
            6 => migrate_v6_to_v7(settings, warnings),
            7 => migrate_v7_to_v8(settings, schema, warnings),
            8 => migrate_v8_to_v9(settings, schema),
            9 => migrate_v9_to_v10(settings, schema),
            10 => write_path(settings, "ui_engine", Value::String("web".into()))?,
            11 => migrate_v11_to_v12(settings),
            _ => return Err(SettingsError::InvalidSchema),
        }
        set_schema_version(settings, version + 1);
    }
    Ok(())
}

fn migrate_v0_to_v1(settings: &mut Value) {
    remove_keys(settings, RETIRED_V0_KEYS);
    if let Some(profiles) = settings.get_mut("character_voice").and_then(Value::as_object_mut) {
        for profile in profiles.values_mut() {
            remove_keys(profile, RETIRED_PROFILE_V0_KEYS);
        }
    }
}

fn migrate_v1_to_v2(settings: &mut Value, warnings: &mut Vec<String>) {
    let retired_model = settings
        .get("providers")
        .and_then(|value| value.get("groq"))
        .and_then(|value| value.get("model"))
        .and_then(Value::as_str)
        .and_then(|model| {
            RETIRED_GROQ_MODELS
                .iter()
                .find(|(old, _)| *old == model)
                .map(|(old, new)| ((*old).to_owned(), (*new).to_owned()))
        });
    let Some((old, new)) = retired_model else {
        return;
    };

    let groq_roles: Vec<String> = settings
        .get("role_provider_allowlist")
        .and_then(Value::as_object)
        .map(|allowlists| {
            allowlists
                .iter()
                .filter_map(|(role, providers)| {
                    providers
                        .as_array()
                        .filter(|items| items.iter().any(|item| item.as_str() == Some("groq")))
                        .map(|_| role.clone())
                })
                .collect()
        })
        .unwrap_or_default();

    if let Some(model) = settings
        .get_mut("providers")
        .and_then(|value| value.get_mut("groq"))
        .and_then(Value::as_object_mut)
        .and_then(|provider| provider.get_mut("model"))
    {
        *model = Value::String(new.clone());
    }
    if let Some(routes) = settings.get_mut("routes").and_then(Value::as_array_mut) {
        for route in routes {
            let groq_route = route.get("provider").and_then(Value::as_str) == Some("groq");
            if groq_route && route.get("model").and_then(Value::as_str) == Some(old.as_str()) {
                if let Some(route) = route.as_object_mut() {
                    route.insert("model".into(), Value::String(new.clone()));
                }
            }
        }
    }
    if let Some(models) = settings.get_mut("role_route_models").and_then(Value::as_object_mut) {
        for (role, values) in models {
            if groq_roles.iter().any(|allowed| allowed == role) {
                if let Some(items) = values.as_array_mut() {
                    for item in items {
                        if item.as_str() == Some(old.as_str()) {
                            *item = Value::String(new.clone());
                        }
                    }
                }
            }
        }
    }
    warnings.push(format!("Retired provider model reference migrated: {old}"));
}

fn migrate_v2_to_v3(settings: &mut Value, warnings: &mut Vec<String>) {
    let ollama_disabled = settings
        .get("providers")
        .and_then(|value| value.get("ollama"))
        .and_then(|value| value.get("enabled"))
        .and_then(Value::as_bool) == Some(false);
    if !ollama_disabled {
        return;
    }
    let mut changed = 0usize;
    if let Some(routes) = settings.get_mut("routes").and_then(Value::as_array_mut) {
        for route in routes {
            let is_ollama = route.get("provider").and_then(Value::as_str) == Some("ollama");
            let enabled = route.get("enabled").and_then(Value::as_bool).unwrap_or(true);
            if is_ollama && enabled {
                if let Some(route) = route.as_object_mut() {
                    route.insert("enabled".into(), Value::Bool(false));
                    changed += 1;
                }
            }
        }
    }
    if changed > 0 {
        warnings.push(format!("Disabled {changed} Ollama routes because the provider is disabled."));
    }
}

fn migrate_v3_to_v4(settings: &mut Value) {
    remove_keys(settings, &["api_registry", "ollama_models", "model_catalog_refreshed_at", "model_tests"]);
}

fn migrate_v6_to_v7(settings: &mut Value, warnings: &mut Vec<String>) {
    let had_notes = settings
        .as_object_mut()
        .and_then(|object| object.remove("route_notes"))
        .is_some_and(|value| !value.is_null());
    if had_notes {
        warnings.push("Temporary route-health notes were removed from persistent settings.".into());
    }
}

fn migrate_v7_to_v8(
    settings: &mut Value,
    schema: &SettingsSchema,
    warnings: &mut Vec<String>,
) {
    if settings.get("network_policy").and_then(Value::as_str) != Some("local_only") {
        return;
    }
    let allowlists = settings.get("role_provider_allowlist").and_then(Value::as_object);
    let surface = allowlists.and_then(|map| map.get("surface"));
    let should_migrate = match surface {
        Some(Value::Array(values)) => values.len() == 1 && values[0].as_str() == Some("ollama"),
        Some(Value::Null) | None => true,
        Some(_) => false,
    };
    if !should_migrate {
        return;
    }
    let _ = write_path(settings, "network_policy", Value::String("cloud_permitted".into()));
    if let Some(default_surface) = read_path(&schema.defaults, "role_provider_allowlist.surface").cloned() {
        let _ = write_path(settings, "role_provider_allowlist.surface", default_surface);
    }
    warnings.push("Untouched factory network policy migrated to cloud_permitted.".into());
}

fn migrate_v8_to_v9(settings: &mut Value, schema: &SettingsSchema) {
    let default = read_path(&schema.defaults, "news_health_region")
        .cloned()
        .unwrap_or_else(|| Value::Object(Map::new()));
    let current = settings.get("news_health_region").cloned();
    let merged = match current {
        Some(Value::Object(mut object)) => {
            if let Some(default_object) = default.as_object() {
                for (key, value) in default_object {
                    object.entry(key.clone()).or_insert_with(|| value.clone());
                }
            }
            Value::Object(object)
        }
        _ => default,
    };
    let _ = write_path(settings, "news_health_region", merged);
}

/// OWN-006: the Voice profile bucket has one key, `character_voice`. A legacy
/// `character_tts_profiles` object is merged in (existing `character_voice` fields win), then retired.
fn migrate_v11_to_v12(settings: &mut Value) {
    let Some(object) = settings.as_object_mut() else {
        return;
    };
    let Some(legacy) = object.remove("character_tts_profiles") else {
        return;
    };
    let Some(legacy) = legacy.as_object() else {
        return;
    };
    let target = object
        .entry("character_voice")
        .or_insert_with(|| Value::Object(Map::new()));
    let Some(target) = target.as_object_mut() else {
        return;
    };
    for (character, profile) in legacy {
        match (target.get_mut(character), profile.as_object()) {
            (None, _) => {
                target.insert(character.clone(), profile.clone());
            }
            (Some(Value::Object(existing)), Some(old)) => {
                for (field, value) in old {
                    existing.entry(field.clone()).or_insert_with(|| value.clone());
                }
            }
            _ => {}
        }
    }
}

fn migrate_v9_to_v10(settings: &mut Value, schema: &SettingsSchema) {
    for key in UI_ACCESSIBILITY_KEYS {
        if read_path(settings, key).is_none() {
            if let Some(default) = read_path(&schema.defaults, key).cloned() {
                let _ = write_path(settings, key, default);
            }
        }
    }
}

fn remove_keys(target: &mut Value, keys: &[&str]) {
    if let Some(object) = target.as_object_mut() {
        for key in keys {
            object.remove(*key);
        }
    }
}

fn collect_changed_paths(
    current: &Value,
    imported: &Value,
    prefix: &str,
    changed: &mut Vec<String>,
) {
    if current == imported {
        return;
    }
    if let (Value::Object(current), Value::Object(imported)) = (current, imported) {
        let keys: std::collections::BTreeSet<String> =
            current.keys().chain(imported.keys()).cloned().collect();
        for key in keys {
            let path = if prefix.is_empty() { key.clone() } else { format!("{prefix}.{key}") };
            match (current.get(&key), imported.get(&key)) {
                (Some(left), Some(right)) => collect_changed_paths(left, right, &path, changed),
                _ => changed.push(path),
            }
        }
    } else {
        changed.push(prefix.to_owned());
    }
}

fn strip_imported_secrets(settings: &mut Value, prefix: &str, schema: &SettingsSchema) {
    if let Value::Object(object) = settings {
        let keys: Vec<String> = object.keys().cloned().collect();
        for key in keys {
            let path = if prefix.is_empty() { key.clone() } else { format!("{prefix}.{key}") };
            let runtime_only = RUNTIME_ONLY_KEYS.iter().any(|runtime| *runtime == key);
            let sensitive = is_sensitive_setting_name(&key)
                || schema.resolve(&path).is_some_and(|spec| spec.sensitive);
            if runtime_only || sensitive {
                object.remove(&key);
            } else if let Some(value) = object.get_mut(&key) {
                strip_imported_secrets(value, &path, schema);
            }
        }
    } else if let Value::Array(items) = settings {
        for item in items {
            strip_imported_secrets(item, prefix, schema);
        }
    }
}

fn contains_sensitive_data(value: &Value, prefix: &str, schema: &SettingsSchema) -> bool {
    match value {
        Value::Object(object) => object.iter().any(|(key, child)| {
            let path = if prefix.is_empty() { key.clone() } else { format!("{prefix}.{key}") };
            is_sensitive_setting_name(key)
                || schema.resolve(&path).is_some_and(|spec| spec.sensitive)
                || contains_sensitive_data(child, &path, schema)
        }),
        Value::Array(items) => items
            .iter()
            .any(|item| contains_sensitive_data(item, prefix, schema)),
        _ => false,
    }
}

fn unique_array_identities<'a>(
    items: &'a [Value],
    identity_key: &str,
) -> Option<BTreeMap<String, &'a Value>> {
    let mut identities = BTreeMap::new();
    for item in items {
        let identity = item
            .as_object()
            .and_then(|object| object.get(identity_key))
            .and_then(Value::as_str)?;
        if identity.is_empty() || identity.trim() != identity {
            return None;
        }
        if identities.insert(identity.to_owned(), item).is_some() {
            return None;
        }
    }
    Some(identities)
}

fn restore_existing_secrets(
    current: &Value,
    imported: &mut Value,
    prefix: &str,
    schema: &SettingsSchema,
) -> Result<(), SettingsError> {
    match (current, imported) {
        (Value::Object(current), Value::Object(imported)) => {
            for (key, current_value) in current {
                let path = if prefix.is_empty() { key.clone() } else { format!("{prefix}.{key}") };
                let sensitive = is_sensitive_setting_name(key)
                    || schema.resolve(&path).is_some_and(|spec| spec.sensitive);
                if sensitive {
                    imported.insert(key.clone(), current_value.clone());
                } else if current_value.is_object() {
                    let imported_value = imported.entry(key.clone())
                        .or_insert_with(|| Value::Object(Map::new()));
                    if !imported_value.is_object() {
                        *imported_value = Value::Object(Map::new());
                    }
                    restore_existing_secrets(current_value, imported_value, &path, schema)?;
                } else if let Some(imported_value) = imported.get_mut(key) {
                    restore_existing_secrets(current_value, imported_value, &path, schema)?;
                } else if contains_sensitive_data(current_value, &path, schema) {
                    // Do not silently discard credentials nested below an omitted container.
                    return Err(SettingsError::InvalidImport);
                }
            }
        }
        (Value::Array(current), Value::Array(imported)) => {
            let contains_secrets = current
                .iter()
                .any(|item| contains_sensitive_data(item, prefix, schema));
            if contains_secrets && !current.is_empty() && !imported.is_empty() {
                // Array position is not identity: imports may reorder entries. Restore secrets
                // only through a unique, stable record ID; never attach one record's key to
                // another record merely because both occupy the same index.
                let identity_keys = ["id", "provider_id", "server_id", "uuid"];
                let (identity_key, current_by_id) = identity_keys
                    .iter()
                    .find_map(|identity_key| {
                        let current_ids = unique_array_identities(current, identity_key)?;
                        let imported_ids = unique_array_identities(imported, identity_key)?;
                        (!imported_ids.is_empty()).then_some((*identity_key, current_ids))
                    })
                    .ok_or(SettingsError::InvalidImport)?;

                for imported_item in imported.iter_mut() {
                    let identity = imported_item
                        .get(identity_key)
                        .and_then(Value::as_str)
                        .filter(|value| !value.is_empty() && value.trim() == *value);
                    if let Some(existing) = identity.and_then(|id| current_by_id.get(id)) {
                        restore_existing_secrets(existing, imported_item, prefix, schema)?;
                    }
                }
            }
        }
        _ if contains_sensitive_data(current, prefix, schema) => {
            // A type change around secret-bearing data is ambiguous. Refuse it rather than
            // silently dropping credentials or restoring them into a different structure.
            return Err(SettingsError::InvalidImport);
        }
        _ => {}
    }
    Ok(())
}

fn redact_export(settings: &mut Value, prefix: &str, schema: &SettingsSchema) {
    match settings {
        Value::Object(object) => {
            let keys: Vec<String> = object.keys().cloned().collect();
            for key in keys {
                let path = if prefix.is_empty() { key.clone() } else { format!("{prefix}.{key}") };
                let sensitive_name = is_sensitive_setting_name(&key);
                let runtime_only = RUNTIME_ONLY_KEYS.iter().any(|runtime| *runtime == key);
                let sensitive_spec = schema.resolve(&path).is_some_and(|spec| spec.sensitive);
                if sensitive_name || runtime_only || sensitive_spec {
                    object.remove(&key);
                } else if let Some(value) = object.get_mut(&key) {
                    redact_export(value, &path, schema);
                }
            }
        }
        Value::Array(items) => {
            for item in items {
                redact_export(item, prefix, schema);
            }
        }
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Default)]
    struct MemoryRepository {
        settings: Option<Value>,
        revision: u64,
        fail_commits: Option<Arc<std::sync::atomic::AtomicBool>>,
    }

    impl SettingsRepository for MemoryRepository {
        fn load(&mut self) -> Result<Option<SettingsSnapshot>, SettingsError> {
            Ok(self.settings.clone().map(|settings| SettingsSnapshot {
                settings,
                revision: self.revision,
            }))
        }

        fn commit(&mut self, expected_revision: u64, settings: &Value) -> Result<u64, SettingsError> {
            if expected_revision != self.revision {
                return Err(SettingsError::ConcurrentUpdate);
            }
            if self.fail_commits.as_ref().is_some_and(|fail| fail.load(Ordering::SeqCst)) {
                return Err(SettingsError::Persistence);
            }
            self.revision = self.revision.wrapping_add(1).max(1);
            self.settings = Some(settings.clone());
            Ok(self.revision)
        }

        fn preserve_corrupt(&mut self) -> Result<(), SettingsError> {
            self.settings = None;
            self.revision = 0;
            Ok(())
        }
    }

    struct TestSecrets;
    impl SecretStore for TestSecrets {
        fn protect(&self, plaintext: &[u8]) -> Result<String, SettingsError> {
            Ok(format!("test:{}", base64::engine::general_purpose::STANDARD.encode(plaintext)))
        }
        fn is_configured(&self, protected: &str) -> bool {
            self.with_secret(protected, |bytes| !bytes.is_empty())
                .unwrap_or(false)
        }
        fn with_secret<T>(
            &self,
            protected: &str,
            consume: impl FnOnce(&[u8]) -> T,
        ) -> Result<T, SettingsError> {
            let encoded = protected.strip_prefix("test:").ok_or(SettingsError::SecretUnavailable)?;
            let bytes = base64::engine::general_purpose::STANDARD
                .decode(encoded)
                .map_err(|_| SettingsError::SecretUnavailable)?;
            Ok(consume(&bytes))
        }
    }

    #[test]
    fn configured_secret_requires_successful_nonempty_decryption() {
        let store = TestSecrets;
        let protected = store.protect(b"secret-value").unwrap();
        assert!(store.is_configured(&protected));
        assert!(!store.is_configured("test:%%%"));
        assert!(!store.is_configured("test:"));
        assert!(!store.is_configured("plaintext-secret"));
    }

    struct AllowAll;
    impl SettingsAuthorizer for AllowAll {
        fn authorize(&self, _key: &str, _operation: SettingsOperation) -> Result<(), SettingsError> {
            Ok(())
        }
    }

    struct DenyAll;
    impl SettingsAuthorizer for DenyAll {
        fn authorize(&self, _key: &str, _operation: SettingsOperation) -> Result<(), SettingsError> {
            Err(SettingsError::Unauthorized)
        }
    }

    #[derive(Default)]
    struct ChangeLog(std::sync::Mutex<Vec<SettingsChanged>>);
    impl SettingsChangeSink for ChangeLog {
        fn publish(&self, change: SettingsChanged) {
            if let Ok(mut events) = self.0.lock() {
                events.push(change);
            }
        }
    }

    fn spec(
        key: &str,
        value_type: SettingValueType,
        default: Value,
        scope: SettingScope,
        group: &str,
        sensitive: bool,
    ) -> SettingSpec {
        SettingSpec {
            key: key.into(),
            value_type,
            default,
            scope,
            minimum: None,
            maximum: None,
            choices: Vec::new(),
            label_key: format!("settings.{}.label", key.replace('.', "_")),
            help_key: format!("settings.{}.help", key.replace('.', "_")),
            group: group.into(),
            requires: Vec::new(),
            apply_mode: ApplyMode::Live,
            sensitive,
        }
    }

    struct DenyNamedKey(&'static str);
    impl SettingsAuthorizer for DenyNamedKey {
        fn authorize(&self, key: &str, _operation: SettingsOperation) -> Result<(), SettingsError> {
            if key == self.0 { Err(SettingsError::Unauthorized) } else { Ok(()) }
        }
    }

    #[test]
    fn secret_canary_never_appears_in_settings_reads_exports_events_or_errors() {
        const CANARY: &[u8] = b"kira-secret-canary-7f3c2a";
        let log = Arc::new(ChangeLog::default());
        let events: Arc<dyn SettingsChangeSink> = log.clone();
        let mut service = open_service(MemoryRepository::default(), Some(events));
        service.set_secret("tavily_api_key", CANARY, None).expect("store canary");

        let read = service.get("tavily_api_key", None).expect("read presence only");
        assert_eq!(read, serde_json::json!({"configured": true}));
        let export = service.export();
        let events = log.0.lock().expect("event log").clone();
        let surfaces = [
            read.to_string(),
            export.to_string(),
            format!("{events:?}"),
            serde_json::to_string(&service.catalog()).expect("serialize settings catalog"),
        ];
        for surface in surfaces {
            assert!(!surface.contains(std::str::from_utf8(CANARY).unwrap()));
        }

        let mut denied = SettingsService::open(
            MemoryRepository::default(),
            TestSecrets,
            DenyAll,
            schema(),
            None,
        ).expect("denied service");
        let error = denied.set_secret("tavily_api_key", CANARY, None).unwrap_err();
        assert_eq!(error, SettingsError::Unauthorized);
        assert!(!format!("{error:?}").contains(std::str::from_utf8(CANARY).unwrap()));
    }

    #[test]
    fn reprotect_secrets_is_atomic_and_reports_only_secret_paths() {
        let mut service = open_service(MemoryRepository::default(), None);
        service.set_secret("tavily_api_key", b"canary-rotate-credential", None)
            .expect("store canary credential");
        let before_revision = service.revision();
        let before_export = service.export();
        assert!(!before_export.to_string().contains("canary-rotate-credential"));

        let count = service.reprotect_secrets().expect("re-protect current vault entries");
        assert_eq!(count, 1);
        assert!(service.revision() > before_revision);
        assert!(!service.export().to_string().contains("canary-rotate-credential"));
        assert_eq!(
            service.with_secret_for_provider("tavily_api_key", |secret| secret.to_vec()).unwrap(),
            b"canary-rotate-credential"
        );
    }

    #[test]
    fn secret_state_distinguishes_not_configured_readable_and_unreadable() {
        let mut service = open_service(MemoryRepository::default(), None);
        assert_eq!(service.secret_state("tavily_api_key"), SecretState::NotConfigured);
        service.set_secret("tavily_api_key", b"canary-state-credential", None).expect("store");
        assert_eq!(service.secret_state("tavily_api_key"), SecretState::Readable);
        // a ciphertext written under another Windows user is present but not decryptable here
        service.settings["tavily_api_key"] = Value::String("dpapi:AAAA".into());
        assert_eq!(service.secret_state("tavily_api_key"), SecretState::Unreadable);
        service.set_secret("tavily_api_key", b"", None).expect("clear");
        assert_eq!(service.secret_state("tavily_api_key"), SecretState::NotConfigured);
        assert_eq!(service.secret_state("no.such.key"), SecretState::NotConfigured);
    }

    #[test]
    fn reprotect_secrets_fails_closed_on_unreadable_ciphertext_without_partial_commit() {
        let mut service = open_service(MemoryRepository::default(), None);
        service.settings["api_key"] = Value::String("test:not-valid-base64%%%".into());
        let before = service.settings.clone();
        let revision = service.revision();
        assert_eq!(service.reprotect_secrets().err(), Some(SettingsError::SecretUnavailable));
        assert_eq!(service.settings, before);
        assert_eq!(service.revision(), revision);
    }

    #[test]
    fn set_many_rejects_a_late_authorization_without_partial_mutation_or_events() {
        let log = Arc::new(ChangeLog::default());
        let events: Arc<dyn SettingsChangeSink> = log.clone();
        let mut service = SettingsService::open(
            MemoryRepository::default(),
            TestSecrets,
            DenyNamedKey("temperature"),
            schema(),
            Some(events),
        ).expect("settings service should open");
        let revision = service.revision();
        let before_glow = service.get("enabled", None).expect("enabled");
        let mut values = BTreeMap::new();
        values.insert("enabled".to_owned(), serde_json::json!(false));
        values.insert("temperature".to_owned(), serde_json::json!(0.5));

        assert_eq!(service.set_many(&values, None).err(), Some(SettingsError::Unauthorized));
        assert_eq!(service.revision(), revision);
        assert_eq!(service.get("enabled", None).expect("enabled unchanged"), before_glow);
        assert!(log.0.lock().expect("event log").is_empty());
    }

    #[test]
    fn set_many_persists_once_and_publishes_each_changed_key_at_one_revision() {
        let log = Arc::new(ChangeLog::default());
        let events: Arc<dyn SettingsChangeSink> = log.clone();
        let mut service = open_service(MemoryRepository::default(), Some(events));
        let mut values = BTreeMap::new();
        values.insert("enabled".to_owned(), serde_json::json!(false));
        values.insert("temperature".to_owned(), serde_json::json!(0.5));

        let revision_before = service.revision();
        let results = service.set_many(&values, None).expect("batch write");
        let committed_revision = revision_before + 1;
        assert_eq!(service.revision(), committed_revision);
        assert_eq!(results.len(), 2);
        assert!(results.iter().all(|result| result.revision == committed_revision));
        let published = log.0.lock().expect("event log");
        assert_eq!(published.len(), 2);
        assert!(published.iter().all(|event| event.revision == committed_revision));
    }

    #[test]
    fn set_many_persistence_failure_keeps_every_value_revision_and_event_unchanged() {
        let fail_commits = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let repository = MemoryRepository {
            fail_commits: Some(Arc::clone(&fail_commits)),
            ..MemoryRepository::default()
        };
        let log = Arc::new(ChangeLog::default());
        let events: Arc<dyn SettingsChangeSink> = log.clone();
        let mut service = open_service(repository, Some(events));
        let revision = service.revision();
        let enabled_before = service.get("enabled", None).expect("enabled");
        let temperature_before = service.get("temperature", None).expect("temperature");
        let mut values = BTreeMap::new();
        values.insert("enabled".to_owned(), serde_json::json!(false));
        values.insert("temperature".to_owned(), serde_json::json!(0.5));

        fail_commits.store(true, Ordering::SeqCst);
        assert_eq!(service.set_many(&values, None).err(), Some(SettingsError::Persistence));
        assert_eq!(service.get("enabled", None).expect("enabled unchanged"), enabled_before);
        assert_eq!(service.get("temperature", None).expect("temperature unchanged"), temperature_before);
        assert_eq!(service.revision(), revision);
        assert!(log.0.lock().expect("event log").is_empty());
    }

    #[test]
    fn sensitive_name_detection_checks_every_dotted_path_segment() {
        for key in [
            "credentials.provider.endpoint",
            "profile.private_key.metadata",
            "providers.custom.api_key",
            "auth.access_token.value",
        ] {
            assert!(is_sensitive_setting_name(key), "expected sensitive path: {key}");
        }
        assert!(!is_sensitive_setting_name("providers.custom.endpoint"));
    }

    #[test]
    fn schema_rejects_version_and_default_projection_drift() {
        let base = schema();

        let mut mismatched_default = base.defaults.clone();
        mismatched_default["enabled"] = Value::Bool(false);
        assert_eq!(
            SettingsSchema::new(base.version, mismatched_default, base.specs.clone()).err(),
            Some(SettingsError::InvalidSchema)
        );

        let mut mismatched_version = base.defaults.clone();
        mismatched_version["settings_version"] = Value::from(base.version + 1);
        assert_eq!(
            SettingsSchema::new(base.version, mismatched_version, base.specs.clone()).err(),
            Some(SettingsError::InvalidSchema)
        );

        let mut malformed_character_root = base.defaults.clone();
        malformed_character_root["character_notes"] = Value::String("shared".into());
        assert_eq!(
            SettingsSchema::new(base.version, malformed_character_root, base.specs.clone()).err(),
            Some(SettingsError::InvalidSchema)
        );
    }

    #[test]
    fn schema_rejects_sensitive_settings_outside_global_empty_string_contract() {
        let base = schema();

        let mut character_secret_specs = base.specs.clone();
        character_secret_specs
            .iter_mut()
            .find(|spec| spec.key == "character_notes")
            .expect("character setting spec")
            .sensitive = true;
        assert_eq!(
            SettingsSchema::new(
                base.version,
                base.defaults.clone(),
                character_secret_specs,
            ).err(),
            Some(SettingsError::InvalidSchema)
        );

        let mut non_string_defaults = base.defaults.clone();
        non_string_defaults["tavily_api_key"] = Value::Bool(false);
        let mut non_string_secret_specs = base.specs.clone();
        let secret = non_string_secret_specs
            .iter_mut()
            .find(|spec| spec.key == "tavily_api_key")
            .expect("secret setting spec");
        secret.value_type = SettingValueType::Boolean;
        secret.default = Value::Bool(false);
        assert_eq!(
            SettingsSchema::new(base.version, non_string_defaults, non_string_secret_specs).err(),
            Some(SettingsError::InvalidSchema)
        );

        let mut non_empty_defaults = base.defaults.clone();
        non_empty_defaults["tavily_api_key"] = Value::String("embedded-secret".into());
        let mut non_empty_secret_specs = base.specs.clone();
        non_empty_secret_specs
            .iter_mut()
            .find(|spec| spec.key == "tavily_api_key")
            .expect("secret setting spec")
            .default = Value::String("embedded-secret".into());
        assert_eq!(
            SettingsSchema::new(base.version, non_empty_defaults, non_empty_secret_specs).err(),
            Some(SettingsError::InvalidSchema)
        );

        let mut unmarked_secret_specs = base.specs.clone();
        unmarked_secret_specs
            .iter_mut()
            .find(|spec| spec.key == "tavily_api_key")
            .expect("secret setting spec")
            .sensitive = false;
        assert_eq!(
            SettingsSchema::new(base.version, base.defaults.clone(), unmarked_secret_specs).err(),
            Some(SettingsError::InvalidSchema)
        );
    }

    #[test]
    fn generated_schema_projection_matches_v11_sensitive_and_default_contracts() {
        let generated = include_str!("../settings_schema_v12.json");
        let schema = SettingsSchema::from_json(generated).expect("generated v11 schema");

        assert_eq!(schema.version(), CURRENT_SETTINGS_SCHEMA_VERSION);
        assert_eq!(
            read_path(&schema.defaults, "network_policy").and_then(Value::as_str),
            Some("cloud_permitted")
        );
        for key in [
            "tavily_api_key",
            "providers.groq.api_key",
            "providers.cloudflare.api_key",
            "providers.mistral.api_key",
            "providers.openrouter.api_key",
        ] {
            let spec = schema.resolve(key).unwrap_or_else(|| panic!("generated schema is missing {key}"));
            assert!(spec.sensitive, "generated schema must mark {key} sensitive");
            assert_eq!(spec.default, Value::String(String::new()), "secret default for {key} must be empty");
        }
    }

    #[test]
    fn v11_voice_profiles_merge_into_character_voice_without_losing_fields() {
        let mut settings = serde_json::json!({
            "settings_version": 11,
            "character_voice": {"ren": {"voice_id": "keep", "engine": "piper"}},
            "character_tts_profiles": {
                "ren": {"voice_id": "legacy", "rate": 5},
                "mika": {"voice_id": "mika-voice"}
            }
        });
        let schema = SettingsSchema::from_json(include_str!("../settings_schema_v12.json")).unwrap();
        let mut warnings = Vec::new();
        migrate_settings(&mut settings, 11, &schema, &mut warnings).unwrap();
        assert!(settings.get("character_tts_profiles").is_none());
        assert_eq!(settings["character_voice"]["ren"]["voice_id"], "keep");
        assert_eq!(settings["character_voice"]["ren"]["rate"], 5);
        assert_eq!(settings["character_voice"]["mika"]["voice_id"], "mika-voice");
    }

    fn schema() -> SettingsSchema {
        let defaults = serde_json::json!({
            "settings_version": 12,
            "enabled": true,
            "temperature": 0.7,
            "character_notes": {},
            "tavily_api_key": "",
            "providers": {
                "custom-demo": {"api_key": ""},
                "runtime-custom": {"endpoint": "https://provider.example"}
            },
            "network_policy": "local_only",
            "role_provider_allowlist": {"surface": ["ollama"]},
            "news_health_region": {"city": "", "country": "", "confirmed": false, "source": "", "confirmed_at": ""},
            "ui_high_contrast": false,
            "ui_reduce_transparency": false,
            "ui_reduce_motion": false,
            "ui_font_scale": 100,
            "ui_engine": "legacy"
        });
        let mut temperature = spec("temperature", SettingValueType::Number, Value::from(0.7), SettingScope::Global, "assistant", false);
        temperature.minimum = Some(0.0);
        temperature.maximum = Some(2.0);
        let mut font = spec("ui_font_scale", SettingValueType::Integer, Value::from(100), SettingScope::Global, "appearance", false);
        font.choices = vec![100.into(), 110.into(), 125.into(), 150.into()];
        SettingsSchema::new(12, defaults, vec![
            spec("enabled", SettingValueType::Boolean, true.into(), SettingScope::Global, "preferences", false),
            temperature,
            spec("character_notes", SettingValueType::String, "".into(), SettingScope::Character, "characters", false),
            spec("tavily_api_key", SettingValueType::String, "".into(), SettingScope::Global, "connections", true),
            spec("providers.custom-demo.api_key", SettingValueType::String, "".into(), SettingScope::Global, "connections", true),
            spec("network_policy", SettingValueType::String, "local_only".into(), SettingScope::Global, "connections", false),
            font,
        ]).expect("valid test settings schema")
    }

    fn open_service(
        repository: MemoryRepository,
        events: Option<Arc<dyn SettingsChangeSink>>,
    ) -> SettingsService<MemoryRepository, TestSecrets, AllowAll> {
        SettingsService::open(repository, TestSecrets, AllowAll, schema(), events)
            .expect("test service should open")
    }

    #[test]
    fn legacy_provider_routing_snapshot_preserves_routes_without_exposing_credentials() {
        let service = open_service(
            MemoryRepository {
                settings: Some(serde_json::json!({
                    "settings_version": CURRENT_SETTINGS_SCHEMA_VERSION,
                    "providers": {
                        "custom-google": {
                            "base_url": "https://generativelanguage.googleapis.com/v1beta/openai",
                            "enabled": true,
                            "api_key": "test:bXVzdC1ub3QtbGVhaw==",
                            "private_metadata": "must-not-leak"
                        }
                    },
                    "routes": [{
                        "id": "custom-google-flash",
                        "provider": "custom-google",
                        "model": "gemini-flash-lite-latest",
                        "enabled": true,
                        "timeout": 18,
                        "cooldown": 45,
                        "api_key": "test:bXVzdC1ub3QtbGVhaw=="
                    }]
                })),
                revision: 1,
                ..MemoryRepository::default()
            },
            None,
        );
        let (providers, routes) = service.legacy_provider_routing_settings();
        assert_eq!(providers["custom-google"]["base_url"], "https://generativelanguage.googleapis.com/v1beta/openai");
        assert_eq!(providers["custom-google"]["enabled"], true);
        assert!(providers["custom-google"].get("api_key").is_none());
        assert!(providers["custom-google"].get("private_metadata").is_none());
        assert_eq!(routes[0]["id"], "custom-google-flash");
        assert!(routes[0].get("api_key").is_none());
    }

    #[test]
    fn json_repository_atomically_replaces_an_existing_document_and_keeps_backup() {
        let directory = std::env::temp_dir().join(format!(
            "kira-settings-replace-{}-{}",
            std::process::id(),
            TEMP_FILE_SEQUENCE.fetch_add(1, Ordering::Relaxed)
        ));
        let path = directory.join("settings.json");
        let mut repository = JsonFileSettingsRepository::new(&path);
        let first = serde_json::json!({"settings_version": 11, "value": 1});
        let first_revision = repository.commit(0, &first).expect("initial commit");
        for index in 0..15 {
            let stale = path.with_file_name(format!("settings.json.backup-stale-{index:02}"));
            fs::write(stale, b"old backup").expect("seed stale backup");
        }
        let second = serde_json::json!({"settings_version": 11, "value": 2});
        repository.commit(first_revision, &second).expect("replacement commit");
        let retained = fs::read_dir(&directory)
            .expect("list settings backups")
            .filter_map(Result::ok)
            .filter(|entry| entry.file_name().to_string_lossy().starts_with("settings.json.backup-"))
            .count();
        assert!(retained <= SETTINGS_BACKUP_RETENTION, "retained {retained} backups");
        let loaded = repository.load().expect("load").expect("document");
        assert_eq!(loaded.settings, second);
        assert_eq!(loaded.revision, revision_of(&serde_json::to_vec_pretty(&second).expect("serialize")));
        let backup = path.with_file_name(format!(
            "settings.json.backup-{first_revision:016x}"
        ));
        assert_eq!(fs::read(&backup).expect("backup"), serde_json::to_vec_pretty(&first).expect("serialize"));
        fs::remove_dir_all(directory).expect("cleanup");
    }

    #[test]
    fn settings_runtime_service_can_retry_recovery_after_invalid_secret_is_repaired() {
        use crate::RuntimeBuilder;

        let directory = std::env::temp_dir().join(format!(
            "kira-settings-retry-{}-{}",
            std::process::id(),
            TEMP_FILE_SEQUENCE.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir_all(&directory).expect("settings directory");
        let path = directory.join("settings.json");
        fs::write(
            &path,
            serde_json::to_vec(&serde_json::json!({
                "settings_version": CURRENT_SETTINGS_SCHEMA_VERSION,
                "tavily_api_key": "dpapi:%%%not-valid%%%"
            })).expect("invalid secret fixture"),
        ).expect("write invalid secret fixture");

        let service = SettingsRuntimeService::new(&path, AllowAll);
        let handle = service.handle();
        let mut runtime = RuntimeBuilder::new()
            .register(service)
            .build()
            .expect("runtime");

        assert!(matches!(
            runtime.start(),
            Err(crate::AppError::Recovery { service: "settings", .. })
        ));
        assert_eq!(runtime.phase(), crate::Phase::Built);

        fs::write(
            &path,
            serde_json::to_vec(&serde_json::json!({
                "settings_version": CURRENT_SETTINGS_SCHEMA_VERSION
            })).expect("repaired settings fixture"),
        ).expect("repair settings fixture");

        runtime.start().expect("recovery retry should retain its authorizer");
        assert_eq!(runtime.phase(), crate::Phase::Ready);
        assert_eq!(
            handle.with(|settings| Ok(settings.schema_version())).expect("settings handle"),
            CURRENT_SETTINGS_SCHEMA_VERSION
        );
        runtime.shutdown();
        assert_eq!(
            handle.with(|_| Ok(())).err(),
            Some(SettingsError::NotReady)
        );
        fs::remove_dir_all(directory).expect("cleanup");
    }

    #[test]
    fn settings_runtime_service_recovers_before_reporting_ready_and_stops_cleanly() {
        let directory = std::env::temp_dir().join(format!(
            "kira-settings-runtime-{}-{}",
            std::process::id(),
            TEMP_FILE_SEQUENCE.fetch_add(1, Ordering::Relaxed)
        ));
        let path = directory.join("settings.json");
        let settings = SettingsRuntimeService::new(&path, AllowAll);
        let handle = settings.handle();
        let mut runtime = crate::RuntimeBuilder::new()
            .register(settings)
            .build()
            .expect("runtime composition");
        assert_eq!(runtime.phase(), crate::Phase::Built);
        assert_eq!(
            handle.with(|service| Ok(service.schema_version())),
            Err(SettingsError::NotReady)
        );
        runtime.start().expect("settings recovery and startup");
        assert_eq!(runtime.phase(), crate::Phase::Ready);
        assert_eq!(handle.with(|service| Ok(service.schema_version())), Ok(12));
        runtime.shutdown();
        assert_eq!(runtime.phase(), crate::Phase::Stopped);
        assert_eq!(
            handle.with(|service| Ok(service.schema_version())),
            Err(SettingsError::NotReady)
        );
        assert!(path.exists());
        fs::remove_dir_all(directory).expect("cleanup");
    }

    #[test]
    fn character_scope_rejects_whitespace_padded_ids_without_aliasing() {
        let mut service = open_service(MemoryRepository::default(), None);
        service
            .set("character_notes", Value::String("Ren private note".into()), Some("ren"))
            .expect("write exact Ren scope");

        assert_eq!(
            service
                .get("character_notes", Some(" ren "))
                .err(),
            Some(SettingsError::InvalidCharacter)
        );
        assert_eq!(
            service
                .set("character_notes", Value::String("misrouted".into()), Some("ren "))
                .err(),
            Some(SettingsError::InvalidCharacter)
        );
        assert_eq!(
            service.reset(Some("character_notes"), None, Some(" ren")).err(),
            Some(SettingsError::InvalidCharacter)
        );
        assert_eq!(
            service.get("character_notes", Some("ren")).expect("Ren scope unchanged"),
            Value::String("Ren private note".into())
        );
    }

    #[test]
    fn typed_writes_enforce_types_ranges_and_explicit_character_scope() {
        let mut service = open_service(MemoryRepository::default(), None);
        assert!(matches!(
            service.set("enabled", Value::String("yes".into()), None),
            Err(SettingsError::InvalidValue { .. })
        ));
        assert!(matches!(
            service.set("temperature", Value::from(2.1), None),
            Err(SettingsError::InvalidValue { .. })
        ));
        assert_eq!(
            service.set("character_notes", Value::String("Kira only".into()), None).err(),
            Some(SettingsError::InvalidCharacter)
        );
        service.set("character_notes", Value::String("Kira only".into()), Some("kira"))
            .expect("character-scoped write");
        assert_eq!(
            service.get("character_notes", Some("kira")).expect("read"),
            Value::String("Kira only".into())
        );
        assert_eq!(
            service.get("character_notes", Some("ren")).expect("isolated read"),
            Value::String(String::new())
        );
    }

    #[test]
    fn malformed_dpapi_ciphertext_is_preserved_and_never_reencrypted_as_plaintext() {
        let directory = std::env::temp_dir().join(format!(
            "kira-settings-bad-secret-{}-{}",
            std::process::id(),
            TEMP_FILE_SEQUENCE.fetch_add(1, Ordering::Relaxed)
        ));
        let path = directory.join("settings.json");
        fs::create_dir_all(&directory).expect("directory");
        let original = br#"{"settings_version":11,"tavily_api_key":"dpapi:%%%bad"}"#;
        fs::write(&path, original).expect("fixture");
        assert_eq!(
            SettingsService::open(
                JsonFileSettingsRepository::new(&path),
                DpapiSecretStore,
                AllowAll,
                schema(),
                None,
            ).err(),
            Some(SettingsError::SecretUnavailable)
        );
        assert_eq!(fs::read(&path).expect("preserved settings"), original);
        fs::remove_dir_all(directory).expect("cleanup");
    }

    #[test]
    fn legacy_plaintext_secrets_are_vaulted_during_open_and_empty_value_clears_them() {
        let repository = MemoryRepository {
            settings: Some(serde_json::json!({
                "settings_version": 11,
                "tavily_api_key": "legacy-secret"
            })),
            revision: 1,
            ..MemoryRepository::default()
        };
        let mut service = SettingsService::open(
            repository, TestSecrets, AllowAll, schema(), None,
        ).expect("legacy settings should migrate");
        assert_eq!(
            service.with_secret_for_provider("tavily_api_key", |bytes| bytes.to_vec())
                .expect("vaulted legacy secret"),
            b"legacy-secret"
        );
        service.set_secret("tavily_api_key", b"", None).expect("clear secret");
        assert_eq!(
            service.get("tavily_api_key", None).expect("secret status"),
            serde_json::json!({"configured": false})
        );
    }

    #[test]
    fn secrets_are_written_only_through_the_vault_and_exports_are_redacted() {
        let mut service = open_service(MemoryRepository::default(), None);
        assert_eq!(
            service.set("tavily_api_key", Value::String("plain".into()), None).err(),
            Some(SettingsError::SecretRequiresDedicatedOperation)
        );
        service.set_secret("tavily_api_key", b"do-not-export", None).expect("secret write");
        assert_eq!(service.get("tavily_api_key", None).expect("status"), serde_json::json!({"configured": true}));
        let exported = service.export().to_string();
        assert!(!exported.contains("do-not-export"));
        assert!(!exported.contains("test:"));
        assert!(!exported.contains("tavily_api_key"));
    }

    #[test]
    fn custom_provider_secret_requires_registered_provider_and_valid_identity() {
        let mut service = open_service(MemoryRepository::default(), None);
        assert_eq!(
            service.set_secret("provider_api_key", b"x", Some("../provider")).err(),
            Some(SettingsError::InvalidProvider)
        );
        service.set_secret("provider_api_key", b"x", Some("custom-demo"))
            .expect("registered custom provider secret");
        assert_eq!(
            service.get("providers.custom-demo.api_key", None).expect("status"),
            serde_json::json!({"configured": true})
        );
    }

    #[test]
    fn removing_custom_provider_retires_its_secret_and_is_idempotent() {
        let mut service = open_service(MemoryRepository::default(), None);
        service.register_provider("runtime-custom").unwrap();
        service.set_secret("provider_api_key", b"runtime-token", Some("runtime-custom")).unwrap();
        assert!(service.with_secret_for_provider("providers.runtime-custom.api_key", |secret| secret == b"runtime-token").unwrap());
        assert!(service.remove_provider("runtime-custom").unwrap());
        assert!(!service.remove_provider("runtime-custom").unwrap());
        assert_eq!(
            service.with_secret_for_provider("providers.runtime-custom.api_key", |_| ()),
            Err(SettingsError::SecretUnavailable)
        );
        assert_eq!(service.remove_provider("../runtime-custom"), Err(SettingsError::InvalidProvider));
    }

    #[test]
    fn runtime_registered_custom_provider_secret_is_available_without_static_schema_spec() {
        let mut service = open_service(MemoryRepository::default(), None);
        let key = "providers.runtime-custom.api_key";
        assert!(service.schema.resolve(key).is_none());

        service.set_secret("provider_api_key", b"runtime-token", Some("runtime-custom"))
            .expect("registered runtime provider secret");

        let secret_matches = service
            .with_secret_for_provider(key, |secret| secret == b"runtime-token")
            .expect("provider may consume its registered secret");
        assert!(secret_matches);
    }

    #[test]
    fn catalogue_never_returns_secret_defaults_and_search_is_bounded() {
        let schema = schema();
        let secret = schema.catalog().into_iter()
            .find(|spec| spec.get("key").and_then(Value::as_str) == Some("tavily_api_key"))
            .expect("secret metadata");
        assert_eq!(secret.get("default"), Some(&Value::String(String::new())));
        assert!(schema.search("connection", 10).is_ok());
        assert_eq!(schema.search("", 0).err(), Some(SettingsError::InvalidSearchLimit));
        let oversized_query = "پ".repeat((MAX_SEARCH_QUERY_BYTES / 2) + 1);
        assert_eq!(
            oversized_query.len(),
            MAX_SEARCH_QUERY_BYTES + 2,
            "the regression must exceed the byte limit, not merely the character count"
        );
        assert_eq!(
            schema.search(&oversized_query, 10).err(),
            Some(SettingsError::InvalidSearchQuery)
        );
    }

    #[test]
    fn every_legacy_schema_version_migrates_to_v12_without_losing_unknown_data() {
        for version in 0..CURRENT_SETTINGS_SCHEMA_VERSION {
            let mut settings = serde_json::json!({
                "settings_version": version,
                "custom_extension": {"preserve": true}
            });
            let mut warnings = Vec::new();
            migrate_settings(&mut settings, version, &schema(), &mut warnings)
                .expect("supported migration");
            assert_eq!(settings["settings_version"], CURRENT_SETTINGS_SCHEMA_VERSION);
            assert_eq!(settings["custom_extension"]["preserve"], true);
        }
        let mut future = serde_json::json!({"settings_version": 13});
        assert_eq!(
            migrate_settings(&mut future, 13, &schema(), &mut Vec::new()),
            Err(SettingsError::FutureSchema(13))
        );
    }

    #[test]
    fn corrupt_settings_are_backed_up_before_defaults_replace_the_document() {
        let directory = std::env::temp_dir().join(format!(
            "kira-settings-corrupt-{}-{}",
            std::process::id(),
            TEMP_FILE_SEQUENCE.fetch_add(1, Ordering::Relaxed)
        ));
        let path = directory.join("settings.json");
        fs::create_dir_all(&directory).expect("directory");
        let corrupt = b"{not-json";
        fs::write(&path, corrupt).expect("corrupt fixture");
        let service = SettingsService::open(
            JsonFileSettingsRepository::new(&path),
            TestSecrets,
            AllowAll,
            schema(),
            None,
        ).expect("recover corrupt settings");
        assert_eq!(service.schema_version(), CURRENT_SETTINGS_SCHEMA_VERSION);
        assert!(path.exists(), "a clean defaults document is committed");
        let backups: Vec<_> = fs::read_dir(&directory).expect("list backups")
            .filter_map(Result::ok)
            .map(|entry| entry.path())
            .filter(|candidate| candidate.file_name().and_then(|name| name.to_str())
                .is_some_and(|name| name.contains(".corrupt-")))
            .collect();
        assert_eq!(backups.len(), 1);
        assert_eq!(fs::read(&backups[0]).expect("backup bytes"), corrupt);
        fs::remove_dir_all(directory).expect("cleanup");
    }

    #[test]
    fn migration_preserves_unknown_keys_and_applies_the_original_v7_policy_rule() {
        let schema = schema();
        let mut old = serde_json::json!({
            "settings_version": 6,
            "network_policy": "local_only",
            "role_provider_allowlist": {"surface": ["ollama"]},
            "custom_extension": {"kept": true},
            "route_notes": {"temporary": true}
        });
        let mut warnings = Vec::new();
        migrate_settings(&mut old, 6, &schema, &mut warnings).expect("migration");
        assert_eq!(old["network_policy"], "cloud_permitted");
        assert_eq!(old["custom_extension"]["kept"], true);
        assert_eq!(old["settings_version"], 12);
        assert!(old.get("route_notes").is_none());
    }

    #[test]
    fn customized_network_policy_does_not_get_overwritten_by_v7_migration() {
        let schema = schema();
        let mut old = serde_json::json!({
            "settings_version": 7,
            "network_policy": "local_only",
            "role_provider_allowlist": {"surface": ["ollama", "google"]}
        });
        let mut warnings = Vec::new();
        migrate_settings(&mut old, 7, &schema, &mut warnings).expect("migration");
        assert_eq!(old["network_policy"], "local_only");
        assert_eq!(old["role_provider_allowlist"]["surface"][1], "google");
    }

    #[test]
    fn corrupt_known_values_are_repaired_without_deleting_unknown_values() {
        let service = open_service(
            MemoryRepository {
                settings: Some(serde_json::json!({
                    "settings_version": 11,
                    "enabled": "invalid",
                    "custom_key": "preserve"
                })),
                revision: 1,
                ..MemoryRepository::default()
            },
            None,
        );
        assert_eq!(service.get("enabled", None).expect("default"), Value::Bool(true));
        assert_eq!(service.export()["settings"]["custom_key"], "preserve");
        assert!(!service.warnings().is_empty());
    }

    #[test]
    fn malformed_object_parent_is_replaced_without_deleting_sibling_settings() {
        let schema = schema();
        let expected_providers = schema.defaults["providers"].clone();
        let service = open_service(
            MemoryRepository {
                settings: Some(serde_json::json!({
                    "settings_version": 11,
                    "providers": "malformed",
                    "custom_key": "preserve"
                })),
                revision: 1,
                ..MemoryRepository::default()
            },
            None,
        );

        assert_eq!(service.settings["providers"], expected_providers);
        assert_eq!(service.settings["custom_key"], "preserve");
        assert!(service.revision() > 1);
    }

    #[test]
    fn settings_event_sink_publishes_through_the_shared_runtime_event_hub() {
        let hub = Arc::new(crate::events::EventHub::new(4));
        let subscription = hub.subscribe();
        let sink: Arc<dyn SettingsChangeSink> = Arc::new(SettingsEventSink::new(Arc::clone(&hub)));
        let mut service = open_service(MemoryRepository::default(), Some(sink));
        service.set("enabled", Value::Bool(false), None).expect("commit");
        assert_eq!(
            subscription.drain(),
            [crate::events::Delivery::Event {
                seq: 1,
                event: SettingsChanged {
                    key: "enabled".into(),
                    character_id: None,
                    apply_mode: ApplyMode::Live,
                    revision: service.revision(),
                },
            }]
        );
    }

    #[test]
    fn settings_change_event_is_published_only_after_the_commit() {
        let log = Arc::new(ChangeLog::default());
        let sink: Arc<dyn SettingsChangeSink> = log.clone();
        let mut service = open_service(MemoryRepository::default(), Some(sink));
        service.set("enabled", Value::Bool(false), None).expect("commit");
        let events = log.0.lock().expect("event lock");
        assert_eq!(events.len(), 1);
        assert_eq!(events[0].key, "enabled");
        assert_eq!(events[0].revision, service.revision());
    }

    #[test]
    fn reset_is_one_atomic_operation_and_never_resets_secrets() {
        let mut service = open_service(MemoryRepository::default(), None);
        service.set("enabled", Value::Bool(false), None).expect("unrelated setting");
        service.set("network_policy", Value::String("cloud_permitted".into()), None)
            .expect("connection setting");
        service.set_secret("tavily_api_key", b"keep", None).expect("secret");
        let revision_before_reset = service.revision();

        let result = service.reset(None, Some("connections"), None).expect("reset");
        assert!(result.reset.contains(&"network_policy".to_owned()));
        assert!(!result.reset.contains(&"tavily_api_key".to_owned()));
        assert_eq!(result.revision, revision_before_reset + 1);
        assert_eq!(
            service.get("network_policy", None).expect("reset value"),
            Value::String("local_only".into())
        );
        assert_eq!(
            service.get("enabled", None).expect("unrelated setting"),
            Value::Bool(false)
        );
        assert_eq!(
            service.get("tavily_api_key", None).expect("secret status"),
            serde_json::json!({"configured": true})
        );
    }

    struct DenyAllSettingsAuthorizer;

    impl SettingsAuthorizer for DenyAllSettingsAuthorizer {
        fn authorize(&self, _key: &str, _operation: SettingsOperation) -> Result<(), SettingsError> {
            Err(SettingsError::Unauthorized)
        }
    }

    struct CountingDenySettingsAuthorizer(Arc<Mutex<usize>>);

    impl SettingsAuthorizer for CountingDenySettingsAuthorizer {
        fn authorize(&self, _key: &str, _operation: SettingsOperation) -> Result<(), SettingsError> {
            *self.0.lock().map_err(|_| SettingsError::LockPoisoned)? += 1;
            Err(SettingsError::Unauthorized)
        }
    }

    #[test]
    fn invalid_setting_write_is_rejected_before_authorization_is_consumed() {
        let calls = Arc::new(Mutex::new(0));
        let mut service = SettingsService::open(
            MemoryRepository::default(),
            TestSecrets,
            CountingDenySettingsAuthorizer(calls.clone()),
            schema(),
            None,
        )
        .expect("test service should open");

        assert!(service
            .set("temperature", Value::from(9.0), None)
            .is_err());
        assert_eq!(*calls.lock().expect("authorization count"), 0);

        assert!(matches!(
            service.set(
                "network_policy",
                Value::String("local_only".into()),
                None,
            ),
            Err(SettingsError::Unauthorized)
        ));
        assert_eq!(*calls.lock().expect("authorization count"), 1);
    }

    #[test]
    fn resetting_an_already_default_protected_setting_does_not_consume_authorization() {
        let mut service = SettingsService::open(
            MemoryRepository::default(),
            TestSecrets,
            DenyAllSettingsAuthorizer,
            schema(),
            None,
        )
        .expect("test service should open");
        let revision = service.revision();

        let result = service
            .reset(Some("network_policy"), None, None)
            .expect("a no-op reset must not require a protected-setting grant");

        assert!(result.reset.is_empty());
        assert_eq!(service.revision(), revision);
        assert_eq!(
            service.get("network_policy", None).expect("unchanged policy"),
            Value::String("local_only".into())
        );
    }

    #[test]
    fn resetting_an_already_default_global_setting_is_a_noop() {
        let log = Arc::new(ChangeLog::default());
        let sink: Arc<dyn SettingsChangeSink> = log.clone();
        let mut service = open_service(MemoryRepository::default(), Some(sink));
        let revision = service.revision();

        let result = service
            .reset(Some("enabled"), None, None)
            .expect("reset already-default setting");

        assert!(result.reset.is_empty());
        assert_eq!(service.revision(), revision);
        assert!(log.0.lock().expect("event log").is_empty());
    }

    #[test]
    fn resetting_missing_character_override_is_a_noop_for_other_characters() {
        let log = Arc::new(ChangeLog::default());
        let sink: Arc<dyn SettingsChangeSink> = log.clone();
        let mut service = open_service(MemoryRepository::default(), Some(sink));
        service
            .set("character_notes", Value::String("Ren private note".into()), Some("ren"))
            .expect("write Ren-scoped note");
        let revision = service.revision();
        let event_count = log.0.lock().expect("event log").len();

        let result = service
            .reset(Some("character_notes"), None, Some("kira"))
            .expect("reset Kira's absent override");

        assert!(result.reset.is_empty());
        assert_eq!(
            service.get("character_notes", Some("ren")).expect("Ren note"),
            Value::String("Ren private note".into())
        );
        assert_eq!(
            service.get("character_notes", Some("kira")).expect("Kira default"),
            Value::String(String::new())
        );
        assert_eq!(service.revision(), revision);
        assert_eq!(log.0.lock().expect("event log").len(), event_count);
    }

    #[test]
    fn failed_group_reset_keeps_all_settings_and_events_unchanged() {
        let fail_commits = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let repository = MemoryRepository {
            fail_commits: Some(Arc::clone(&fail_commits)),
            ..MemoryRepository::default()
        };
        let log = Arc::new(ChangeLog::default());
        let events: Arc<dyn SettingsChangeSink> = log.clone();
        let mut service = open_service(repository, Some(events));
        service
            .set("network_policy", Value::String("cloud_permitted".into()), None)
            .expect("custom connection setting");
        service.set_secret("tavily_api_key", b"keep", None).expect("configured secret");
        let revision_before = service.revision();
        let event_count_before = log.0.lock().expect("event log").len();

        fail_commits.store(true, Ordering::SeqCst);
        assert_eq!(
            service.reset(None, Some("connections"), None).err(),
            Some(SettingsError::Persistence)
        );

        assert_eq!(
            service.get("network_policy", None).expect("unchanged setting"),
            Value::String("cloud_permitted".into())
        );
        assert_eq!(
            service.get("tavily_api_key", None).expect("unchanged secret status"),
            serde_json::json!({"configured": true})
        );
        assert_eq!(service.revision(), revision_before);
        assert_eq!(log.0.lock().expect("event log").len(), event_count_before);
    }

    #[test]
    fn importing_the_current_export_is_idempotent() {
        let log = Arc::new(ChangeLog::default());
        let sink: Arc<dyn SettingsChangeSink> = log.clone();
        let mut service = open_service(MemoryRepository::default(), Some(sink));
        let revision = service.revision();
        let exported = service.export();

        let result = service.import(&exported).expect("import current export");

        assert!(result.imported_keys.is_empty());
        assert_eq!(result.revision, revision);
        assert_eq!(service.revision(), revision);
        assert!(log.0.lock().expect("event log").is_empty());
    }

    #[test]
    fn failed_import_keeps_all_values_revision_and_events_unchanged() {
        let fail_commits = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let repository = MemoryRepository {
            fail_commits: Some(Arc::clone(&fail_commits)),
            ..MemoryRepository::default()
        };
        let log = Arc::new(ChangeLog::default());
        let events: Arc<dyn SettingsChangeSink> = log.clone();
        let mut service = open_service(repository, Some(events));
        let mut document = service.export();
        document["settings"]["enabled"] = Value::Bool(false);
        document["settings"]["network_policy"] = Value::String("cloud_permitted".into());
        let revision_before = service.revision();
        let event_count_before = log.0.lock().expect("event log").len();

        fail_commits.store(true, Ordering::SeqCst);
        assert_eq!(
            service.import(&document).err(),
            Some(SettingsError::Persistence)
        );

        assert_eq!(
            service.get("enabled", None).expect("unchanged preference"),
            Value::Bool(true)
        );
        assert_eq!(
            service.get("network_policy", None).expect("unchanged connection setting"),
            Value::String("local_only".into())
        );
        assert_eq!(service.revision(), revision_before);
        assert_eq!(log.0.lock().expect("event log").len(), event_count_before);
    }

    #[test]
    fn stale_repository_revision_is_rejected() {
        let mut repo = MemoryRepository::default();
        repo.commit(0, &serde_json::json!({"settings_version": 11})).expect("first commit");
        assert_eq!(
            repo.commit(0, &serde_json::json!({"settings_version": 11})).err(),
            Some(SettingsError::ConcurrentUpdate)
        );
    }

    #[test]
    fn denied_mutation_keeps_settings_revision_and_events_unchanged() {
        let log = Arc::new(ChangeLog::default());
        let events: Arc<dyn SettingsChangeSink> = log.clone();
        let mut service = SettingsService::open(
            MemoryRepository::default(),
            TestSecrets,
            DenyAll,
            schema(),
            Some(events),
        )
        .expect("settings service should open");
        let revision_before = service.revision();
        let event_count_before = log.0.lock().expect("event log").len();

        assert_eq!(
            service.set("enabled", Value::Bool(false), None).err(),
            Some(SettingsError::Unauthorized)
        );

        assert_eq!(
            service.get("enabled", None).expect("unchanged setting"),
            Value::Bool(true)
        );
        assert_eq!(
            service.set_secret("tavily_api_key", b"must-not-be-stored", None).err(),
            Some(SettingsError::Unauthorized)
        );
        assert_eq!(
            service.get("tavily_api_key", None).expect("unchanged secret status"),
            serde_json::json!({"configured": false})
        );
        assert_eq!(service.revision(), revision_before);
        assert_eq!(log.0.lock().expect("event log").len(), event_count_before);
    }

    #[test]
    fn failed_persistence_keeps_memory_revision_and_events_unchanged() {
        let fail_commits = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let repository = MemoryRepository {
            fail_commits: Some(Arc::clone(&fail_commits)),
            ..MemoryRepository::default()
        };
        let log = Arc::new(ChangeLog::default());
        let events: Arc<dyn SettingsChangeSink> = log.clone();
        let mut service = open_service(repository, Some(events));
        let revision_before = service.revision();

        fail_commits.store(true, Ordering::SeqCst);
        assert_eq!(
            service.set("enabled", Value::Bool(false), None).err(),
            Some(SettingsError::Persistence)
        );
        assert_eq!(
            service.get("enabled", None).expect("original setting"),
            Value::Bool(true)
        );
        assert_eq!(
            service.set_secret("tavily_api_key", b"secret-must-not-commit", None).err(),
            Some(SettingsError::Persistence)
        );
        assert_eq!(
            service.get("tavily_api_key", None).expect("secret remains unconfigured"),
            serde_json::json!({"configured": false})
        );
        assert_eq!(service.revision(), revision_before);
        assert!(log.0.lock().expect("event log").is_empty());
    }

    #[test]
    fn import_restores_existing_secrets_and_discards_credentials_from_file() {
        let mut service = open_service(MemoryRepository::default(), None);
        service.set_secret("tavily_api_key", b"keep-this-secret", None).expect("secret");
        service.set_secret("provider_api_key", b"keep-provider-secret", Some("custom-demo"))
            .expect("provider secret");
        let mut document = service.export();
        document["settings"]["enabled"] = Value::Bool(false);
        document["settings"]["tavily_api_key"] = Value::String("attacker-secret".into());
        document["settings"]["providers"] = Value::String("malformed".into());
        let result = service.import(&document).expect("safe import");
        assert!(result.imported_keys.contains(&"enabled".to_owned()));
        assert_eq!(service.get("enabled", None).expect("setting"), Value::Bool(false));
        assert_eq!(
            service.with_secret_for_provider("tavily_api_key", |bytes| bytes.to_vec())
                .expect("original secret"),
            b"keep-this-secret"
        );
        assert_eq!(
            service.with_secret_for_provider("providers.custom-demo.api_key", |bytes| bytes.to_vec())
                .expect("original provider secret"),
            b"keep-provider-secret"
        );
        assert!(!service.export().to_string().contains("attacker-secret"));
    }

    #[test]
    fn import_restores_array_secrets_by_stable_id_after_reordering() {
        let mut service = open_service(MemoryRepository::default(), None);
        let alpha_secret = TestSecrets.protect(b"alpha-secret").expect("protect Alpha secret");
        let beta_secret = TestSecrets.protect(b"beta-secret").expect("protect Beta secret");
        service.settings["connected_services"] = serde_json::json!([
            {"id": "alpha", "endpoint": "https://alpha.example", "api_key": alpha_secret},
            {"id": "beta", "endpoint": "https://beta.example", "api_key": beta_secret}
        ]);

        let mut document = service.export();
        let services = document["settings"]["connected_services"]
            .as_array_mut()
            .expect("exported service array");
        services.reverse();
        services[0]["api_key"] = Value::String("attacker-controlled-secret".into());

        service.import(&document).expect("reordered import");

        let services = service.settings["connected_services"]
            .as_array()
            .expect("imported service array");
        assert_eq!(services[0]["id"], "beta");
        assert_eq!(services[0]["api_key"], beta_secret);
        assert_eq!(services[1]["id"], "alpha");
        assert_eq!(services[1]["api_key"], alpha_secret);
        assert!(!service.settings.to_string().contains("attacker-controlled-secret"));
    }

    #[test]
    fn import_rejects_reordered_secret_arrays_without_stable_identity() {
        let mut service = open_service(MemoryRepository::default(), None);
        let alpha_secret = TestSecrets.protect(b"alpha-secret").expect("protect Alpha secret");
        let beta_secret = TestSecrets.protect(b"beta-secret").expect("protect Beta secret");
        service.settings["opaque_services"] = serde_json::json!([
            {"endpoint": "https://alpha.example", "api_key": alpha_secret},
            {"endpoint": "https://beta.example", "api_key": beta_secret}
        ]);
        let before = service.settings.clone();

        let mut document = service.export();
        document["settings"]["opaque_services"]
            .as_array_mut()
            .expect("exported opaque service array")
            .reverse();

        assert_eq!(service.import(&document).err(), Some(SettingsError::InvalidImport));
        assert_eq!(service.settings, before);
    }

    #[test]
    fn nested_legacy_credentials_are_protected_recursively() {
        let mut settings = serde_json::json!({
            "credentials": {
                "provider": {
                    "endpoint": "https://private-provider.example",
                    "password": "nested-password"
                },
                "tokens": ["first-token", "second-token"]
            }
        });

        assert!(protect_legacy_secrets(&mut settings, &schema(), &TestSecrets)
            .expect("nested legacy credentials should migrate"));

        for path in [
            "credentials.provider.endpoint",
            "credentials.provider.password",
        ] {
            let stored = read_path(&settings, path)
                .and_then(Value::as_str)
                .expect("protected nested string");
            assert!(stored.starts_with("test:"));
        }
        let stored_password = read_path(&settings, "credentials.provider.password")
            .and_then(Value::as_str)
            .expect("password");
        assert_eq!(
            TestSecrets.with_secret(stored_password, |bytes| bytes.to_vec())
                .expect("unprotect nested password"),
            b"nested-password"
        );
        assert!(!settings.to_string().contains("nested-password"));
        for index in 0..2 {
            let stored = settings["credentials"]["tokens"][index]
                .as_str()
                .expect("protected token");
            assert!(stored.starts_with("test:"));
        }
    }

    #[test]
    fn import_rejects_duplicate_ids_in_secret_arrays() {
        let mut service = open_service(MemoryRepository::default(), None);
        let alpha_secret = TestSecrets.protect(b"alpha-secret").expect("protect Alpha secret");
        let beta_secret = TestSecrets.protect(b"beta-secret").expect("protect Beta secret");
        service.settings["opaque_services"] = serde_json::json!([
            {"id": "alpha", "endpoint": "https://alpha.example", "api_key": alpha_secret},
            {"id": "beta", "endpoint": "https://beta.example", "api_key": beta_secret}
        ]);
        let before = service.settings.clone();

        let mut document = service.export();
        let services = document["settings"]["opaque_services"]
            .as_array_mut()
            .expect("exported services");
        services[1]["id"] = Value::String("alpha".into());

        assert_eq!(service.import(&document).err(), Some(SettingsError::InvalidImport));
        assert_eq!(service.settings, before);
    }

    #[test]
    fn import_rejects_partially_identified_secret_arrays() {
        let mut service = open_service(MemoryRepository::default(), None);
        let alpha_secret = TestSecrets.protect(b"alpha-secret").expect("protect Alpha secret");
        let beta_secret = TestSecrets.protect(b"beta-secret").expect("protect Beta secret");
        service.settings["opaque_services"] = serde_json::json!([
            {"id": "alpha", "endpoint": "https://alpha.example", "api_key": alpha_secret},
            {"id": "beta", "endpoint": "https://beta.example", "api_key": beta_secret}
        ]);
        let before = service.settings.clone();

        let mut document = service.export();
        let services = document["settings"]["opaque_services"]
            .as_array_mut()
            .expect("exported services");
        services[1].as_object_mut().expect("second service").remove("id");

        assert_eq!(service.import(&document).err(), Some(SettingsError::InvalidImport));
        assert_eq!(service.settings, before);
    }

    #[test]
    fn runtime_only_and_nested_secret_fields_are_removed_from_exports() {
        let schema = schema();
        let mut document = serde_json::json!({
            "settings_version": 11,
            "api_registry": {"provider": "private"},
            "providers": {"custom-demo": {"api_key": "dpapi:abc", "model": "m"}},
            "character_initiative_history": {"kira": [1, 2]},
            "safe": true
        });
        redact_export(&mut document, "", &schema);
        assert!(document.get("api_registry").is_none());
        assert!(document.get("character_initiative_history").is_none());
        assert!(document["providers"]["custom-demo"].get("api_key").is_none());
        assert_eq!(document["providers"]["custom-demo"]["model"], "m");
        assert_eq!(document["safe"], true);
    }
}


#[cfg(test)]
mod secret_normalization_tests {
    use super::{normalize_secret, SettingsError, MAX_SECRET_LEN};

    #[test]
    fn strips_bom_and_permitted_surrounding_ascii_whitespace() {
        assert_eq!(
            normalize_secret(b"\xef\xbb\xbf \tmy-secret \r\n").unwrap(),
            b"my-secret"
        );
    }

    #[test]
    fn rejects_invalid_utf8_and_embedded_control_characters() {
        assert!(matches!(
            normalize_secret(b"\xff"),
            Err(SettingsError::InvalidValue { reason: "encoding", .. })
        ));
        assert!(matches!(
            normalize_secret(b"secret\nvalue"),
            Err(SettingsError::InvalidValue { reason: "control_character", .. })
        ));
    }

    #[test]
    fn enforces_the_vault_limit_in_utf8_bytes() {
        let at_limit = "é".repeat(MAX_SECRET_LEN / 2);
        assert_eq!(normalize_secret(at_limit.as_bytes()).unwrap().len(), MAX_SECRET_LEN);

        let over_limit = format!("{at_limit}é");
        assert_eq!(
            normalize_secret(over_limit.as_bytes()),
            Err(SettingsError::SecretTooLong)
        );
    }
}
