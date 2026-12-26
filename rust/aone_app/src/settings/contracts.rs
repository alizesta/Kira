//! Repository, secret-store, authorizer and reader ports plus public result/error types.
#[allow(unused_imports)]
use super::*;

pub trait SettingsRepository: Send {
    fn load(&mut self) -> Result<Option<SettingsSnapshot>, SettingsError>;
    /// Must atomically replace the single settings document, and reject a stale revision.
    fn commit(&mut self, expected_revision: u64, settings: &Value) -> Result<u64, SettingsError>;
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

    /// Issues a one-shot grant for a specific protected setting after an explicit owner action.
    /// Implementations deny this by default; only the Host's protected-settings authority may opt in.
    fn grant_once(&self, _key: &str) -> Result<(), SettingsError> {
        Err(SettingsError::Unauthorized)
    }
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

    fn grant_once(&self, key: &str) -> Result<(), SettingsError> {
        self.lock()
            .map_err(|_| SettingsError::LockPoisoned)?
            .grant_once(key)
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
        self.with_secret(protected, |bytes| {
            consume(SecretMaterial::new(bytes.to_vec()))
        })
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

pub(super) fn map_backup_error(error: crate::secret_backup::BackupError) -> SettingsError {
    use crate::secret_backup::BackupError as E;
    match error {
        E::Passphrase => SettingsError::BackupPassphrase,
        E::Format | E::Authentication | E::Entry => SettingsError::BackupInvalid,
        E::Random | E::Crypto => SettingsError::SecretProtection,
    }
}

pub(super) fn map_credential_vault_error(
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
    pub(super) bytes: zeroize::Zeroizing<Vec<u8>>,
}

impl SecretMaterial {
    pub fn new(bytes: Vec<u8>) -> Self {
        Self {
            bytes: zeroize::Zeroizing::new(bytes),
        }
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
    pub(super) hub: Arc<crate::events::EventHub<SettingsChanged>>,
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
    pub(super) schema: SettingsSchema,
    pub(super) settings: Value,
    pub(super) revision: u64,
    pub(super) generation: u64,
}

impl SettingsReadSnapshot {
    pub fn revision(&self) -> u64 {
        self.revision
    }
    pub fn generation(&self) -> u64 {
        self.generation
    }
    pub fn schema_version(&self) -> u32 {
        self.schema.version
    }
    pub fn catalog(&self) -> Vec<Value> {
        self.schema.catalog()
    }

    /// Registered custom Provider IDs only; credential contents never leave this snapshot.
    pub fn registered_provider_ids(&self) -> Vec<String> {
        read_path(&self.settings, "providers")
            .and_then(Value::as_object)
            .map(|providers| {
                providers
                    .keys()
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
        let spec = self
            .schema
            .resolve(key)
            .ok_or_else(|| SettingsError::UnknownKey(key.into()))?;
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
        Ok(read_path(&self.settings, key)
            .cloned()
            .unwrap_or_else(|| spec.default.clone()))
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
                    let Some(source) = provider.as_object() else {
                        continue;
                    };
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
                Value::Array(
                    items
                        .iter()
                        .filter_map(|route| {
                            let source = route.as_object()?;
                            let mut metadata = Map::new();
                            for key in ["id", "provider", "model", "enabled", "timeout", "cooldown"]
                            {
                                if let Some(value) = source.get(key) {
                                    metadata.insert(key.to_owned(), value.clone());
                                }
                            }
                            Some(Value::Object(metadata))
                        })
                        .collect(),
                )
            })
            .unwrap_or(Value::Null);
        (providers, routes)
    }

    pub fn export(&self) -> Value {
        let mut settings = self.settings.clone();
        redact_export(&mut settings, "", &self.schema);
        let mut object = Map::new();
        object.insert("format".into(), Value::String("aone-settings".into()));
        object.insert("schema_version".into(), Value::from(self.schema.version));
        object.insert("settings".into(), settings);
        Value::Object(object)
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
            Self::SecretRequiresDedicatedOperation => {
                "secret must use the dedicated secret operation"
            }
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
            Self::InvalidValue { .. }
            | Self::InvalidCharacter
            | Self::InvalidSearchLimit
            | Self::InvalidSearchQuery
            | Self::TooManyKeys
            | Self::InvalidProvider
            | Self::ProviderRequired
            | Self::UnsupportedSecretSetting
            | Self::SecretTooLong
            | Self::ResetTargetRequired
            | Self::UnknownGroup
            | Self::BackupPassphrase
            | Self::BackupInvalid
            | Self::BackupNothingToExport => "settings.invalid",
            Self::Unauthorized | Self::SecretRequiresDedicatedOperation => "settings.denied",
            Self::FutureSchema(_) => "settings.future_schema",
            Self::SecretVaultUnavailable | Self::SecretUnavailable | Self::SecretProtection => {
                "settings.secret_unavailable"
            }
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
            Self::InvalidValue { .. }
            | Self::InvalidCharacter
            | Self::InvalidSearchLimit
            | Self::InvalidSearchQuery
            | Self::TooManyKeys
            | Self::InvalidProvider
            | Self::ProviderRequired
            | Self::UnsupportedSecretSetting
            | Self::SecretTooLong
            | Self::ResetTargetRequired
            | Self::UnknownGroup
            | Self::BackupPassphrase
            | Self::BackupInvalid
            | Self::BackupNothingToExport => "The settings request is invalid.",
            Self::Unauthorized | Self::SecretRequiresDedicatedOperation => {
                "The settings change is not authorized."
            }
            Self::FutureSchema(_) => "Settings were created by a newer application version.",
            Self::SecretVaultUnavailable | Self::SecretUnavailable | Self::SecretProtection => {
                "Secure credential storage is unavailable."
            }
            Self::ConcurrentUpdate => {
                "Settings changed in another operation; reload before retrying."
            }
            Self::InvalidSchema | Self::CorruptDocument => "Settings could not be loaded safely.",
            Self::InvalidImport => "The settings import file is invalid.",
            Self::NotReady => "Settings are not ready yet.",
            Self::LockPoisoned => "Settings are temporarily unavailable.",
            _ => "Settings could not be saved safely.",
        }
    }
}
