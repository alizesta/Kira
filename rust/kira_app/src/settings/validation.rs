//! Key/type validation plus import/export secret protection helpers.
#[allow(unused_imports)]
use super::*;

/// Counts only: how many orphaned provider credentials were removed or left for a retry.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct OrphanCredentialReport {
    pub removed: usize,
    pub failed: usize,
}

pub(super) fn drop_credential_journal_entry(settings: &mut Value, provider_id: &str) {
    if let Some(entries) = settings
        .get_mut(crate::secret_migration::JOURNAL_KEY)
        .and_then(|journal| journal.get_mut("entries"))
        .and_then(Value::as_object_mut)
    {
        entries.remove(&format!("provider:{provider_id}"));
    }
}

pub(super) fn valid_provider_id(provider_id: &str) -> bool {
    !provider_id.is_empty()
        && provider_id.len() <= 128
        && provider_id.trim() == provider_id
        && provider_id
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-'))
}

pub(super) fn valid_setting_path(key: &str) -> bool {
    !key.is_empty()
        && key.len() <= MAX_SETTING_KEY_LEN
        && key.split('.').all(|part| {
            !part.is_empty()
                && part
                    .bytes()
                    .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-'))
        })
}

pub(super) fn matches_type(value: &Value, value_type: SettingValueType) -> bool {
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

pub(super) fn normalize_search(value: &str) -> String {
    value
        .to_ascii_lowercase()
        .replace('_', " ")
        .replace('.', " ")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

pub(super) fn validate_character_id(value: Option<&str>) -> Result<CharacterId, SettingsError> {
    let value = value.ok_or(SettingsError::InvalidCharacter)?;
    if value.trim() != value {
        return Err(SettingsError::InvalidCharacter);
    }
    CharacterId::new(value.to_owned()).map_err(|_| SettingsError::InvalidCharacter)
}

pub(super) fn read_schema_version(settings: &Value) -> Result<u32, SettingsError> {
    let raw = settings.get("settings_version");
    let version = match raw {
        None => return Ok(0),
        Some(Value::Bool(_)) | Some(Value::Null) => return Err(SettingsError::CorruptDocument),
        Some(Value::String(value)) => value.parse::<u32>().ok(),
        Some(Value::Number(number)) => number
            .as_u64()
            .and_then(|value| u32::try_from(value).ok())
            .or_else(|| {
                number
                    .as_f64()
                    .filter(|value| {
                        value.is_finite()
                            && *value >= 0.0
                            && value.fract() == 0.0
                            && *value <= u32::MAX as f64
                    })
                    .map(|value| value as u32)
            }),
        _ => None,
    };
    version.ok_or(SettingsError::CorruptDocument)
}

/// Reserved top-level metadata: a monotonic commit counter persisted in the same atomic replace as
/// the document. It is not a setting: it is never in the catalog, public reads, exports or imports.
pub(super) const SETTINGS_GENERATION_KEY: &str = "settings_generation";

pub(super) fn read_generation(settings: &Value) -> u64 {
    settings
        .get(SETTINGS_GENERATION_KEY)
        .and_then(Value::as_u64)
        .unwrap_or(0)
}

pub(super) fn set_generation(settings: &mut Value, generation: u64) {
    if let Some(object) = settings.as_object_mut() {
        object.insert(SETTINGS_GENERATION_KEY.into(), Value::from(generation));
    }
}

pub(super) fn set_schema_version(settings: &mut Value, version: u32) {
    if let Some(object) = settings.as_object_mut() {
        object.insert("settings_version".into(), Value::from(version));
    }
}

pub(super) fn merge_defaults(target: &mut Value, defaults: &Value) {
    let (Some(target_map), Some(default_map)) = (target.as_object_mut(), defaults.as_object())
    else {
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

pub(super) fn read_path<'a>(root: &'a Value, path: &str) -> Option<&'a Value> {
    let mut value = root;
    for part in path.split('.') {
        value = value.get(part)?;
    }
    Some(value)
}

pub(super) fn write_path(root: &mut Value, path: &str, value: Value) -> Result<(), SettingsError> {
    let parts: Vec<&str> = path.split('.').collect();
    if parts.is_empty() || parts.iter().any(|part| part.is_empty()) {
        return Err(SettingsError::InvalidSchema);
    }
    let mut current = root.as_object_mut().ok_or(SettingsError::InvalidSchema)?;
    for part in &parts[..parts.len() - 1] {
        let child = current
            .entry((*part).to_owned())
            .or_insert_with(|| Value::Object(Map::new()));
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

pub(super) fn write_character_value(
    settings: &mut Value,
    key: &str,
    character: &str,
    value: Value,
) -> Result<(), SettingsError> {
    let profiles = read_path(settings, key)
        .cloned()
        .unwrap_or_else(|| Value::Object(Map::new()));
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

pub(super) fn remove_path(root: &mut Value, path: &str) -> Result<bool, SettingsError> {
    let parts: Vec<&str> = path.split('.').collect();
    if parts.is_empty() || parts.iter().any(|part| part.is_empty()) {
        return Err(SettingsError::InvalidSchema);
    }
    let mut current = root.as_object_mut().ok_or(SettingsError::InvalidSchema)?;
    for part in &parts[..parts.len() - 1] {
        let Some(child) = current.get_mut(*part) else {
            return Ok(false);
        };
        let Some(object) = child.as_object_mut() else {
            return Err(SettingsError::InvalidValue {
                key: path.into(),
                reason: "path",
            });
        };
        current = object;
    }
    Ok(current.remove(parts[parts.len() - 1]).is_some())
}

pub(super) fn remove_character_value(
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

pub(super) fn is_sensitive_setting_name(key: &str) -> bool {
    key.split('.').any(|part| {
        let part = part.to_ascii_lowercase();
        matches!(
            part.as_str(),
            "api_key"
                | "apikey"
                | "secret"
                | "client_secret"
                | "password"
                | "passwd"
                | "access_token"
                | "refresh_token"
                | "credential"
                | "credentials"
                | "private_key"
        ) || part.ends_with("_api_key")
            || part.ends_with("_token")
            || part.ends_with("_secret")
            || part.ends_with("_password")
    })
}

pub(super) fn protect_legacy_secrets<S: SecretStore>(
    settings: &mut Value,
    schema: &SettingsSchema,
    secret_store: &S,
) -> Result<bool, SettingsError> {
    pub(super) fn visit<S: SecretStore>(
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

pub(super) fn validate_known_settings(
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
                warnings.push(format!(
                    "Invalid character setting container repaired: {}",
                    spec.key
                ));
                repaired = true;
                continue;
            };
            let mut next_profiles = profiles.clone();
            let mut profiles_repaired = false;
            for (character, value) in profiles {
                if CharacterId::new(character.clone()).is_err() {
                    // Preserve unknown/legacy profile identifiers rather than deleting user data.
                    warnings.push(format!(
                        "Unrecognized character setting scope preserved: {}",
                        spec.key
                    ));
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

pub(super) fn collect_changed_paths(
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
            let path = if prefix.is_empty() {
                key.clone()
            } else {
                format!("{prefix}.{key}")
            };
            match (current.get(&key), imported.get(&key)) {
                (Some(left), Some(right)) => collect_changed_paths(left, right, &path, changed),
                _ => changed.push(path),
            }
        }
    } else {
        changed.push(prefix.to_owned());
    }
}

pub(super) fn strip_imported_secrets(settings: &mut Value, prefix: &str, schema: &SettingsSchema) {
    if let Value::Object(object) = settings {
        let keys: Vec<String> = object.keys().cloned().collect();
        for key in keys {
            let path = if prefix.is_empty() {
                key.clone()
            } else {
                format!("{prefix}.{key}")
            };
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

pub(super) fn contains_sensitive_data(
    value: &Value,
    prefix: &str,
    schema: &SettingsSchema,
) -> bool {
    match value {
        Value::Object(object) => object.iter().any(|(key, child)| {
            let path = if prefix.is_empty() {
                key.clone()
            } else {
                format!("{prefix}.{key}")
            };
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

pub(super) fn unique_array_identities<'a>(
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

pub(super) fn restore_existing_secrets(
    current: &Value,
    imported: &mut Value,
    prefix: &str,
    schema: &SettingsSchema,
) -> Result<(), SettingsError> {
    match (current, imported) {
        (Value::Object(current), Value::Object(imported)) => {
            for (key, current_value) in current {
                let path = if prefix.is_empty() {
                    key.clone()
                } else {
                    format!("{prefix}.{key}")
                };
                let sensitive = is_sensitive_setting_name(key)
                    || schema.resolve(&path).is_some_and(|spec| spec.sensitive);
                if sensitive {
                    imported.insert(key.clone(), current_value.clone());
                } else if current_value.is_object() {
                    let imported_value = imported
                        .entry(key.clone())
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

pub(super) fn redact_export(settings: &mut Value, prefix: &str, schema: &SettingsSchema) {
    match settings {
        Value::Object(object) => {
            let keys: Vec<String> = object.keys().cloned().collect();
            for key in keys {
                let path = if prefix.is_empty() {
                    key.clone()
                } else {
                    format!("{prefix}.{key}")
                };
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
