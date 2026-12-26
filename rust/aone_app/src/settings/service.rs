//! The single settings service: authorization, atomic commit, secret handling and events.
#[allow(unused_imports)]
use super::*;

pub struct SettingsService<R, S, A> {
    pub(super) repository: R,
    pub(super) secret_store: S,
    pub(super) authorizer: A,
    pub(super) schema: SettingsSchema,
    pub(super) settings: Value,
    pub(super) revision: u64,
    pub(super) generation: u64,
    pub(super) warnings: Vec<String>,
    pub(super) events: Option<Arc<dyn SettingsChangeSink>>,
}

impl<R, S, A> SettingsService<R, S, A>
where
    R: SettingsRepository,
    S: SecretStore,
    A: SettingsAuthorizer,
{
    /// Issues a narrowly scoped one-shot grant through the injected authorization owner.
    pub fn grant_once(&self, key: &str) -> Result<(), SettingsError> {
        self.authorizer.grant_once(key)
    }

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
                        warnings.push(
                            "The corrupt settings file was preserved; defaults were restored."
                                .into(),
                        );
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
            warnings
                .push("Legacy plaintext credentials were moved into the OS secret vault.".into());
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

    pub(super) fn read_protected_secret_lease(
        &self,
        protected: &str,
    ) -> Result<Result<SecretLease, SecretState>, SettingsError> {
        match self
            .secret_store
            .with_secret_material(protected, |material| material.into_lease())
        {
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
        let spec = self
            .schema
            .resolve(key)
            .ok_or_else(|| SettingsError::UnknownKey(key.into()))?;
        if spec.sensitive {
            let stored = read_path(&self.settings, key)
                .and_then(Value::as_str)
                .unwrap_or("");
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

    pub fn set(
        &mut self,
        key: &str,
        value: Value,
        character_id: Option<&str>,
    ) -> Result<SettingsWriteResult, SettingsError> {
        let spec = self
            .schema
            .resolve(key)
            .ok_or_else(|| SettingsError::UnknownKey(key.into()))?;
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
            return Ok(SettingsWriteResult {
                key: key.into(),
                value,
                scope,
                apply_mode,
                revision: self.revision,
                generation: self.generation,
            });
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
            let spec = self
                .schema
                .resolve(key)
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

        Ok(writes
            .into_iter()
            .map(
                |(key, value, scope, apply_mode, _, _)| SettingsWriteResult {
                    key,
                    value,
                    scope,
                    apply_mode,
                    revision: self.revision,
                    generation: self.generation,
                },
            )
            .collect())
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
        self.authorizer
            .authorize(&target, SettingsOperation::WriteSecret)?;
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
        self.authorizer
            .authorize(&field, SettingsOperation::WriteSecret)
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
        self.authorizer
            .authorize(&field, SettingsOperation::WriteSecret)?;

        if !value.is_empty() {
            let secret =
                crate::credentials::SecretBytes::new(value.to_vec()).map_err(
                    |error| match error {
                        SecretBufferError::Empty => SettingsError::SecretProtection,
                        SecretBufferError::TooLarge => SettingsError::SecretTooLong,
                    },
                )?;
            vault
                .store(&target, secret)
                .map_err(map_credential_vault_error)?;
            let verified = vault.read(&target).map_err(map_credential_vault_error)?;
            if !crate::secret_migration::constant_time_eq(verified.as_bytes(), value) {
                return Err(SettingsError::SecretProtection);
            }

            let mut next = crate::secret_migration::with_credential_entry_state(
                &self.settings,
                &field,
                &target,
                crate::secret_migration::EntryState::Migrated,
            )
            .map_err(|_| SettingsError::CorruptDocument)?;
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
            )
            .map_err(|_| SettingsError::CorruptDocument)?;
            if read_path(&retiring, &field).is_none() {
                write_path(&mut retiring, &field, Value::String(String::new()))?;
            }
            if field == "google_api_key"
                && read_path(&retiring, "providers.google.api_key").is_some()
            {
                write_path(
                    &mut retiring,
                    "providers.google.api_key",
                    Value::String(String::new()),
                )?;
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
        )
        .map_err(|_| SettingsError::CorruptDocument)?;
        write_path(&mut completed, &field, Value::String(String::new()))?;
        if field == "google_api_key" && read_path(&completed, "providers.google.api_key").is_some()
        {
            write_path(
                &mut completed,
                "providers.google.api_key",
                Value::String(String::new()),
            )?;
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

    pub(super) fn export_secret_backup_with_cost(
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
                providers
                    .keys()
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
        let entries =
            crate::secret_backup::open(container, passphrase).map_err(map_backup_error)?;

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
                self.authorizer
                    .authorize("google_api_key", SettingsOperation::WriteSecret)?;
                let text =
                    std::str::from_utf8(&entry.secret).map_err(|_| SettingsError::BackupInvalid)?;
                for line in text.lines().map(str::trim).filter(|line| !line.is_empty()) {
                    let secret = normalize_secret(line.as_bytes())
                        .map_err(|_| SettingsError::BackupInvalid)?;
                    if secret.is_empty() || secret != line.as_bytes() {
                        return Err(SettingsError::BackupInvalid);
                    }
                    if google_keys.len() >= 1024 {
                        return Err(SettingsError::BackupInvalid);
                    }
                    google_keys.push((
                        google_keys.len() + 1,
                        zeroize::Zeroizing::new(secret.to_vec()),
                    ));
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
                let index = suffix
                    .parse::<usize>()
                    .map_err(|_| SettingsError::BackupInvalid)?;
                if !(1..=1024).contains(&index)
                    || entry.field != format!("google_api_key.slot.{index:04}")
                    || google_keys.iter().any(|(existing, _)| *existing == index)
                {
                    return Err(SettingsError::BackupInvalid);
                }
                let secret =
                    normalize_secret(&entry.secret).map_err(|_| SettingsError::BackupInvalid)?;
                if secret.is_empty() || secret != entry.secret.as_slice() {
                    return Err(SettingsError::BackupInvalid);
                }
                if google_apply_mode.is_none() {
                    let (_, apply_mode) = self
                        .resolve_secret_target("provider_api_key", Some("google"))
                        .map_err(|_| SettingsError::BackupInvalid)?;
                    self.authorizer
                        .authorize("google_api_key", SettingsOperation::WriteSecret)?;
                    google_apply_mode = Some(apply_mode);
                }
                google_keys.push((index, zeroize::Zeroizing::new(secret.to_vec())));
                continue;
            }

            let secret =
                normalize_secret(&entry.secret).map_err(|_| SettingsError::BackupInvalid)?;
            if secret.is_empty() || secret != entry.secret.as_slice() {
                return Err(SettingsError::BackupInvalid);
            }
            let (field, apply_mode) = match entry.field.as_str() {
                "tavily_api_key" => self.resolve_secret_target("tavily_api_key", None),
                other => match other
                    .strip_prefix("providers.")
                    .and_then(|rest| rest.strip_suffix(".api_key"))
                {
                    Some(id) if id != "google" => {
                        self.resolve_secret_target("provider_api_key", Some(id))
                    }
                    _ => return Err(SettingsError::BackupInvalid),
                },
            }
            .map_err(|_| SettingsError::BackupInvalid)?;
            if field != entry.field {
                return Err(SettingsError::BackupInvalid);
            }
            self.authorizer
                .authorize(&field, SettingsOperation::WriteSecret)?;
            let target = crate::credentials::CredentialTarget::for_settings_field(&field)
                .map_err(|_| SettingsError::BackupInvalid)?;
            if staged
                .iter()
                .any(|(_, _, existing_target, _)| existing_target == &target)
            {
                return Err(SettingsError::BackupInvalid);
            }
            staged.push((
                field,
                apply_mode,
                target,
                zeroize::Zeroizing::new(secret.to_vec()),
            ));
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
            changes.push((
                target.clone(),
                Some(zeroize::Zeroizing::new(secret.to_vec())),
            ));
        }
        if !google_keys.is_empty() {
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
            let marker = crate::credentials::CredentialTarget::google_keyset_marker();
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
        let mut previous: Vec<Option<zeroize::Zeroizing<Vec<u8>>>> =
            Vec::with_capacity(changes.len());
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
                    let bytes =
                        crate::credentials::SecretBytes::new(secret.to_vec()).map_err(|error| {
                            match error {
                                SecretBufferError::Empty => SettingsError::SecretProtection,
                                SecretBufferError::TooLarge => SettingsError::SecretTooLong,
                            }
                        });
                    bytes
                        .and_then(|bytes| {
                            vault
                                .store(target, bytes)
                                .map_err(map_credential_vault_error)
                        })
                        .and_then(|_| vault.read(target).map_err(map_credential_vault_error))
                        .and_then(|verified| {
                            if crate::secret_migration::constant_time_eq(
                                verified.as_bytes(),
                                secret,
                            ) {
                                Ok(())
                            } else {
                                Err(SettingsError::SecretProtection)
                            }
                        })
                }
                None => vault
                    .remove(target)
                    .map_err(map_credential_vault_error)
                    .and_then(|_| match vault.read(target) {
                        Err(crate::credentials::CredentialVaultError::NotFound) => Ok(()),
                        Ok(_) => Err(SettingsError::SecretProtection),
                        Err(error) => Err(map_credential_vault_error(error)),
                    }),
            };
            if let Err(error) = outcome {
                let mut rollback_failed = false;
                for rollback in (0..=index).rev() {
                    let (restore_target, _) = &changes[rollback];
                    let restored = match &previous[rollback] {
                        Some(old) => crate::credentials::SecretBytes::new(old.to_vec())
                            .map_err(|_| SettingsError::SecretProtection)
                            .and_then(|bytes| {
                                vault
                                    .store(restore_target, bytes)
                                    .map_err(map_credential_vault_error)
                            })
                            .and_then(|_| {
                                vault
                                    .read(restore_target)
                                    .map_err(map_credential_vault_error)
                            })
                            .and_then(|lease| {
                                if crate::secret_migration::constant_time_eq(lease.as_bytes(), old)
                                {
                                    Ok(())
                                } else {
                                    Err(SettingsError::SecretProtection)
                                }
                            }),
                        None => vault
                            .remove(restore_target)
                            .map_err(map_credential_vault_error)
                            .and_then(|_| match vault.read(restore_target) {
                                Err(crate::credentials::CredentialVaultError::NotFound) => Ok(()),
                                Ok(_) => Err(SettingsError::SecretProtection),
                                Err(error) => Err(map_credential_vault_error(error)),
                            }),
                    };
                    if restored.is_err() {
                        rollback_failed = true;
                    }
                }
                return Err(if rollback_failed {
                    SettingsError::SecretProtection
                } else {
                    error
                });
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
                )
                .map_err(|_| SettingsError::CorruptDocument)?;
                write_path(&mut next, field, Value::String(String::new()))?;
            }
            if let Some(apply_mode) = google_apply_mode {
                let marker = crate::credentials::CredentialTarget::google_keyset_marker();
                next = crate::secret_migration::with_credential_entry_state(
                    &next,
                    "google_api_key",
                    &marker,
                    crate::secret_migration::EntryState::Migrated,
                )
                .map_err(|_| SettingsError::CorruptDocument)?;
                if read_path(&next, "google_api_key").is_some() {
                    write_path(&mut next, "google_api_key", Value::String(String::new()))?;
                }
                if read_path(&next, "providers.google.api_key").is_some() {
                    write_path(
                        &mut next,
                        "providers.google.api_key",
                        Value::String(String::new()),
                    )?;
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
                        .and_then(|bytes| {
                            vault
                                .store(restore_target, bytes)
                                .map_err(map_credential_vault_error)
                        })
                        .and_then(|_| {
                            vault
                                .read(restore_target)
                                .map_err(map_credential_vault_error)
                        })
                        .and_then(|lease| {
                            if crate::secret_migration::constant_time_eq(lease.as_bytes(), old) {
                                Ok(())
                            } else {
                                Err(SettingsError::SecretProtection)
                            }
                        }),
                    None => vault
                        .remove(restore_target)
                        .map_err(map_credential_vault_error)
                        .and_then(|_| match vault.read(restore_target) {
                            Err(crate::credentials::CredentialVaultError::NotFound) => Ok(()),
                            Ok(_) => Err(SettingsError::SecretProtection),
                            Err(error) => Err(map_credential_vault_error(error)),
                        }),
                };
                if restored.is_err() {
                    rollback_failed = true;
                }
            }
            return Err(if rollback_failed {
                SettingsError::SecretProtection
            } else {
                error
            });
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
                let generation = self
                    .generation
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
            .filter(|id| {
                self.schema
                    .resolve(&format!("providers.{id}.api_key"))
                    .is_none()
            })
            .filter(|id| {
                !read_path(&self.settings, &format!("providers.{id}")).is_some_and(Value::is_object)
            })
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

    /// Presence/readability of one stored secret, without exposing it (SEC-001).
    /// Empty or absent = `NotConfigured`; stored but not decryptable here = `Unreadable`.
    pub fn secret_state(&self, key: &str) -> SecretState {
        if crate::secret_migration::credential_entry_state(&self.settings, key)
            .ok()
            .flatten()
            == Some(crate::secret_migration::EntryState::NeedsReentry)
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
            vec![self
                .schema
                .resolve(key)
                .ok_or_else(|| SettingsError::UnknownKey(key.into()))?]
        } else {
            let group = group.ok_or(SettingsError::ResetTargetRequired)?;
            if !self.schema.groups().iter().any(|known| known == group) {
                return Err(SettingsError::UnknownGroup);
            }
            self.schema
                .specs
                .iter()
                .filter(|spec| spec.group == group)
                .collect()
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
                    self.authorizer
                        .authorize(&spec.key, SettingsOperation::Reset)?;
                    changed.push((
                        spec.key.clone(),
                        Some(character.to_string()),
                        spec.apply_mode,
                    ));
                }
            } else if read_path(&next, &spec.key).is_some_and(|value| value != &spec.default) {
                self.authorizer
                    .authorize(&spec.key, SettingsOperation::Reset)?;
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
        object.insert("format".into(), Value::String("aone-settings".into()));
        object.insert("schema_version".into(), Value::from(self.schema.version));
        object.insert("settings".into(), settings);
        Value::Object(object)
    }

    /// Imports a versioned settings export in one repository transaction. Existing secrets
    /// are retained; credentials in imported documents are always discarded.
    pub fn import(&mut self, document: &Value) -> Result<SettingsImportResult, SettingsError> {
        if document.get("format").and_then(Value::as_str) != Some("aone-settings") {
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
        if let Some(journal) = self
            .settings
            .get(crate::secret_migration::JOURNAL_KEY)
            .cloned()
        {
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
                let apply_mode = self
                    .schema
                    .resolve(key)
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

    pub(super) fn resolve_secret_target(
        &self,
        key: &str,
        provider_id: Option<&str>,
    ) -> Result<(String, ApplyMode), SettingsError> {
        match key {
            "tavily_api_key" => {
                let spec = self
                    .schema
                    .resolve(key)
                    .ok_or_else(|| SettingsError::UnknownKey(key.into()))?;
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
                    let spec = self
                        .schema
                        .resolve("google_api_key")
                        .filter(|spec| spec.sensitive)
                        .ok_or_else(|| SettingsError::UnknownKey("google_api_key".into()))?;
                    return Ok(("google_api_key".into(), spec.apply_mode));
                }
                let provider_path = format!("providers.{provider_id}");
                if read_path(&self.settings, &provider_path)
                    .and_then(Value::as_object)
                    .is_none()
                {
                    return Err(SettingsError::UnknownProvider);
                }
                let target = format!("{provider_path}.api_key");
                let apply_mode = self
                    .schema
                    .resolve(&target)
                    .filter(|spec| spec.sensitive)
                    .map(|spec| spec.apply_mode)
                    .unwrap_or(ApplyMode::NextUse);
                Ok((target, apply_mode))
            }
            _ => Err(SettingsError::UnsupportedSecretSetting),
        }
    }

    pub(super) fn persist(&mut self, mut next: Value) -> Result<(), SettingsError> {
        let generation = self
            .generation
            .checked_add(1)
            .ok_or(SettingsError::Persistence)?;
        set_generation(&mut next, generation);
        let revision = self.repository.commit(self.revision, &next)?;
        self.settings = next;
        self.revision = revision;
        self.generation = generation;
        Ok(())
    }

    pub(super) fn publish_change(
        &self,
        key: &str,
        character_id: Option<String>,
        apply_mode: ApplyMode,
    ) {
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
