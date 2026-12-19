//! Rust-owned, schema-driven settings domain (KRP-020).
//!
//! The settings document deliberately keeps the legacy settings.json root shape and v11
//! setting keys. The repository provides optimistic revision checks and atomic replacement;
//! secret values are protected before entering that document. Production composition must
//! supply the generated schema and the single capability authorizer owned by KRP-019.

use kira_core::boundary::IntoEnvelope;
use kira_core::CharacterId;
use crate::credentials::{SecretBufferError, SecretBytes, SecretLease};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Number, Value};
use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

pub const CURRENT_SETTINGS_SCHEMA_VERSION: u32 = 13;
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


const RETIRED_GROQ_MODELS: &[(&str, &str)] = &[
    ("llama-3.3-70b-versatile", "openai/gpt-oss-120b"),
    ("llama-3.1-8b-instant", "openai/gpt-oss-20b"),
];

const RUNTIME_ONLY_KEYS: &[&str] = &[
    "settings_generation",
    crate::secret_migration::JOURNAL_KEY,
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
    /// The schema compiled into this build (v13).
    pub fn current() -> Result<Self, SettingsError> {
        Self::from_json(include_str!("../settings_schema_v13.json"))
    }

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
    /// Called before the first committed write of a document that must be migrated from
    /// `from_version`. Implementations durably keep an immutable, verified copy of the current
    /// document and fail (so the migration is not committed) when that cannot be guaranteed.
    fn preserve_pre_migration(&mut self, from_version: u32) -> Result<(), SettingsError> {
        let _ = from_version;
        Ok(())
    }
    /// Called only after `preserve_corrupt`: the newest verified, parseable earlier document, if
    /// any. The caller migrates and re-commits it; it never silently falls back to defaults while
    /// a recoverable copy exists.
    fn recover_from_backup(&mut self) -> Result<Option<SettingsSnapshot>, SettingsError> {
        Ok(None)
    }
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

    /// Transfers decrypted material to a request-owned wrapper. Adapters with an owned
    /// zeroizing buffer should override this to avoid copying plaintext into a second buffer.
    fn with_secret_material<T>(
        &self,
        protected: &str,
        consume: impl FnOnce(SecretMaterial) -> T,
    ) -> Result<T, SettingsError> {
        self.with_secret(protected, |bytes| consume(SecretMaterial::new(bytes.to_vec())))
    }
}

/// Local (pre-network) state of a stored secret.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SecretState {
    NotConfigured,
    Readable,
    /// A legacy DPAPI value remains in Settings but the vault has no migrated credential.
    NeedsReentry,
    /// The active OS-vault entry exists but cannot be decoded or validated.
    Unreadable,
}

fn map_backup_error(error: crate::secret_backup::BackupError) -> SettingsError {
    use crate::secret_backup::BackupError as E;
    match error {
        E::Passphrase => SettingsError::BackupPassphrase,
        E::Format | E::Authentication | E::Entry => SettingsError::BackupInvalid,
        E::Random | E::Crypto => SettingsError::SecretProtection,
    }
}

fn map_credential_vault_error(
    error: crate::credentials::CredentialVaultError,
) -> SettingsError {
    use crate::credentials::CredentialVaultError as VaultError;
    match error {
        VaultError::NotFound | VaultError::Unreadable => SettingsError::SecretUnavailable,
        VaultError::AccessDenied | VaultError::Unavailable => SettingsError::SecretVaultUnavailable,
        VaultError::InvalidTarget => SettingsError::InvalidProvider,
        VaultError::EmptySecret => SettingsError::SecretProtection,
        VaultError::TooLarge => SettingsError::SecretTooLong,
    }
}

/// Decrypted secret bytes. Zeroized on drop; Debug is redacted; deliberately not Clone.
pub struct SecretMaterial {
    bytes: zeroize::Zeroizing<Vec<u8>>,
}

impl SecretMaterial {
    pub fn new(bytes: Vec<u8>) -> Self {
        Self { bytes: zeroize::Zeroizing::new(bytes) }
    }

    pub fn expose_to_provider(&self) -> &[u8] {
        &self.bytes
    }

    /// Moves the existing zeroizing allocation into a request-scoped lease without copying it.
    pub fn into_lease(mut self) -> Result<SecretLease, SecretBufferError> {
        SecretLease::new(std::mem::take(&mut *self.bytes))
    }

    /// Moves the existing zeroizing allocation into the migration's bounded vault-write buffer.
    pub fn into_secret_bytes(mut self) -> Result<SecretBytes, SecretBufferError> {
        SecretBytes::new(std::mem::take(&mut *self.bytes))
    }

    /// Clears the buffer immediately (also happens on drop).
    pub fn clear(&mut self) {
        zeroize::Zeroize::zeroize(&mut *self.bytes);
    }
}

impl std::fmt::Debug for SecretMaterial {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str("SecretMaterial([REDACTED])")
    }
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
    /// Monotonic commit generation (not the compare-and-swap ETag).
    pub generation: u64,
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

/// Immutable, revisioned view published after each successful Settings commit.
/// Readers clone an Arc to this value under a short RwLock read and do all work after
/// releasing the lock. Vault availability is sampled by the single writer when publishing.
#[derive(Clone, Debug)]
pub struct SettingsReadSnapshot {
    schema: SettingsSchema,
    settings: Value,
    revision: u64,
    generation: u64,
}

impl SettingsReadSnapshot {
    pub fn revision(&self) -> u64 { self.revision }
    pub fn generation(&self) -> u64 { self.generation }
    pub fn schema_version(&self) -> u32 { self.schema.version }
    pub fn catalog(&self) -> Vec<Value> { self.schema.catalog() }

    /// Registered custom Provider IDs only; credential contents never leave this snapshot.
    pub fn registered_provider_ids(&self) -> Vec<String> {
        read_path(&self.settings, "providers")
            .and_then(Value::as_object)
            .map(|providers| {
                providers.keys()
                    .filter(|id| valid_provider_id(id) && id.as_str() != "google")
                    .cloned()
                    .collect()
            })
            .unwrap_or_default()
    }
    pub fn search(&self, query: &str, limit: usize) -> Result<Vec<Value>, SettingsError> {
        self.schema.search(query, limit)
    }

    pub fn is_sensitive(&self, key: &str) -> bool {
        let schema_sensitive = self.schema.resolve(key).is_some_and(|spec| spec.sensitive);
        let registered_custom_provider_secret = key
            .strip_prefix("providers.")
            .and_then(|path| path.strip_suffix(".api_key"))
            .is_some_and(|provider_id| {
                valid_provider_id(provider_id)
                    && read_path(&self.settings, &format!("providers.{provider_id}"))
                        .is_some_and(Value::is_object)
            });
        schema_sensitive || registered_custom_provider_secret
    }

    /// Returns only the protected legacy reference; plaintext is never part of a Settings snapshot.
    pub fn protected_secret(&self, key: &str) -> Result<Option<String>, SettingsError> {
        if !self.is_sensitive(key) {
            return Err(SettingsError::SecretUnavailable);
        }
        Ok(read_path(&self.settings, key)
            .and_then(Value::as_str)
            .filter(|stored| !stored.is_empty())
            .map(str::to_owned))
    }

    /// A durable retirement tombstone suppresses both Vault and legacy fallback reads until
    /// the idempotent OS-vault deletion has been reconciled.
    pub fn credential_is_retiring(&self, key: &str) -> Result<bool, SettingsError> {
        crate::secret_migration::credential_entry_state(&self.settings, key)
            .map(|state| state == Some(crate::secret_migration::EntryState::Retiring))
            .map_err(|_| SettingsError::CorruptDocument)
    }

    /// A legacy credential was retained for recovery but has no readable OS-vault entry.
    pub fn credential_needs_reentry(&self, key: &str) -> Result<bool, SettingsError> {
        crate::secret_migration::credential_entry_state(&self.settings, key)
            .map(|state| state == Some(crate::secret_migration::EntryState::NeedsReentry))
            .map_err(|_| SettingsError::CorruptDocument)
    }

    pub fn get(&self, key: &str, character_id: Option<&str>) -> Result<Value, SettingsError> {
        let spec = self.schema.resolve(key).ok_or_else(|| SettingsError::UnknownKey(key.into()))?;
        if spec.sensitive {
            // Host must resolve readability through the active SecretStore, never ciphertext presence.
            return Err(SettingsError::SecretUnavailable);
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
            .map(|items| Value::Array(items.iter().filter_map(|route| {
                let source = route.as_object()?;
                let mut metadata = Map::new();
                for key in ["id", "provider", "model", "enabled", "timeout", "cooldown"] {
                    if let Some(value) = source.get(key) {
                        metadata.insert(key.to_owned(), value.clone());
                    }
                }
                Some(Value::Object(metadata))
            }).collect()))
            .unwrap_or(Value::Null);
        (providers, routes)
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
}

pub struct SettingsService<R, S, A> {
    repository: R,
    secret_store: S,
    authorizer: A,
    schema: SettingsSchema,
    settings: Value,
    revision: u64,
    generation: u64,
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
        let mut recovered = false;
        let loaded = match repository.load() {
            Ok(value) => value,
            Err(SettingsError::CorruptDocument) => {
                repository.preserve_corrupt()?;
                match repository.recover_from_backup()? {
                    Some(snapshot) => {
                        warnings.push("The settings file was corrupt; it was preserved and the last verified backup was restored.".into());
                        recovered = true;
                        Some(snapshot)
                    }
                    None => {
                        warnings.push("The corrupt settings file was preserved; defaults were restored.".into());
                        None
                    }
                }
            }
            Err(error) => return Err(error),
        };

        let (mut settings, mut revision, mut changed) = match loaded {
            // A recovered document replaced a removed corrupt file, so it is committed at revision 0.
            Some(snapshot) if recovered => (snapshot.settings, 0, true),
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
            // Never migrate in memory and commit without a verified copy of what is on disk.
            if revision != 0 {
                repository.preserve_pre_migration(source_version)?;
            }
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
        let mut generation = read_generation(&settings);
        if changed {
            generation += 1;
            set_generation(&mut settings, generation);
            revision = repository.commit(revision, &settings)?;
        }

        Ok(Self {
            repository,
            secret_store,
            authorizer,
            schema,
            settings,
            revision,
            generation,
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

    /// Strictly increasing commit counter; use this (never the ETag) to order changes.
    pub fn generation(&self) -> u64 {
        self.generation
    }

    /// Builds the next immutable reader view. This is called by the Host writer after a
    /// successful operation; any vault probes happen here, never under the snapshot RwLock.
    pub fn read_snapshot(&self) -> SettingsReadSnapshot {
        SettingsReadSnapshot {
            schema: self.schema.clone(),
            settings: self.settings.clone(),
            revision: self.revision,
            generation: self.generation,
        }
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

    fn read_protected_secret_lease(
        &self,
        protected: &str,
    ) -> Result<Result<SecretLease, SecretState>, SettingsError> {
        match self.secret_store.with_secret_material(protected, |material| material.into_lease()) {
            Ok(Ok(lease)) => Ok(Ok(lease)),
            Ok(Err(SecretBufferError::Empty)) => Ok(Err(SecretState::NotConfigured)),
            Ok(Err(SecretBufferError::TooLarge)) => Ok(Err(SecretState::Unreadable)),
            Err(SettingsError::SecretUnavailable | SettingsError::SecretProtection) => {
                Ok(Err(SecretState::Unreadable))
            }
            Err(error) => Err(error),
        }
    }

    pub fn get(&self, key: &str, character_id: Option<&str>) -> Result<Value, SettingsError> {
        let spec = self.schema.resolve(key).ok_or_else(|| SettingsError::UnknownKey(key.into()))?;
        if spec.sensitive {
            let stored = read_path(&self.settings, key).and_then(Value::as_str).unwrap_or("");
            if stored.is_empty() {
                return Ok(serde_json::json!({"configured": false}));
            }
            let configured = match self.read_protected_secret_lease(stored) {
                Ok(Ok(_lease)) => true,
                Ok(Err(_)) | Err(SettingsError::SecretVaultUnavailable) => false,
                Err(error) => return Err(error),
            };
            return Ok(serde_json::json!({"configured": configured}));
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
        if next == self.settings {
            // Identical update: no commit, no file change, no event.
            return Ok(SettingsWriteResult { key: key.into(), value, scope, apply_mode, revision: self.revision, generation: self.generation });
        }
        self.persist(next)?;
        self.publish_change(key, character, apply_mode);
        Ok(SettingsWriteResult {
            key: key.into(),
            value,
            scope,
            apply_mode,
            revision: self.revision,
            generation: self.generation,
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
                generation: self.generation,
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
            generation: self.generation,
        })
    }

    /// Authorizes a typed credential write without changing the stored secret.
    pub fn authorize_secret_write(
        &self,
        key: &str,
        provider_id: Option<&str>,
    ) -> Result<(), SettingsError> {
        let (field, _) = self.resolve_secret_target(key, provider_id)?;
        self.authorizer.authorize(&field, SettingsOperation::WriteSecret)
    }

    /// Writes credentials to the typed OS vault. The Settings document retains only a
    /// migration tombstone/empty legacy field; it never receives new ciphertext.
    pub fn set_secret_with_vault(
        &mut self,
        key: &str,
        value: &[u8],
        provider_id: Option<&str>,
        vault: &dyn crate::credentials::CredentialVault,
    ) -> Result<SecretWriteResult, SettingsError> {
        let value = normalize_secret(value)?;
        let (field, apply_mode) = self.resolve_secret_target(key, provider_id)?;
        let target = crate::credentials::CredentialTarget::for_settings_field(&field)
            .map_err(|_| SettingsError::InvalidProvider)?;
        self.authorizer.authorize(&field, SettingsOperation::WriteSecret)?;

        if !value.is_empty() {
            let secret = crate::credentials::SecretBytes::new(value.to_vec())
                .map_err(|error| match error {
                    SecretBufferError::Empty => SettingsError::SecretProtection,
                    SecretBufferError::TooLarge => SettingsError::SecretTooLong,
                })?;
            vault.store(&target, secret).map_err(map_credential_vault_error)?;
            let verified = vault.read(&target).map_err(map_credential_vault_error)?;
            if !crate::secret_migration::constant_time_eq(verified.as_bytes(), value) {
                return Err(SettingsError::SecretProtection);
            }

            let mut next = crate::secret_migration::with_credential_entry_state(
                &self.settings,
                &field,
                &target,
                crate::secret_migration::EntryState::Migrated,
            ).map_err(|_| SettingsError::CorruptDocument)?;
            write_path(&mut next, &field, Value::String(String::new()))?;
            // Increment the document generation for every successful secret rotation, even
            // when the legacy field was already empty and only the OS-vault value changed.
            self.persist(next)?;
            self.publish_change(&field, None, apply_mode);
            return Ok(SecretWriteResult {
                key: field,
                configured: true,
                revision: self.revision,
                generation: self.generation,
            });
        }

        let state = crate::secret_migration::credential_entry_state(&self.settings, &field)
            .map_err(|_| SettingsError::CorruptDocument)?;
        let has_legacy = read_path(&self.settings, &field)
            .and_then(Value::as_str)
            .is_some_and(|stored| !stored.is_empty())
            || (field == "google_api_key"
                && read_path(&self.settings, "providers.google.api_key")
                    .and_then(Value::as_str)
                    .is_some_and(|stored| !stored.is_empty()));
        let has_vault_value = match vault.read(&target) {
            Ok(_lease) => true,
            Err(crate::credentials::CredentialVaultError::NotFound) => false,
            Err(error) => return Err(map_credential_vault_error(error)),
        };

        if !has_legacy
            && !has_vault_value
            && state != Some(crate::secret_migration::EntryState::Retiring)
            && state != Some(crate::secret_migration::EntryState::NeedsReentry)
        {
            return Ok(SecretWriteResult {
                key: field,
                configured: false,
                revision: self.revision,
                generation: self.generation,
            });
        }

        // Persist the tombstone before removing the OS credential. A crash or vault failure
        // after this point cannot fall back to the old DPAPI value; startup retries the delete.
        if state != Some(crate::secret_migration::EntryState::Retiring) {
            let mut retiring = crate::secret_migration::with_credential_entry_state(
                &self.settings,
                &field,
                &target,
                crate::secret_migration::EntryState::Retiring,
            ).map_err(|_| SettingsError::CorruptDocument)?;
            if read_path(&retiring, &field).is_none() {
                write_path(&mut retiring, &field, Value::String(String::new()))?;
            }
            if field == "google_api_key"
                && read_path(&retiring, "providers.google.api_key").is_some()
            {
                write_path(&mut retiring, "providers.google.api_key", Value::String(String::new()))?;
            }
            self.persist(retiring)?;
            self.publish_change(&field, None, apply_mode);
        }

        vault.remove(&target).map_err(map_credential_vault_error)?;
        let mut completed = crate::secret_migration::with_credential_entry_state(
            &self.settings,
            &field,
            &target,
            crate::secret_migration::EntryState::Migrated,
        ).map_err(|_| SettingsError::CorruptDocument)?;
        write_path(&mut completed, &field, Value::String(String::new()))?;
        if field == "google_api_key"
            && read_path(&completed, "providers.google.api_key").is_some()
        {
            write_path(&mut completed, "providers.google.api_key", Value::String(String::new()))?;
        }
        if completed != self.settings {
            self.persist(completed)?;
            self.publish_change(&field, None, apply_mode);
        }
        Ok(SecretWriteResult {
            key: field,
            configured: false,
            revision: self.revision,
            generation: self.generation,
        })
    }

    /// SEC-008: explicit, opt-in export of every vault-held credential into a passphrase-sealed
    /// container (Argon2id + AES-256-GCM). The passphrase is used once and never stored.
    pub fn export_secret_backup(
        &self,
        passphrase: &[u8],
        vault: &dyn crate::credentials::CredentialVault,
    ) -> Result<Vec<u8>, SettingsError> {
        self.export_secret_backup_with_cost(passphrase, vault, crate::secret_backup::DEFAULT_COST)
    }

    fn export_secret_backup_with_cost(
        &self,
        passphrase: &[u8],
        vault: &dyn crate::credentials::CredentialVault,
        cost: crate::secret_backup::KdfCost,
    ) -> Result<Vec<u8>, SettingsError> {
        // Google is exported from its authoritative slot set once the keyset marker exists.
        // Before migration, read the legacy combined value and split it into the same versioned
        // per-key identities so a restore always creates a complete slot set.
        let mut fields = vec!["tavily_api_key".to_owned()];
        if let Some(providers) = read_path(&self.settings, "providers").and_then(Value::as_object) {
            fields.extend(
                providers.keys()
                    .filter(|id| valid_provider_id(id) && id.as_str() != "google")
                    .map(|id| format!("providers.{id}.api_key")),
            );
        }
        let mut entries = Vec::new();
        for field in fields {
            let target = crate::credentials::CredentialTarget::for_settings_field(&field)
                .map_err(|_| SettingsError::InvalidProvider)?;
            match vault.read(&target) {
                Ok(lease) => entries.push(crate::secret_backup::BackupEntry {
                    field,
                    secret: zeroize::Zeroizing::new(lease.as_bytes().to_vec()),
                }),
                Err(crate::credentials::CredentialVaultError::NotFound) => {}
                Err(error) => return Err(map_credential_vault_error(error)),
            }
        }

        let marker = crate::credentials::CredentialTarget::google_keyset_marker();
        let legacy_google = crate::credentials::CredentialTarget::builtin(
            crate::credentials::BuiltinCredentialKind::Google,
        );
        match vault.read(&marker) {
            Ok(lease) if lease.as_bytes() == b"KIRA_GOOGLE_KEYSET_V1" => {
                let mut backup_index = 0usize;
                for index in 1..=1024 {
                    let target = crate::credentials::CredentialTarget::google_key_slot(index)
                        .map_err(|_| SettingsError::InvalidProvider)?;
                    match vault.read(&target) {
                        Ok(lease) if lease.as_bytes() == b"\0KIRA_GOOGLE_SLOT_DELETED_V1" => {}
                        Ok(lease) => {
                            backup_index += 1;
                            entries.push(crate::secret_backup::BackupEntry {
                                field: format!("google_api_key.slot.{backup_index:04}"),
                                secret: zeroize::Zeroizing::new(lease.as_bytes().to_vec()),
                            });
                        }
                        Err(crate::credentials::CredentialVaultError::NotFound) => break,
                        Err(error) => return Err(map_credential_vault_error(error)),
                    }
                }
            }
            Ok(_) => return Err(SettingsError::SecretProtection),
            Err(crate::credentials::CredentialVaultError::NotFound) => {
                match vault.read(&legacy_google) {
                    Ok(lease) => {
                        let text = std::str::from_utf8(lease.as_bytes())
                            .map_err(|_| SettingsError::SecretUnavailable)?;
                        let mut backup_index = 0usize;
                        for line in text.lines().map(str::trim).filter(|line| !line.is_empty()) {
                            let secret = normalize_secret(line.as_bytes())
                                .map_err(|_| SettingsError::SecretUnavailable)?;
                            if secret.is_empty() {
                                continue;
                            }
                            backup_index += 1;
                            if backup_index > 1024 {
                                return Err(SettingsError::TooManyKeys);
                            }
                            entries.push(crate::secret_backup::BackupEntry {
                                field: format!("google_api_key.slot.{backup_index:04}"),
                                secret: zeroize::Zeroizing::new(secret.to_vec()),
                            });
                        }
                    }
                    Err(crate::credentials::CredentialVaultError::NotFound) => {}
                    Err(error) => return Err(map_credential_vault_error(error)),
                }
            }
            Err(error) => return Err(map_credential_vault_error(error)),
        }

        if entries.is_empty() {
            return Err(SettingsError::BackupNothingToExport);
        }
        crate::secret_backup::seal(&entries, passphrase, cost).map_err(map_backup_error)
    }

    /// SEC-008: authenticated import. Decrypts and validates every entry and identity first,
    /// stores + read-back-verifies each in the vault, and only then commits the Settings
    /// journal in one write. Any failure restores the previous vault state; returns a count.
    pub fn import_secret_backup(
        &mut self,
        container: &[u8],
        passphrase: &[u8],
        vault: &dyn crate::credentials::CredentialVault,
    ) -> Result<usize, SettingsError> {
        let entries = crate::secret_backup::open(container, passphrase).map_err(map_backup_error)?;

        // Phase 1: validate every identity and secret without touching the vault.
        let mut staged = Vec::with_capacity(entries.len());
        let mut google_keys: Vec<(usize, zeroize::Zeroizing<Vec<u8>>)> = Vec::new();
        let mut saw_legacy_google = false;
        let mut google_apply_mode = None;
        for entry in &entries {
            if entry.field == "google_api_key" || entry.field == "providers.google.api_key" {
                // Version-1 backups used one field for Google. Accept either one key or the
                // historical newline-separated representation, but always restore to slots.
                if saw_legacy_google || !google_keys.is_empty() {
                    return Err(SettingsError::BackupInvalid);
                }
                saw_legacy_google = true;
                let (_, apply_mode) = self
                    .resolve_secret_target("provider_api_key", Some("google"))
                    .map_err(|_| SettingsError::BackupInvalid)?;
                self.authorizer.authorize("google_api_key", SettingsOperation::WriteSecret)?;
                let text = std::str::from_utf8(&entry.secret).map_err(|_| SettingsError::BackupInvalid)?;
                for line in text.lines().map(str::trim).filter(|line| !line.is_empty()) {
                    let secret = normalize_secret(line.as_bytes()).map_err(|_| SettingsError::BackupInvalid)?;
                    if secret.is_empty() || secret != line.as_bytes() {
                        return Err(SettingsError::BackupInvalid);
                    }
                    if google_keys.len() >= 1024 {
                        return Err(SettingsError::BackupInvalid);
                    }
                    google_keys.push((google_keys.len() + 1, zeroize::Zeroizing::new(secret.to_vec())));
                }
                if google_keys.is_empty() {
                    return Err(SettingsError::BackupInvalid);
                }
                google_apply_mode = Some(apply_mode);
                continue;
            }

            if let Some(suffix) = entry.field.strip_prefix("google_api_key.slot.") {
                if saw_legacy_google
                    || suffix.len() != 4
                    || !suffix.bytes().all(|byte| byte.is_ascii_digit())
                {
                    return Err(SettingsError::BackupInvalid);
                }
                let index = suffix.parse::<usize>().map_err(|_| SettingsError::BackupInvalid)?;
                if !(1..=1024).contains(&index)
                    || entry.field != format!("google_api_key.slot.{index:04}")
                    || google_keys.iter().any(|(existing, _)| *existing == index)
                {
                    return Err(SettingsError::BackupInvalid);
                }
                let secret = normalize_secret(&entry.secret).map_err(|_| SettingsError::BackupInvalid)?;
                if secret.is_empty() || secret != entry.secret.as_slice() {
                    return Err(SettingsError::BackupInvalid);
                }
                if google_apply_mode.is_none() {
                    let (_, apply_mode) = self
                        .resolve_secret_target("provider_api_key", Some("google"))
                        .map_err(|_| SettingsError::BackupInvalid)?;
                    self.authorizer.authorize("google_api_key", SettingsOperation::WriteSecret)?;
                    google_apply_mode = Some(apply_mode);
                }
                google_keys.push((index, zeroize::Zeroizing::new(secret.to_vec())));
                continue;
            }

            let secret = normalize_secret(&entry.secret).map_err(|_| SettingsError::BackupInvalid)?;
            if secret.is_empty() || secret != entry.secret.as_slice() {
                return Err(SettingsError::BackupInvalid);
            }
            let (field, apply_mode) = match entry.field.as_str() {
                "tavily_api_key" => self.resolve_secret_target("tavily_api_key", None),
                other => match other
                    .strip_prefix("providers.")
                    .and_then(|rest| rest.strip_suffix(".api_key"))
                {
                    Some(id) if id != "google" => self.resolve_secret_target("provider_api_key", Some(id)),
                    _ => return Err(SettingsError::BackupInvalid),
                },
            }
            .map_err(|_| SettingsError::BackupInvalid)?;
            if field != entry.field {
                return Err(SettingsError::BackupInvalid);
            }
            self.authorizer.authorize(&field, SettingsOperation::WriteSecret)?;
            let target = crate::credentials::CredentialTarget::for_settings_field(&field)
                .map_err(|_| SettingsError::BackupInvalid)?;
            if staged.iter().any(|(_, _, existing_target, _)| existing_target == &target) {
                return Err(SettingsError::BackupInvalid);
            }
            staged.push((field, apply_mode, target, zeroize::Zeroizing::new(secret.to_vec())));
        }
        google_keys.sort_by_key(|(index, _)| *index);
        for (position, (index, _)) in google_keys.iter().enumerate() {
            if *index != position + 1 {
                return Err(SettingsError::BackupInvalid);
            }
        }

        // Build one all-or-nothing vault transaction. Google slot keys replace the prior set
        // exactly; tombstoned/trailing slots are removed, the new marker is verified, and only
        // then is the legacy combined target retired.
        let mut changes: Vec<(
            crate::credentials::CredentialTarget,
            Option<zeroize::Zeroizing<Vec<u8>>>,
        )> = Vec::new();
        for (_, _, target, secret) in &staged {
            changes.push((target.clone(), Some(zeroize::Zeroizing::new(secret.to_vec()))));
        }
        if !google_keys.is_empty() {
            let marker = crate::credentials::CredentialTarget::google_keyset_marker();
            // The transient marker makes an interrupted restore fail closed instead of allowing
            // readers to treat a partly replaced slot set as authoritative.
            changes.push((
                marker.clone(),
                Some(zeroize::Zeroizing::new(b"KIRA_GOOGLE_KEYSET_RESTORE_PENDING_V1".to_vec())),
            ));
            for (index, (_, secret)) in google_keys.iter().enumerate() {
                let target = crate::credentials::CredentialTarget::google_key_slot(index + 1)
                    .map_err(|_| SettingsError::BackupInvalid)?;
                changes.push((target, Some(zeroize::Zeroizing::new(secret.to_vec()))));
            }
            for index in (google_keys.len() + 1)..=1024 {
                let target = crate::credentials::CredentialTarget::google_key_slot(index)
                    .map_err(|_| SettingsError::BackupInvalid)?;
                match vault.read(&target) {
                    Ok(_lease) => changes.push((target, None)),
                    Err(crate::credentials::CredentialVaultError::NotFound) => break,
                    Err(error) => return Err(map_credential_vault_error(error)),
                }
            }
            // Publish the authoritative marker only after every desired slot is verified.
            changes.push((
                marker,
                Some(zeroize::Zeroizing::new(b"KIRA_GOOGLE_KEYSET_V1".to_vec())),
            ));
            let legacy = crate::credentials::CredentialTarget::builtin(
                crate::credentials::BuiltinCredentialKind::Google,
            );
            changes.push((legacy, None));
        }

        // Snapshot all prior vault values before the first write. An unreadable entry aborts
        // without side effects, so rollback never has to guess at a previous value.
        let mut previous: Vec<Option<zeroize::Zeroizing<Vec<u8>>>> = Vec::with_capacity(changes.len());
        for (target, _) in &changes {
            previous.push(match vault.read(target) {
                Ok(lease) => Some(zeroize::Zeroizing::new(lease.as_bytes().to_vec())),
                Err(crate::credentials::CredentialVaultError::NotFound) => None,
                Err(error) => return Err(map_credential_vault_error(error)),
            });
        }

        // Phase 2: apply and read-back-verify every store/delete operation.
        for (index, (target, desired)) in changes.iter().enumerate() {
            let outcome = match desired {
                Some(secret) => {
                    let bytes = crate::credentials::SecretBytes::new(secret.to_vec()).map_err(|error| match error {
                        SecretBufferError::Empty => SettingsError::SecretProtection,
                        SecretBufferError::TooLarge => SettingsError::SecretTooLong,
                    });
                    bytes.and_then(|bytes| vault.store(target, bytes).map_err(map_credential_vault_error))
                        .and_then(|_| vault.read(target).map_err(map_credential_vault_error))
                        .and_then(|verified| {
                            if crate::secret_migration::constant_time_eq(verified.as_bytes(), secret) {
                                Ok(())
                            } else {
                                Err(SettingsError::SecretProtection)
                            }
                        })
                }
                None => vault.remove(target).map_err(map_credential_vault_error).and_then(|_| {
                    match vault.read(target) {
                        Err(crate::credentials::CredentialVaultError::NotFound) => Ok(()),
                        Ok(_) => Err(SettingsError::SecretProtection),
                        Err(error) => Err(map_credential_vault_error(error)),
                    }
                }),
            };
            if let Err(error) = outcome {
                let mut rollback_failed = false;
                for rollback in (0..=index).rev() {
                    let (restore_target, _) = &changes[rollback];
                    let restored = match &previous[rollback] {
                        Some(old) => crate::credentials::SecretBytes::new(old.to_vec())
                            .map_err(|_| SettingsError::SecretProtection)
                            .and_then(|bytes| vault.store(restore_target, bytes).map_err(map_credential_vault_error))
                            .and_then(|_| vault.read(restore_target).map_err(map_credential_vault_error))
                            .and_then(|lease| {
                                if crate::secret_migration::constant_time_eq(lease.as_bytes(), old) {
                                    Ok(())
                                } else {
                                    Err(SettingsError::SecretProtection)
                                }
                            }),
                        None => vault.remove(restore_target).map_err(map_credential_vault_error).and_then(|_| {
                            match vault.read(restore_target) {
                                Err(crate::credentials::CredentialVaultError::NotFound) => Ok(()),
                                Ok(_) => Err(SettingsError::SecretProtection),
                                Err(error) => Err(map_credential_vault_error(error)),
                            }
                        }),
                    };
                    if restored.is_err() {
                        rollback_failed = true;
                    }
                }
                return Err(if rollback_failed { SettingsError::SecretProtection } else { error });
            }
        }

        // Phase 3: commit all Settings journal changes once. A commit failure rolls back the
        // complete Vault transaction, including Google slots, marker, and legacy target.
        let committed = (|| -> Result<(), SettingsError> {
            let mut next = self.settings.clone();
            for (field, _, target, _) in &staged {
                next = crate::secret_migration::with_credential_entry_state(
                    &next,
                    field,
                    target,
                    crate::secret_migration::EntryState::Migrated,
                ).map_err(|_| SettingsError::CorruptDocument)?;
                write_path(&mut next, field, Value::String(String::new()))?;
            }
            if let Some(apply_mode) = google_apply_mode {
                let marker = crate::credentials::CredentialTarget::google_keyset_marker();
                next = crate::secret_migration::with_credential_entry_state(
                    &next,
                    "google_api_key",
                    &marker,
                    crate::secret_migration::EntryState::Migrated,
                ).map_err(|_| SettingsError::CorruptDocument)?;
                if read_path(&next, "google_api_key").is_some() {
                    write_path(&mut next, "google_api_key", Value::String(String::new()))?;
                }
                if read_path(&next, "providers.google.api_key").is_some() {
                    write_path(&mut next, "providers.google.api_key", Value::String(String::new()))?;
                }
                let _ = apply_mode;
            }
            self.persist(next)
        })();
        if let Err(error) = committed {
            let mut rollback_failed = false;
            for rollback in (0..changes.len()).rev() {
                let (restore_target, _) = &changes[rollback];
                let restored = match &previous[rollback] {
                    Some(old) => crate::credentials::SecretBytes::new(old.to_vec())
                        .map_err(|_| SettingsError::SecretProtection)
                        .and_then(|bytes| vault.store(restore_target, bytes).map_err(map_credential_vault_error))
                        .and_then(|_| vault.read(restore_target).map_err(map_credential_vault_error))
                        .and_then(|lease| {
                            if crate::secret_migration::constant_time_eq(lease.as_bytes(), old) {
                                Ok(())
                            } else {
                                Err(SettingsError::SecretProtection)
                            }
                        }),
                    None => vault.remove(restore_target).map_err(map_credential_vault_error).and_then(|_| {
                        match vault.read(restore_target) {
                            Err(crate::credentials::CredentialVaultError::NotFound) => Ok(()),
                            Ok(_) => Err(SettingsError::SecretProtection),
                            Err(error) => Err(map_credential_vault_error(error)),
                        }
                    }),
                };
                if restored.is_err() {
                    rollback_failed = true;
                }
            }
            return Err(if rollback_failed { SettingsError::SecretProtection } else { error });
        }
        for (field, apply_mode, _, _) in &staged {
            self.publish_change(field, None, *apply_mode);
        }
        if let Some(apply_mode) = google_apply_mode {
            self.publish_change("google_api_key", None, apply_mode);
        }
        Ok(staged.len() + google_keys.len())
    }

    /// SEC-004 / SEC-014: runs the legacy-credential journal through the one settings writer.
    /// Legacy ciphertext is never decrypted; entries without a vault value are preserved and
    /// marked for re-entry. Returns counts only.
    pub fn migrate_legacy_secrets(
        &mut self,
        vault: &dyn crate::credentials::CredentialVault,
    ) -> Result<crate::secret_migration::MigrationReport, SettingsError> {
        struct Doc<'a, R: SettingsRepository> {
            repository: &'a mut R,
            settings: &'a mut Value,
            revision: &'a mut u64,
            generation: &'a mut u64,
        }
        impl<R: SettingsRepository> crate::secret_migration::MigrationDocument for Doc<'_, R> {
            fn document(&self) -> &Value {
                self.settings
            }
            fn commit(&mut self, mut next: Value) -> Result<(), SettingsError> {
                let generation = self.generation
                    .checked_add(1)
                    .ok_or(SettingsError::Persistence)?;
                set_generation(&mut next, generation);
                let revision = self.repository.commit(*self.revision, &next)?;
                *self.settings = next;
                *self.revision = revision;
                *self.generation = generation;
                Ok(())
            }
        }
        let mut doc = Doc {
            repository: &mut self.repository,
            settings: &mut self.settings,
            revision: &mut self.revision,
            generation: &mut self.generation,
        };
        crate::secret_migration::run_migration(&mut doc, vault)
            .map_err(|_| SettingsError::Persistence)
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

    /// Persist the credential retirement tombstone and remove the OS-vault entry, but
    /// retain provider metadata until the route registry has durably removed its routes.
    pub fn retire_provider_credential(
        &mut self,
        provider_id: &str,
        vault: &dyn crate::credentials::CredentialVault,
    ) -> Result<bool, SettingsError> {
        if !valid_provider_id(provider_id) {
            return Err(SettingsError::InvalidProvider);
        }
        let provider_path = format!("providers.{provider_id}");
        if !read_path(&self.settings, &provider_path).is_some_and(Value::is_object) {
            return Ok(false);
        }
        self.set_secret_with_vault("provider_api_key", b"", Some(provider_id), vault)?;
        Ok(true)
    }

    /// Finalize a provider removal only after the external route registry committed its removal
    /// and the corresponding Credential Manager target is confirmed absent.
    pub fn finalize_provider_removal(
        &mut self,
        provider_id: &str,
        vault: &dyn crate::credentials::CredentialVault,
    ) -> Result<bool, SettingsError> {
        if !valid_provider_id(provider_id) {
            return Err(SettingsError::InvalidProvider);
        }
        let provider_path = format!("providers.{provider_id}");
        if !read_path(&self.settings, &provider_path).is_some_and(Value::is_object) {
            return Ok(false);
        }
        let field = format!("{provider_path}.api_key");
        if read_path(&self.settings, &field)
            .and_then(Value::as_str)
            .is_some_and(|value| !value.is_empty())
        {
            return Err(SettingsError::SecretProtection);
        }
        let target = crate::credentials::CredentialTarget::for_settings_field(&field)
            .map_err(|_| SettingsError::InvalidProvider)?;
        match vault.read(&target) {
            Err(crate::credentials::CredentialVaultError::NotFound) => {}
            Ok(_lease) => return Err(SettingsError::SecretProtection),
            Err(error) => return Err(map_credential_vault_error(error)),
        }
        if crate::secret_migration::credential_entry_state(&self.settings, &field)
            .map_err(|_| SettingsError::CorruptDocument)?
            == Some(crate::secret_migration::EntryState::Retiring)
        {
            return Err(SettingsError::SecretProtection);
        }

        let mut next = self.settings.clone();
        let removed = remove_path(&mut next, &provider_path)?;
        if removed {
            // The journal entry belongs to the credential, so it leaves in the same commit.
            drop_credential_journal_entry(&mut next, provider_id);
            self.persist(next)?;
        }
        Ok(removed)
    }

    /// SEC-020: provider ids that still have a credential journal entry but no provider metadata
    /// (and are not statically known). Detection only; no secret is read and no second provider
    /// registry is consulted: the Settings provider subtree stays the single metadata owner.
    pub fn orphaned_provider_credentials(&self) -> Vec<String> {
        let Some(entries) = self
            .settings
            .get(crate::secret_migration::JOURNAL_KEY)
            .and_then(|journal| journal.get("entries"))
            .and_then(Value::as_object)
        else {
            return Vec::new();
        };
        entries
            .keys()
            .filter_map(|key| key.strip_prefix("provider:"))
            .filter(|id| valid_provider_id(id))
            .filter(|id| *id != "google")
            .filter(|id| self.schema.resolve(&format!("providers.{id}.api_key")).is_none())
            .filter(|id| !read_path(&self.settings, &format!("providers.{id}")).is_some_and(Value::is_object))
            .map(str::to_owned)
            .collect()
    }

    /// SEC-020 startup reconciliation: remove each orphaned credential (idempotent vault delete),
    /// then drop its journal entry. A failure keeps the entry so the next start retries.
    pub fn reconcile_orphan_credentials(
        &mut self,
        vault: &dyn crate::credentials::CredentialVault,
    ) -> OrphanCredentialReport {
        let mut report = OrphanCredentialReport::default();
        for id in self.orphaned_provider_credentials() {
            let Ok(target) = crate::credentials::CredentialTarget::provider(&id) else {
                report.failed += 1;
                continue;
            };
            match vault.remove(&target) {
                Ok(()) | Err(crate::credentials::CredentialVaultError::NotFound) => {}
                Err(_) => {
                    report.failed += 1;
                    continue;
                }
            }
            let mut next = self.settings.clone();
            drop_credential_journal_entry(&mut next, &id);
            match self.persist(next) {
                Ok(()) => report.removed += 1,
                Err(_) => report.failed += 1,
            }
        }
        report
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

    /// Presence/readability of one stored secret, without exposing it (SEC-001).
    /// Empty or absent = `NotConfigured`; stored but not decryptable here = `Unreadable`.
    pub fn secret_state(&self, key: &str) -> SecretState {
        if crate::secret_migration::credential_entry_state(&self.settings, key)
            .ok()
            .flatten() == Some(crate::secret_migration::EntryState::NeedsReentry)
        {
            return SecretState::NeedsReentry;
        }
        let stored = read_path(&self.settings, key)
            .and_then(Value::as_str)
            .unwrap_or("");
        if stored.is_empty() {
            return SecretState::NotConfigured;
        }
        match self.read_protected_secret_lease(stored) {
            Ok(Ok(_lease)) => SecretState::Readable,
            Ok(Err(state)) => state,
            Err(_) => SecretState::Unreadable,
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
            generation: self.generation,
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
        if let Some(object) = imported.as_object_mut() {
            object.remove(SETTINGS_GENERATION_KEY);
            object.remove(crate::secret_migration::JOURNAL_KEY);
        }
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
        // Credential migration state is runtime-owned security metadata, not importable
        // settings. Preserve the active journal (especially delete tombstones) verbatim.
        if let Some(journal) = self.settings.get(crate::secret_migration::JOURNAL_KEY).cloned() {
            write_path(&mut imported, crate::secret_migration::JOURNAL_KEY, journal)?;
        }
        // Re-merge after restoring secrets because a malformed imported parent object may
        // have been replaced with a safe object while preserving existing credentials.
        merge_defaults(&mut imported, &self.schema.defaults);
        let _ = validate_known_settings(&mut imported, &self.schema, &mut warnings);
        set_schema_version(&mut imported, self.schema.version);
        set_generation(&mut imported, self.generation);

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
            generation: self.generation,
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
                if provider_id == "google" {
                    let spec = self.schema.resolve("google_api_key")
                        .filter(|spec| spec.sensitive)
                        .ok_or_else(|| SettingsError::UnknownKey("google_api_key".into()))?;
                    return Ok(("google_api_key".into(), spec.apply_mode));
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

    fn persist(&mut self, mut next: Value) -> Result<(), SettingsError> {
        let generation = self.generation.checked_add(1).ok_or(SettingsError::Persistence)?;
        set_generation(&mut next, generation);
        let revision = self.repository.commit(self.revision, &next)?;
        self.settings = next;
        self.revision = revision;
        self.generation = generation;
        Ok(())
    }

    fn publish_change(&self, key: &str, character_id: Option<String>, apply_mode: ApplyMode) {
        if let Some(events) = &self.events {
            events.publish(SettingsChanged {
                key: key.into(),
                character_id,
                apply_mode,
                generation: self.generation,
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
    pub generation: u64,
}

#[derive(Clone, Debug)]
pub struct SecretWriteResult {
    pub key: String,
    pub configured: bool,
    pub revision: u64,
    pub generation: u64,
}

#[derive(Clone, Debug)]
pub struct SettingsResetResult {
    pub key: Option<String>,
    pub group: Option<String>,
    pub reset: Vec<String>,
    pub revision: u64,
    pub generation: u64,
}

#[derive(Clone, Debug)]
pub struct SettingsImportResult {
    pub imported_keys: Vec<String>,
    pub revision: u64,
    pub generation: u64,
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
    BackupPassphrase,
    BackupInvalid,
    BackupNothingToExport,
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
            Self::BackupPassphrase => "backup passphrase is invalid",
            Self::BackupInvalid => "secret backup is invalid or could not be decrypted",
            Self::BackupNothingToExport => "no stored credentials to back up",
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
            | Self::UnsupportedSecretSetting | Self::SecretTooLong | Self::ResetTargetRequired | Self::UnknownGroup
            | Self::BackupPassphrase | Self::BackupInvalid | Self::BackupNothingToExport => "settings.invalid",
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
            | Self::UnsupportedSecretSetting | Self::SecretTooLong | Self::ResetTargetRequired | Self::UnknownGroup
            | Self::BackupPassphrase | Self::BackupInvalid | Self::BackupNothingToExport => "The settings request is invalid.",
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

/// Counts only: how many orphaned provider credentials were removed or left for a retry.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct OrphanCredentialReport {
    pub removed: usize,
    pub failed: usize,
}

fn drop_credential_journal_entry(settings: &mut Value, provider_id: &str) {
    if let Some(entries) = settings
        .get_mut(crate::secret_migration::JOURNAL_KEY)
        .and_then(|journal| journal.get_mut("entries"))
        .and_then(Value::as_object_mut)
    {
        entries.remove(&format!("provider:{provider_id}"));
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

/// Reserved top-level metadata: a monotonic commit counter persisted in the same atomic replace as
/// the document. It is not a setting: it is never in the catalog, public reads, exports or imports.
const SETTINGS_GENERATION_KEY: &str = "settings_generation";

fn read_generation(settings: &Value) -> u64 {
    settings.get(SETTINGS_GENERATION_KEY).and_then(Value::as_u64).unwrap_or(0)
}

fn set_generation(settings: &mut Value, generation: u64) {
    if let Some(object) = settings.as_object_mut() {
        object.insert(SETTINGS_GENERATION_KEY.into(), Value::from(generation));
    }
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
                    if current.starts_with("dpapi:") {
                        // SEC-014: retired legacy ciphertext is preserved verbatim for re-entry
                        // handling; it is never decrypted and never re-protected as plaintext.
                        return Ok(());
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
            12 => {}, // v12 -> v13 adds schema defaults; `merge_defaults` applies the new live input setting.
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
    use base64::Engine as _;
    use crate::credentials::CredentialVault as _;
    use std::sync::atomic::Ordering;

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

    fn stored_secret_matches<R, A>(
        service: &SettingsService<R, TestSecrets, A>,
        key: &str,
        expected: &[u8],
    ) -> bool
    where
        R: SettingsRepository,
        A: SettingsAuthorizer,
    {
        let Some(stored) = read_path(&service.settings, key).and_then(Value::as_str) else {
            return false;
        };
        TestSecrets
            .with_secret(stored, |bytes| bytes == expected)
            .expect("test-only secret comparison")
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
    fn secret_state_distinguishes_not_configured_readable_and_unreadable() {
        let mut service = open_service(MemoryRepository::default(), None);
        assert_eq!(service.secret_state("tavily_api_key"), SecretState::NotConfigured);
        service.set_secret("tavily_api_key", b"canary-state-credential", None).expect("store");
        assert_eq!(service.secret_state("tavily_api_key"), SecretState::Readable);
        // a ciphertext written under another Windows user is present but not decryptable here
        service.settings["tavily_api_key"] = Value::String("dpapi:AAAA".into());
        assert_eq!(service.secret_state("tavily_api_key"), SecretState::Unreadable);

        // A legacy ciphertext may decrypt but exceed the bounded request-lease contract.
        let oversized = vec![b'x'; crate::credentials::MAX_CREDENTIAL_BYTES + 1];
        let protected_oversized = TestSecrets.protect(&oversized).expect("protect oversized legacy value");
        service.settings["tavily_api_key"] = Value::String(protected_oversized);
        assert_eq!(service.secret_state("tavily_api_key"), SecretState::Unreadable);
        assert_eq!(
            service.get("tavily_api_key", None).expect("bounded secret status"),
            serde_json::json!({"configured": false})
        );

        service.set_secret("tavily_api_key", b"", None).expect("clear");
        assert_eq!(service.secret_state("tavily_api_key"), SecretState::NotConfigured);
        assert_eq!(service.secret_state("no.such.key"), SecretState::NotConfigured);
    }

    #[derive(Default)]
    struct MapVault(
        std::sync::Mutex<BTreeMap<String, Vec<u8>>>,
        std::sync::atomic::AtomicBool,
    );
    impl crate::credentials::CredentialVault for MapVault {
        fn store(
            &self,
            target: &crate::credentials::CredentialTarget,
            secret: crate::credentials::SecretBytes,
        ) -> Result<(), crate::credentials::CredentialVaultError> {
            self.0.lock().expect("vault").insert(target.as_str().into(), secret.as_bytes().to_vec());
            Ok(())
        }
        fn read(
            &self,
            target: &crate::credentials::CredentialTarget,
        ) -> Result<crate::credentials::SecretLease, crate::credentials::CredentialVaultError> {
            let bytes = self.0.lock().expect("vault").get(target.as_str()).cloned()
                .ok_or(crate::credentials::CredentialVaultError::NotFound)?;
            crate::credentials::SecretLease::new(bytes)
                .map_err(|_| crate::credentials::CredentialVaultError::Unreadable)
        }
        fn remove(
            &self,
            target: &crate::credentials::CredentialTarget,
        ) -> Result<(), crate::credentials::CredentialVaultError> {
            if self.1.load(std::sync::atomic::Ordering::SeqCst) {
                return Err(crate::credentials::CredentialVaultError::Unavailable);
            }
            self.0.lock().expect("vault").remove(target.as_str());
            Ok(())
        }
    }

    const FAST_BACKUP_COST: crate::secret_backup::KdfCost =
        crate::secret_backup::KdfCost { memory_kib: 19_456, passes: 2, lanes: 1 };
    const BACKUP_PASSPHRASE: &[u8] = b"a long backup passphrase";

    struct FailingStoreVault {
        inner: MapVault,
        failing_target: &'static str,
    }
    impl crate::credentials::CredentialVault for FailingStoreVault {
        fn store(
            &self,
            target: &crate::credentials::CredentialTarget,
            secret: crate::credentials::SecretBytes,
        ) -> Result<(), crate::credentials::CredentialVaultError> {
            if target.as_str() == self.failing_target {
                return Err(crate::credentials::CredentialVaultError::Unavailable);
            }
            self.inner.store(target, secret)
        }
        fn read(
            &self,
            target: &crate::credentials::CredentialTarget,
        ) -> Result<crate::credentials::SecretLease, crate::credentials::CredentialVaultError> {
            self.inner.read(target)
        }
        fn remove(
            &self,
            target: &crate::credentials::CredentialTarget,
        ) -> Result<(), crate::credentials::CredentialVaultError> {
            self.inner.remove(target)
        }
    }

    fn vault_bytes(vault: &MapVault, target: &str) -> Option<Vec<u8>> {
        vault.0.lock().expect("vault").get(target).cloned()
    }

    fn backup_source() -> (SettingsService<MemoryRepository, TestSecrets, AllowAll>, MapVault, Vec<u8>) {
        let mut source = open_service(MemoryRepository::default(), None);
        let vault = MapVault::default();
        source.register_provider("custom-live").unwrap();
        source.set_secret_with_vault("provider_api_key", b"canary-provider-key", Some("custom-live"), &vault).unwrap();
        source.set_secret_with_vault("tavily_api_key", "canary-tavily-\u{00e9}".as_bytes(), None, &vault).unwrap();
        let backup = source
            .export_secret_backup_with_cost(BACKUP_PASSPHRASE, &vault, FAST_BACKUP_COST)
            .expect("export");
        (source, vault, backup)
    }

    #[test]
    fn secret_backup_round_trips_into_a_fresh_vault_and_leaks_nothing() {
        let (_source, _vault, backup) = backup_source();
        let text = String::from_utf8(backup.clone()).unwrap();
        assert!(!text.contains("canary") && !text.contains("custom-live"));

        let mut target = open_service(MemoryRepository::default(), None);
        target.register_provider("custom-live").unwrap();
        let vault = MapVault::default();
        let before = target.revision();
        assert_eq!(target.import_secret_backup(&backup, BACKUP_PASSPHRASE, &vault), Ok(2));
        assert!(target.revision() > before);
        assert_eq!(vault_bytes(&vault, "kira:provider:custom-live").unwrap(), b"canary-provider-key");
        assert_eq!(vault_bytes(&vault, "kira:tavily").unwrap(), "canary-tavily-\u{00e9}".as_bytes());
        let document = serde_json::to_string(&target.settings).unwrap();
        assert!(!document.contains("canary"), "no plaintext in the Settings document");
        assert!(!document.contains("backup passphrase"), "passphrase is never persisted");
    }

    #[test]
    fn secret_backup_rejects_wrong_passphrase_and_tampering_without_touching_state() {
        let (_source, _vault, backup) = backup_source();
        let mut target = open_service(MemoryRepository::default(), None);
        target.register_provider("custom-live").unwrap();
        let vault = MapVault::default();
        let revision = target.revision();
        assert_eq!(
            target.import_secret_backup(&backup, b"wrong passphrase here", &vault),
            Err(SettingsError::BackupInvalid)
        );
        assert_eq!(target.import_secret_backup(&backup, b"short", &vault), Err(SettingsError::BackupPassphrase));
        let mut tampered = backup.clone();
        let position = tampered.len() / 2;
        tampered[position] = if tampered[position] == b'A' { b'B' } else { b'A' };
        assert!(target.import_secret_backup(&tampered, BACKUP_PASSPHRASE, &vault).is_err());
        assert!(vault.0.lock().unwrap().is_empty());
        assert_eq!(target.revision(), revision);
    }

    #[test]
    fn secret_backup_with_an_unknown_identity_commits_nothing() {
        let (_source, _vault, backup) = backup_source();
        let mut target = open_service(MemoryRepository::default(), None); // custom-live not registered
        let vault = MapVault::default();
        let revision = target.revision();
        assert_eq!(
            target.import_secret_backup(&backup, BACKUP_PASSPHRASE, &vault),
            Err(SettingsError::BackupInvalid)
        );
        assert!(vault.0.lock().unwrap().is_empty(), "valid entries are not partially applied");
        assert_eq!(target.revision(), revision);
    }

    #[test]
    fn secret_backup_vault_failure_rolls_back_every_entry() {
        let (_source, _vault, backup) = backup_source();
        let mut target = open_service(MemoryRepository::default(), None);
        target.register_provider("custom-live").unwrap();
        let vault = FailingStoreVault {
            inner: MapVault::default(),
            failing_target: "kira:provider:custom-live",
        };
        vault.inner.0.lock().unwrap().insert("kira:tavily".into(), b"pre-existing".to_vec());
        let revision = target.revision();
        let error = target.import_secret_backup(&backup, BACKUP_PASSPHRASE, &vault).unwrap_err();
        assert_eq!(error, SettingsError::SecretVaultUnavailable);
        let state = vault.inner.0.lock().unwrap();
        assert_eq!(state.len(), 1, "new provider entry removed again");
        assert_eq!(state.get("kira:tavily").map(Vec::as_slice), Some(&b"pre-existing"[..]));
        assert_eq!(target.revision(), revision);
    }

    #[test]
    fn secret_backup_export_requires_something_to_export() {
        let service = open_service(MemoryRepository::default(), None);
        assert_eq!(
            service.export_secret_backup_with_cost(BACKUP_PASSPHRASE, &MapVault::default(), FAST_BACKUP_COST),
            Err(SettingsError::BackupNothingToExport)
        );
    }

    #[test]
    fn secret_backup_errors_never_echo_secret_material() {
        for error in [SettingsError::BackupInvalid, SettingsError::BackupPassphrase, SettingsError::BackupNothingToExport] {
            let rendered = format!("{error} {error:?}");
            assert!(!rendered.contains("canary"));
            assert_eq!(IntoEnvelope::code(&error), "settings.invalid");
        }
    }

    #[test]
    fn builtin_google_credential_uses_the_vault_without_custom_provider_metadata() {
        let mut service = open_service(MemoryRepository::default(), None);
        let vault = MapVault::default();
        let result = service
            .set_secret_with_vault("provider_api_key", b"google-canary-key", Some("google"), &vault)
            .expect("store built-in Google credential");

        assert_eq!(result.key, "google_api_key");
        assert!(result.configured);
        assert!(read_path(&service.settings, "providers.google").is_none(),
            "the built-in provider must not be registered as a custom provider");
        assert_eq!(service.settings["google_api_key"], "");
        assert_eq!(
            crate::secret_migration::credential_entry_state(&service.settings, "google_api_key")
                .expect("Google credential journal"),
            Some(crate::secret_migration::EntryState::Migrated)
        );
        let target = crate::credentials::CredentialTarget::for_settings_field("google_api_key")
            .expect("Google vault target");
        assert_eq!(vault.read(&target).expect("Google credential read-back").as_bytes(), b"google-canary-key");
        assert!(!service.settings.to_string().contains("google-canary-key"));
        assert!(service.orphaned_provider_credentials().is_empty(),
            "the built-in Google credential is not an orphan without custom-provider metadata");

        service.set_secret_with_vault("provider_api_key", b"", Some("google"), &vault)
            .expect("retire built-in Google credential");
        assert_eq!(vault.read(&target).unwrap_err(), crate::credentials::CredentialVaultError::NotFound);
        assert!(service.orphaned_provider_credentials().is_empty(),
            "the built-in Google target must never be classified as a custom-provider orphan");
    }

    #[test]
    fn clearing_legacy_google_credential_retires_both_fields_and_never_requeues_it() {
        let mut service = open_service(MemoryRepository::default(), None);
        service.settings["providers"]["google"] = serde_json::json!({
            "api_key": "dpapi:legacy-google-key"
        });
        let vault = MapVault::default();

        let migration = service.migrate_legacy_secrets(&vault).expect("mark legacy Google key");
        assert_eq!(migration.needs_reentry, 1);
        assert_eq!(
            crate::secret_migration::credential_entry_state(&service.settings, "google_api_key")
                .expect("Google journal"),
            Some(crate::secret_migration::EntryState::NeedsReentry)
        );

        let cleared = service
            .set_secret_with_vault("provider_api_key", b"", Some("google"), &vault)
            .expect("clear legacy Google key");
        assert!(!cleared.configured);
        assert_eq!(service.settings["google_api_key"], "");
        assert_eq!(service.settings["providers"]["google"]["api_key"], "");
        assert_eq!(
            crate::secret_migration::credential_entry_state(&service.settings, "google_api_key")
                .expect("completed Google journal"),
            Some(crate::secret_migration::EntryState::Migrated)
        );
        let target = crate::credentials::CredentialTarget::for_settings_field("google_api_key")
            .expect("Google target");
        assert_eq!(
            vault.read(&target).unwrap_err(),
            crate::credentials::CredentialVaultError::NotFound
        );

        let second_migration = service.migrate_legacy_secrets(&vault).expect("idempotent migration");
        assert_eq!(second_migration.needs_reentry, 0);
        assert_eq!(
            crate::secret_migration::credential_entry_state(&service.settings, "google_api_key")
                .expect("Google journal remains complete"),
            Some(crate::secret_migration::EntryState::Migrated)
        );
    }

    #[test]
    fn secret_backup_round_trips_google_slots_and_replaces_the_previous_keyset() {
        let source = open_service(MemoryRepository::default(), None);
        let source_vault = MapVault::default();
        let marker = crate::credentials::CredentialTarget::google_keyset_marker();
        let first = crate::credentials::CredentialTarget::google_key_slot(1).unwrap();
        let second = crate::credentials::CredentialTarget::google_key_slot(2).unwrap();
        source_vault.0.lock().unwrap().insert(marker.as_str().into(), b"KIRA_GOOGLE_KEYSET_V1".to_vec());
        source_vault.0.lock().unwrap().insert(first.as_str().into(), b"google-key-one".to_vec());
        // A leading # is the persisted disabled-key state and must survive export/import.
        source_vault.0.lock().unwrap().insert(second.as_str().into(), b"#google-key-two".to_vec());

        let backup = source.export_secret_backup_with_cost(BACKUP_PASSPHRASE, &source_vault, FAST_BACKUP_COST)
            .expect("export Google keyset");
        let opened = crate::secret_backup::open(&backup, BACKUP_PASSPHRASE).expect("inspect encrypted entries");
        assert_eq!(
            opened.iter().map(|entry| entry.field.as_str()).collect::<Vec<_>>(),
            vec!["google_api_key.slot.0001", "google_api_key.slot.0002"]
        );
        assert_eq!(opened[1].secret.as_slice(), b"#google-key-two");
        let encoded = String::from_utf8(backup.clone()).unwrap();
        assert!(!encoded.contains("google-key-one") && !encoded.contains("google-key-two"));
        assert!(!encoded.contains("google_api_key.slot"));

        let mut target = open_service(MemoryRepository::default(), None);
        let target_vault = MapVault::default();
        let old_marker = crate::credentials::CredentialTarget::google_keyset_marker();
        let old_first = crate::credentials::CredentialTarget::google_key_slot(1).unwrap();
        let old_second = crate::credentials::CredentialTarget::google_key_slot(2).unwrap();
        let stale_third = crate::credentials::CredentialTarget::google_key_slot(3).unwrap();
        let legacy = crate::credentials::CredentialTarget::builtin(crate::credentials::BuiltinCredentialKind::Google);
        {
            let mut values = target_vault.0.lock().unwrap();
            values.insert(old_marker.as_str().into(), b"KIRA_GOOGLE_KEYSET_V1".to_vec());
            values.insert(old_first.as_str().into(), b"old-first".to_vec());
            values.insert(old_second.as_str().into(), b"old-second".to_vec());
            values.insert(stale_third.as_str().into(), b"stale-third".to_vec());
            values.insert(legacy.as_str().into(), b"stale-legacy".to_vec());
        }
        assert_eq!(target.import_secret_backup(&backup, BACKUP_PASSPHRASE, &target_vault), Ok(2));
        assert_eq!(vault_bytes(&target_vault, old_first.as_str()), Some(b"google-key-one".to_vec()));
        assert_eq!(vault_bytes(&target_vault, old_second.as_str()), Some(b"#google-key-two".to_vec()));
        assert_eq!(vault_bytes(&target_vault, stale_third.as_str()), None);
        assert_eq!(vault_bytes(&target_vault, legacy.as_str()), None);
        assert_eq!(vault_bytes(&target_vault, old_marker.as_str()), Some(b"KIRA_GOOGLE_KEYSET_V1".to_vec()));
        assert_eq!(
            crate::secret_migration::credential_entry_state(&target.settings, "google_api_key").unwrap(),
            Some(crate::secret_migration::EntryState::Migrated)
        );
        assert!(!target.settings.to_string().contains("google-key-one"));
        assert!(!target.settings.to_string().contains("google-key-two"));
    }

    #[test]
    fn secret_backup_imports_legacy_google_field_as_a_slot_keyset() {
        let legacy = crate::secret_backup::BackupEntry {
            field: "providers.google.api_key".into(),
            secret: zeroize::Zeroizing::new(b"legacy-google-one\n#legacy-google-two".to_vec()),
        };
        let backup = crate::secret_backup::seal(&[legacy], BACKUP_PASSPHRASE, FAST_BACKUP_COST)
            .expect("seal legacy version-1 Google entry");
        let mut target = open_service(MemoryRepository::default(), None);
        let vault = MapVault::default();

        assert_eq!(target.import_secret_backup(&backup, BACKUP_PASSPHRASE, &vault), Ok(2));
        let first = crate::credentials::CredentialTarget::google_key_slot(1).unwrap();
        let second = crate::credentials::CredentialTarget::google_key_slot(2).unwrap();
        let marker = crate::credentials::CredentialTarget::google_keyset_marker();
        assert_eq!(vault_bytes(&vault, first.as_str()), Some(b"legacy-google-one".to_vec()));
        assert_eq!(vault_bytes(&vault, second.as_str()), Some(b"#legacy-google-two".to_vec()));
        assert_eq!(vault_bytes(&vault, marker.as_str()), Some(b"KIRA_GOOGLE_KEYSET_V1".to_vec()));
        assert!(read_path(&target.settings, "providers.google").is_none());
    }

    #[test]
    fn secret_backup_google_slot_failure_rolls_back_the_entire_keyset() {
        let source = open_service(MemoryRepository::default(), None);
        let source_vault = MapVault::default();
        let marker = crate::credentials::CredentialTarget::google_keyset_marker();
        let first = crate::credentials::CredentialTarget::google_key_slot(1).unwrap();
        let second = crate::credentials::CredentialTarget::google_key_slot(2).unwrap();
        {
            let mut values = source_vault.0.lock().unwrap();
            values.insert(marker.as_str().into(), b"KIRA_GOOGLE_KEYSET_V1".to_vec());
            values.insert(first.as_str().into(), b"replacement-one".to_vec());
            values.insert(second.as_str().into(), b"replacement-two".to_vec());
        }
        let backup = source.export_secret_backup_with_cost(BACKUP_PASSPHRASE, &source_vault, FAST_BACKUP_COST)
            .expect("export replacement Google keys");

        let mut target = open_service(MemoryRepository::default(), None);
        let old_vault = MapVault::default();
        old_vault.0.lock().unwrap().insert(first.as_str().into(), b"previous-one".to_vec());
        // Fail after the temporary marker and first slot were written. Rollback must restore
        // the previous slot and remove the transient marker, without creating slot two.
        let failing = FailingStoreVault {
            inner: old_vault,
            failing_target: "kira:provider:google:key:0002",
        };
        let revision = target.revision();
        assert_eq!(
            target.import_secret_backup(&backup, BACKUP_PASSPHRASE, &failing),
            Err(SettingsError::SecretVaultUnavailable)
        );
        assert_eq!(vault_bytes(&failing.inner, first.as_str()), Some(b"previous-one".to_vec()));
        assert_eq!(vault_bytes(&failing.inner, second.as_str()), None);
        assert_eq!(vault_bytes(&failing.inner, marker.as_str()), None);
        assert_eq!(target.revision(), revision);
    }

    #[test]
    fn vault_secret_writes_do_not_persist_new_ciphertext() {
        let mut service = open_service(MemoryRepository::default(), None);
        let vault = MapVault::default();
        let result = service
            .set_secret_with_vault("tavily_api_key", b"vault-owned-canary", None, &vault)
            .expect("write credential to OS vault");

        assert!(result.configured);
        assert_eq!(service.settings["tavily_api_key"], "");
        assert_eq!(
            crate::secret_migration::credential_entry_state(&service.settings, "tavily_api_key")
                .expect("journal state"),
            Some(crate::secret_migration::EntryState::Migrated)
        );
        let target = crate::credentials::CredentialTarget::for_settings_field("tavily_api_key")
            .expect("Tavily target");
        assert_eq!(vault.read(&target).expect("vault read").as_bytes(), b"vault-owned-canary");
        assert!(
            !service.settings.to_string().contains("vault-owned-canary"),
            "new credential material must never enter settings.json"
        );
    }

    #[test]
    fn vault_secret_clear_uses_a_durable_retirement_tombstone() {
        let mut service = open_service(MemoryRepository::default(), None);
        let vault = MapVault::default();
        service
            .set_secret_with_vault("tavily_api_key", b"delete-me", None, &vault)
            .expect("store initial credential");

        vault.1.store(true, std::sync::atomic::Ordering::SeqCst);
        assert_eq!(
            service.set_secret_with_vault("tavily_api_key", b"", None, &vault).err(),
            Some(SettingsError::SecretVaultUnavailable)
        );
        assert_eq!(
            crate::secret_migration::credential_entry_state(&service.settings, "tavily_api_key")
                .expect("retirement journal"),
            Some(crate::secret_migration::EntryState::Retiring)
        );
        assert_eq!(service.settings["tavily_api_key"], "");

        // Startup migration retries the idempotent delete and completes the tombstone.
        vault.1.store(false, std::sync::atomic::Ordering::SeqCst);
        let report = service
            .migrate_legacy_secrets(&vault)
            .expect("resume retirement");
        assert_eq!(report.migrated, 1);
        assert_eq!(
            crate::secret_migration::credential_entry_state(&service.settings, "tavily_api_key")
                .expect("completed journal"),
            Some(crate::secret_migration::EntryState::Migrated)
        );
        let target = crate::credentials::CredentialTarget::for_settings_field("tavily_api_key")
            .expect("Tavily target");
        assert_eq!(
            vault.read(&target).unwrap_err(),
            crate::credentials::CredentialVaultError::NotFound
        );
    }

    #[test]
    fn migrate_legacy_secrets_never_decrypts_and_preserves_legacy_for_reentry() {
        let fail = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let repository = MemoryRepository { fail_commits: Some(fail.clone()), ..MemoryRepository::default() };
        let mut service = open_service(repository, None);
        service.settings["tavily_api_key"] = Value::String("dpapi:AAAA".into());
        let vault = MapVault::default();

        fail.store(true, std::sync::atomic::Ordering::SeqCst);
        let before = service.settings.clone();
        assert_eq!(service.migrate_legacy_secrets(&vault).err(), Some(SettingsError::Persistence));
        assert_eq!(service.settings, before, "failed commit leaves the document and legacy field intact");

        fail.store(false, std::sync::atomic::Ordering::SeqCst);
        let report = service.migrate_legacy_secrets(&vault).expect("run");
        assert_eq!(report.needs_reentry, 1);
        assert_eq!(service.settings["tavily_api_key"], "dpapi:AAAA", "legacy data is never deleted");
        assert_eq!(
            service.settings[crate::secret_migration::JOURNAL_KEY]["entries"]["tavily"]["state"],
            "needs_reentry"
        );
        assert!(vault.0.lock().expect("vault").is_empty());
        let repository = std::mem::take(&mut service.repository);
        let reopened = open_service(repository, None);
        assert_eq!(reopened.settings["tavily_api_key"], "dpapi:AAAA", "ciphertext survives reopen");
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
        assert!(published.iter().all(|event| event.generation == service.generation()));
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
    fn generated_schema_projection_matches_v13_sensitive_and_default_contracts() {
        let generated = include_str!("../settings_schema_v13.json");
        let schema = SettingsSchema::from_json(generated).expect("generated v13 schema");

        assert_eq!(schema.version(), CURRENT_SETTINGS_SCHEMA_VERSION);
        assert_eq!(
            read_path(&schema.defaults, "network_policy").and_then(Value::as_str),
            Some("cloud_permitted")
        );
        for key in [
            "tavily_api_key",
            "google_api_key",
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
    fn desktop_pointer_tolerance_is_a_live_bounded_global_setting() {
        let schema = SettingsSchema::current().expect("current settings schema");
        let spec = schema.resolve("desktop_pointer_tolerance_px").expect("desktop takeover tolerance");
        assert_eq!(spec.value_type, SettingValueType::Integer);
        assert_eq!(spec.default, Value::from(8));
        assert_eq!(spec.scope, SettingScope::Global);
        assert_eq!(spec.minimum, Some(2.0));
        assert_eq!(spec.maximum, Some(32.0));
        assert_eq!(spec.apply_mode, ApplyMode::Live);
        assert!(spec.validate(&Value::from(2)).is_ok());
        assert!(spec.validate(&Value::from(32)).is_ok());
        assert!(spec.validate(&Value::from(1)).is_err());
        assert!(spec.validate(&Value::from(33)).is_err());
    }

    #[test]
    fn v12_settings_gain_the_default_takeover_tolerance_during_migration() {
        let schema = SettingsSchema::current().expect("current settings schema");
        let mut settings = serde_json::json!({
            "settings_version": 12,
            "desktop_vision_enabled": true,
            "custom_extension": {"preserve": true}
        });
        migrate_settings(&mut settings, 12, &schema, &mut Vec::new()).expect("v12 migration");
        merge_defaults(&mut settings, &schema.defaults);
        assert_eq!(settings["settings_version"], 13);
        assert_eq!(settings["desktop_pointer_tolerance_px"], 8);
        assert_eq!(settings["desktop_vision_enabled"], true);
        assert_eq!(settings["custom_extension"]["preserve"], true);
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
        let schema = SettingsSchema::from_json(include_str!("../settings_schema_v13.json")).unwrap();
        let mut warnings = Vec::new();
        migrate_settings(&mut settings, 11, &schema, &mut warnings).unwrap();
        assert!(settings.get("character_tts_profiles").is_none());
        assert_eq!(settings["character_voice"]["ren"]["voice_id"], "keep");
        assert_eq!(settings["character_voice"]["ren"]["rate"], 5);
        assert_eq!(settings["character_voice"]["mika"]["voice_id"], "mika-voice");
    }

    fn schema() -> SettingsSchema {
        let defaults = serde_json::json!({
            "settings_version": 13,
            "enabled": true,
            "temperature": 0.7,
            "character_notes": {},
            "tavily_api_key": "",
            "google_api_key": "",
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
        SettingsSchema::new(13, defaults, vec![
            spec("enabled", SettingValueType::Boolean, true.into(), SettingScope::Global, "preferences", false),
            temperature,
            spec("character_notes", SettingValueType::String, "".into(), SettingScope::Character, "characters", false),
            spec("tavily_api_key", SettingValueType::String, "".into(), SettingScope::Global, "connections", true),
            spec("google_api_key", SettingValueType::String, "".into(), SettingScope::Global, "connections", true),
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
        assert!(
            stored_secret_matches(&service, "tavily_api_key", b"legacy-secret")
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
        assert!(stored_secret_matches(&service, "providers.runtime-custom.api_key", b"runtime-token"));
        assert!(service.remove_provider("runtime-custom").unwrap());
        assert!(!service.remove_provider("runtime-custom").unwrap());
        assert_eq!(
            service.secret_state("providers.runtime-custom.api_key"),
            SecretState::NotConfigured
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

        let secret_matches = stored_secret_matches(&service, key, b"runtime-token");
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
    fn every_legacy_schema_version_migrates_to_v13_without_losing_unknown_data() {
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
        let mut future = serde_json::json!({"settings_version": 14});
        assert_eq!(
            migrate_settings(&mut future, 14, &schema(), &mut Vec::new()),
            Err(SettingsError::FutureSchema(14))
        );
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
        assert_eq!(old["settings_version"], 13);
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
                    generation: service.generation(),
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
        assert_eq!(events[0].generation, service.generation());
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
    fn setting_an_identical_value_is_a_noop() {
        let log = Arc::new(ChangeLog::default());
        let sink: Arc<dyn SettingsChangeSink> = log.clone();
        let mut service = open_service(MemoryRepository::default(), Some(sink));
        let current = service.get("enabled", None).expect("current value");
        let revision = service.revision();

        let result = service.set("enabled", current.clone(), None).expect("identical set");

        assert_eq!(result.value, current);
        assert_eq!(result.revision, revision);
        assert_eq!(service.revision(), revision);
        assert!(log.0.lock().expect("event log").is_empty());

        let changed = Value::Bool(!current.as_bool().expect("boolean setting"));
        service.set("enabled", changed, None).expect("real change");
        assert_ne!(service.revision(), revision);
        assert_eq!(log.0.lock().expect("event log").len(), 1);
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
    fn generation_counts_commits_ignores_noops_and_is_reserved_metadata() {
        let mut service = open_service(MemoryRepository::default(), None);
        let start = service.generation();
        let current = service.get("enabled", None).expect("value");
        service.set("enabled", current.clone(), None).expect("identical");
        assert_eq!(service.generation(), start, "a no-op is not a commit");
        service.set("enabled", Value::Bool(!current.as_bool().expect("bool")), None).expect("change");
        assert_eq!(service.generation(), start + 1);
        assert!(service.get("settings_generation", None).is_err(), "reserved metadata is not a setting");
        assert!(!service.export().to_string().contains("settings_generation"));
    }

    #[test]
    fn import_cannot_reset_or_lower_the_generation() {
        let mut service = open_service(MemoryRepository::default(), None);
        let current = service.get("enabled", None).expect("value");
        service.set("enabled", Value::Bool(!current.as_bool().expect("bool")), None).expect("first");
        service.set("enabled", current.clone(), None).expect("second");
        let before = service.generation();
        let mut document = service.export();
        document["settings"]["enabled"] = Value::Bool(!current.as_bool().expect("bool"));
        document["settings"]["settings_generation"] = Value::from(0);
        service.import(&document).expect("import");
        assert_eq!(service.generation(), before + 1, "an import is one commit and never lowers the counter");
    }

    #[test]
    fn failed_commit_keeps_the_generation_and_publishes_nothing() {
        let fail_commits = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let repository = MemoryRepository { fail_commits: Some(Arc::clone(&fail_commits)), ..MemoryRepository::default() };
        let log = Arc::new(ChangeLog::default());
        let events: Arc<dyn SettingsChangeSink> = log.clone();
        let mut service = open_service(repository, Some(events));
        let generation = service.generation();
        let current = service.get("enabled", None).expect("value");
        fail_commits.store(true, Ordering::SeqCst);
        assert!(service.set("enabled", Value::Bool(!current.as_bool().expect("bool")), None).is_err());
        assert_eq!(service.generation(), generation);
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
        assert!(
            stored_secret_matches(&service, "tavily_api_key", b"keep-this-secret")
        );
        assert!(
            stored_secret_matches(&service, "providers.custom-demo.api_key", b"keep-provider-secret")
        );
        assert!(!service.export().to_string().contains("attacker-secret"));
    }

    #[test]
    fn export_hides_and_import_cannot_replace_the_credential_migration_journal() {
        let mut service = open_service(MemoryRepository::default(), None);
        let vault = MapVault::default();
        service
            .set_secret_with_vault("tavily_api_key", b"vault-owned-secret", None, &vault)
            .expect("store Vault credential");
        let current_journal = service.settings[crate::secret_migration::JOURNAL_KEY].clone();

        let mut document = service.export();
        assert!(
            document["settings"].get(crate::secret_migration::JOURNAL_KEY).is_none(),
            "migration journal is internal runtime metadata"
        );
        document["settings"]["enabled"] = Value::Bool(false);
        document["settings"][crate::secret_migration::JOURNAL_KEY] = serde_json::json!({
            "version": 1,
            "entries": {
                "tavily": {
                    "target": "kira:tavily",
                    "state": "retiring"
                }
            }
        });

        service.import(&document).expect("safe import");
        assert_eq!(
            service.settings[crate::secret_migration::JOURNAL_KEY],
            current_journal,
            "untrusted import must not forge, remove or downgrade a credential tombstone"
        );
        assert_eq!(
            vault.read(
                &crate::credentials::CredentialTarget::for_settings_field("tavily_api_key")
                    .expect("Tavily target")
            ).expect("Vault remains configured").as_bytes(),
            b"vault-owned-secret"
        );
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

    // ---- SEC-020: credential lifecycle failure matrix, retry, orphans ----

    fn provider_journal_state(
        service: &SettingsService<MemoryRepository, TestSecrets, AllowAll>,
        provider_id: &str,
    ) -> Option<crate::secret_migration::EntryState> {
        crate::secret_migration::credential_entry_state(
            &service.settings,
            &format!("providers.{provider_id}.api_key"),
        )
        .expect("journal")
    }

    fn provider_target(id: &str) -> crate::credentials::CredentialTarget {
        crate::credentials::CredentialTarget::provider(id).expect("provider target")
    }

    #[test]
    fn provider_removal_failure_matrix_keeps_metadata_and_converges_on_retry() {
        let fail_commits = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let mut service = open_service(
            MemoryRepository { fail_commits: Some(fail_commits.clone()), ..MemoryRepository::default() },
            None,
        );
        let vault = MapVault::default();
        service.register_provider("custom-demo").unwrap();
        service
            .set_secret_with_vault("provider_api_key", b"canary-provider", Some("custom-demo"), &vault)
            .unwrap();
        let metadata = |service: &SettingsService<MemoryRepository, TestSecrets, AllowAll>| {
            read_path(&service.settings, "providers.custom-demo").is_some_and(Value::is_object)
        };

        // 1. Tombstone commit fails: nothing changed, credential still in the vault.
        fail_commits.store(true, std::sync::atomic::Ordering::SeqCst);
        assert_eq!(
            service.retire_provider_credential("custom-demo", &vault).err(),
            Some(SettingsError::Persistence)
        );
        fail_commits.store(false, std::sync::atomic::Ordering::SeqCst);
        assert!(metadata(&service));
        assert!(vault.read(&provider_target("custom-demo")).is_ok());

        // 2. Vault delete fails after the durable tombstone: metadata retained, finalize refuses.
        vault.1.store(true, std::sync::atomic::Ordering::SeqCst);
        assert_eq!(
            service.retire_provider_credential("custom-demo", &vault).err(),
            Some(SettingsError::SecretVaultUnavailable)
        );
        assert!(metadata(&service));
        assert_eq!(
            provider_journal_state(&service, "custom-demo"),
            Some(crate::secret_migration::EntryState::Retiring)
        );
        assert!(service.finalize_provider_removal("custom-demo", &vault).is_err());
        assert!(metadata(&service));

        // 3. Retry after the vault recovers: idempotent retire, then finalize commit failure.
        vault.1.store(false, std::sync::atomic::Ordering::SeqCst);
        assert!(service.retire_provider_credential("custom-demo", &vault).unwrap());
        assert!(service.retire_provider_credential("custom-demo", &vault).unwrap());
        assert!(vault.read(&provider_target("custom-demo")).is_err());
        fail_commits.store(true, std::sync::atomic::Ordering::SeqCst);
        assert_eq!(
            service.finalize_provider_removal("custom-demo", &vault).err(),
            Some(SettingsError::Persistence)
        );
        fail_commits.store(false, std::sync::atomic::Ordering::SeqCst);
        assert!(metadata(&service));

        // 4. Final retry converges; the journal entry leaves with the metadata; repeats are no-ops.
        assert!(service.finalize_provider_removal("custom-demo", &vault).unwrap());
        assert!(!metadata(&service));
        assert_eq!(provider_journal_state(&service, "custom-demo"), None);
        assert!(!service.finalize_provider_removal("custom-demo", &vault).unwrap());
        assert!(!service.retire_provider_credential("custom-demo", &vault).unwrap());
        assert!(service.orphaned_provider_credentials().is_empty());
        assert!(!service.settings.to_string().contains("canary-provider"));
    }

    #[test]
    fn failed_vault_write_leaves_the_previous_credential_and_settings_untouched() {
        struct DeadVault;
        impl crate::credentials::CredentialVault for DeadVault {
            fn store(
                &self,
                _: &crate::credentials::CredentialTarget,
                _: crate::credentials::SecretBytes,
            ) -> Result<(), crate::credentials::CredentialVaultError> {
                Err(crate::credentials::CredentialVaultError::Unavailable)
            }
            fn read(
                &self,
                _: &crate::credentials::CredentialTarget,
            ) -> Result<crate::credentials::SecretLease, crate::credentials::CredentialVaultError> {
                Err(crate::credentials::CredentialVaultError::Unavailable)
            }
            fn remove(
                &self,
                _: &crate::credentials::CredentialTarget,
            ) -> Result<(), crate::credentials::CredentialVaultError> {
                Err(crate::credentials::CredentialVaultError::Unavailable)
            }
        }
        let mut service = open_service(MemoryRepository::default(), None);
        let before = service.settings.clone();
        let generation = service.generation;
        assert_eq!(
            service.set_secret_with_vault("tavily_api_key", b"canary-new", None, &DeadVault).err(),
            Some(SettingsError::SecretVaultUnavailable)
        );
        assert_eq!(service.settings, before);
        assert_eq!(service.generation, generation);
    }

    #[test]
    fn tavily_clear_is_idempotent_and_retryable_through_the_same_call() {
        let mut service = open_service(MemoryRepository::default(), None);
        let vault = MapVault::default();
        service.set_secret_with_vault("tavily_api_key", b"canary-tavily", None, &vault).unwrap();
        vault.1.store(true, std::sync::atomic::Ordering::SeqCst);
        assert!(service.set_secret_with_vault("tavily_api_key", b"", None, &vault).is_err());
        assert_eq!(
            crate::secret_migration::credential_entry_state(&service.settings, "tavily_api_key").unwrap(),
            Some(crate::secret_migration::EntryState::Retiring)
        );
        vault.1.store(false, std::sync::atomic::Ordering::SeqCst);
        assert!(!service.set_secret_with_vault("tavily_api_key", b"", None, &vault).unwrap().configured);
        assert!(!service.set_secret_with_vault("tavily_api_key", b"", None, &vault).unwrap().configured);
        let target = crate::credentials::CredentialTarget::for_settings_field("tavily_api_key").unwrap();
        assert_eq!(vault.read(&target).unwrap_err(), crate::credentials::CredentialVaultError::NotFound);
        assert!(!service.settings.to_string().contains("canary-tavily"));
    }

    #[test]
    fn orphaned_provider_credentials_are_detected_and_removed_with_retry() {
        let mut service = open_service(MemoryRepository::default(), None);
        let vault = MapVault::default();
        service.register_provider("custom-live").unwrap();
        service.set_secret_with_vault("provider_api_key", b"keep-me", Some("custom-live"), &vault).unwrap();
        service.set_secret_with_vault("tavily_api_key", b"keep-tavily", None, &vault).unwrap();
        // A provider whose metadata vanished (restored/edited document) but whose vault entry stayed.
        service.register_provider("ghost").unwrap();
        service.set_secret_with_vault("provider_api_key", b"leftover", Some("ghost"), &vault).unwrap();
        let mut next = service.settings.clone();
        remove_path(&mut next, "providers.ghost").unwrap();
        service.persist(next).unwrap();

        assert_eq!(service.orphaned_provider_credentials(), vec!["ghost".to_owned()]);
        vault.1.store(true, std::sync::atomic::Ordering::SeqCst);
        assert_eq!(
            service.reconcile_orphan_credentials(&vault),
            OrphanCredentialReport { removed: 0, failed: 1 }
        );
        assert_eq!(service.orphaned_provider_credentials(), vec!["ghost".to_owned()]);
        vault.1.store(false, std::sync::atomic::Ordering::SeqCst);
        assert_eq!(
            service.reconcile_orphan_credentials(&vault),
            OrphanCredentialReport { removed: 1, failed: 0 }
        );
        assert!(vault.read(&provider_target("ghost")).is_err());
        assert!(vault.read(&provider_target("custom-live")).is_ok());
        let tavily = crate::credentials::CredentialTarget::for_settings_field("tavily_api_key").unwrap();
        assert!(vault.read(&tavily).is_ok());
        assert!(service.orphaned_provider_credentials().is_empty());
        assert_eq!(service.reconcile_orphan_credentials(&vault), OrphanCredentialReport::default());
    }
}


#[cfg(test)]
mod secret_normalization_tests {
    use super::{normalize_secret, SecretMaterial, SettingsError, MAX_SECRET_LEN};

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

    #[test]
    fn secret_material_transfers_the_same_allocation_into_migration_bytes() {
        let material = SecretMaterial::new(b"migration-secret".to_vec());
        let allocation = material.bytes.as_ptr();
        let secret = material.into_secret_bytes().expect("bounded migration bytes");
        assert_eq!(secret.as_bytes(), b"migration-secret");
        assert_eq!(
            secret.as_bytes().as_ptr(),
            allocation,
            "migration staging must not allocate or copy plaintext"
        );
    }

    #[test]
    fn secret_material_transfers_the_same_allocation_into_a_request_lease() {
        let material = SecretMaterial::new(b"request-scoped-secret".to_vec());
        let allocation = material.bytes.as_ptr();
        let lease = material.into_lease().expect("bounded request lease");
        assert_eq!(lease.as_bytes(), b"request-scoped-secret");
        assert_eq!(
            lease.as_bytes().as_ptr(),
            allocation,
            "moving into a request lease must not allocate or copy plaintext"
        );
    }

    #[test]
    fn secret_material_debug_is_redacted_and_clear_zeroizes() {
        let mut material = SecretMaterial::new(b"canary-secret".to_vec());
        assert!(!format!("{material:?}").contains("canary"));
        material.clear();
        // zeroize wipes the whole allocation and truncates the Vec: no readable bytes remain
        assert!(material.expose_to_provider().is_empty());
    }

    #[test]
    fn validation_errors_never_echo_secret_bytes() {
        let control = normalize_secret("canary\u{7}-secret".as_bytes()).expect_err("control character");
        let long = normalize_secret("canary".repeat(500).as_bytes()).expect_err("too long");
        for error in [control, long] {
            let shown = format!("{error} {error:?}");
            assert!(!shown.contains("canary"), "{shown}");
        }
    }

    #[test]
    fn multibyte_secret_is_limited_by_bytes_not_characters() {
        let two_byte = "é".repeat(1280); // 1280 chars, exactly 2560 bytes
        assert!(normalize_secret(two_byte.as_bytes()).is_ok());
        let over = "é".repeat(1281); // 1281 chars, 2562 bytes
        assert_eq!(normalize_secret(over.as_bytes()).err(), Some(SettingsError::SecretTooLong));
    }
}

/// Largest accepted live `settings.json`; larger files fail closed instead of being read (BUG-093).
pub const SETTINGS_FILE_MAX_BYTES: u64 = 8 * 1024 * 1024;

/// Bounded read shared by every `settings.json` reader. `InvalidData` means "too large".
pub fn read_settings_file_bounded(path: &std::path::Path) -> std::io::Result<Vec<u8>> {
    use std::io::Read;
    let file = std::fs::File::open(path)?;
    if file.metadata()?.len() > SETTINGS_FILE_MAX_BYTES {
        return Err(std::io::Error::new(std::io::ErrorKind::InvalidData, "settings file too large"));
    }
    let mut bytes = Vec::new();
    file.take(SETTINGS_FILE_MAX_BYTES + 1).read_to_end(&mut bytes)?;
    if bytes.len() as u64 > SETTINGS_FILE_MAX_BYTES {
        return Err(std::io::Error::new(std::io::ErrorKind::InvalidData, "settings file too large"));
    }
    Ok(bytes)
}

#[cfg(test)]
mod bounded_read_tests {
    use super::*;

    #[test]
    fn bounded_read_rejects_oversized_files_and_keeps_them() {
        let dir = std::env::temp_dir().join(format!("kira-bounded-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let big = dir.join("settings.json");
        let f = std::fs::File::create(&big).unwrap();
        f.set_len(SETTINGS_FILE_MAX_BYTES + 1).unwrap();
        let err = read_settings_file_bounded(&big).unwrap_err();
        assert_eq!(err.kind(), std::io::ErrorKind::InvalidData);
        assert_eq!(std::fs::metadata(&big).unwrap().len(), SETTINGS_FILE_MAX_BYTES + 1);
        let ok = dir.join("ok.json");
        std::fs::write(&ok, b"{}").unwrap();
        assert_eq!(read_settings_file_bounded(&ok).unwrap(), b"{}");
        assert_eq!(read_settings_file_bounded(&dir.join("none.json")).unwrap_err().kind(), std::io::ErrorKind::NotFound);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
