//! `providers.test_connection` (SEC-002): tests one saved provider key on request.
//! The reply carries only the provider id, the credential state code and the HTTP status.
//! It never contains the key, the URL, request headers or any response body.
//! `providers.add_google_keys` appends keys to independent Google vault entries; its reply carries
//! counts only. `providers.list_google_keys` probes at most eight enabled keys and returns
//! position, enabled flag, state and HTTP status. `providers.remove_google_key` removes one key by
//! position. `providers.set_google_key_enabled` switches one key on or off. A switched-off key is
//! stored as a line starting with `#`: it is kept, shown, and never tried. Neither reply carries
//! key material or any part of it.
use crate::providers::RouteRegistry;
use crate::settings_runtime::SettingsHandle;
use kira_app::settings::{SecretState, SettingsAuthorizer, SettingsError};
use kira_ipc::dispatch::Dispatcher;
use kira_ipc::envelope::IpcError;
use kira_providers::connection_test::{probe, ConnectionProbe, ConnectionReport};
use kira_providers::credential::{CredentialAvailability, ProviderValidation, SecretLease};
use serde_json::{json, Value};
use std::sync::Arc;
use std::time::Duration;
use zeroize::Zeroizing;

const GOOGLE_MODELS_URL: &str = "https://generativelanguage.googleapis.com/v1beta/models";
const TIMEOUT: Duration = Duration::from_secs(8);
/// Maximum number of independently stored Google API keys.
const MAX_GOOGLE_KEY_COUNT: usize = 1024;
/// Must equal the `maximum` of the `index` fields of the Google key commands in the bridge schema.
const MAX_LISTED_GOOGLE_KEYS: usize = MAX_GOOGLE_KEY_COUNT;
/// Avoid issuing hundreds of network probes whenever the Keys page refreshes.
const MAX_GOOGLE_KEYS_TO_PROBE: usize = 8;

/// Preserve actionable, non-secret Settings failures at the Google-key IPC boundary.
fn google_key_save_error(error: SettingsError) -> IpcError {
    use SettingsError as E;
    match error {
        E::SecretTooLong => IpcError::new(
            "credential_too_large",
            "One Google API key exceeds Windows Credential Manager's 2,560-byte per-entry limit. Shorten or replace that key.",
            false,
        ),
        E::TooManyKeys => IpcError::new(
            "too_many_google_keys",
            "AOne supports up to 1,024 Google API keys under the single Google provider.",
            false,
        ),
        E::SecretVaultUnavailable => IpcError::new(
            "credential_store_unavailable",
            "Windows Credential Manager could not complete the Google-key write for this Windows user. Check the signed-in Windows account and retry.",
            true,
        ),
        E::SecretProtection => IpcError::new(
            "credential_write_unverified",
            "AOne could not verify the Google credential after writing it. Reload the key list before retrying.",
            true,
        ),
        E::SecretUnavailable => IpcError::new(
            "credential_unavailable",
            "The existing Google credential cannot be read, so AOne refused to replace it. Use Edit key to re-enter the keys.",
            false,
        ),
        E::ConcurrentUpdate => IpcError::new(
            "settings_conflict",
            "Google keys changed during this operation. Reload the key list and retry.",
            true,
        ),
        E::NotReady => IpcError::new(
            "not_ready",
            "Secure settings are not ready yet. Retry after AOne finishes starting.",
            true,
        ),
        E::Unauthorized => IpcError::new(
            "permission_denied",
            "AOne is not authorized to change the Google credentials.",
            false,
        ),
        E::Persistence | E::AtomicReplace | E::Serialization | E::CorruptDocument => IpcError::new(
            "settings_persistence",
            "AOne could not commit the Google credential settings. Reload the key list before retrying.",
            true,
        ),
        _ => IpcError::new(
            "credential_save_failed",
            "The Google credential write failed. Reload the key list and retry; credential values are never included in diagnostics.",
            true,
        ),
    }
}

#[derive(Debug, PartialEq, Eq)]
struct Target {
    url: String,
    header: &'static str,
    bearer: bool,
}

/// Model-list URL for an OpenAI-compatible base URL.
fn models_url(base: &str) -> String {
    let base = base.trim().trim_end_matches('/');
    if base.ends_with("/v1") || base.ends_with("/openai") {
        format!("{base}/models")
    } else {
        format!("{base}/v1/models")
    }
}

fn target_for(provider_id: &str, user_provider: Option<(String, bool)>) -> Option<Target> {
    if provider_id == "google" {
        return Some(Target {
            url: GOOGLE_MODELS_URL.to_owned(),
            header: "x-goog-api-key",
            bearer: false,
        });
    }
    let (base, _local) = user_provider?;
    Some(Target {
        url: models_url(&base),
        header: "Authorization",
        bearer: true,
    })
}

/// A stored line is switched off when it starts with `#`.
pub(crate) fn is_disabled(line: &str) -> bool {
    line.starts_with('#')
}

/// The key text of one stored line, without the switch marker.
pub(crate) fn key_text(line: &str) -> &str {
    line.strip_prefix('#').map(str::trim).unwrap_or(line)
}

/// Zeroizing owner for short-lived Google key text. Debug output is always redacted.
pub(crate) struct ProtectedKeyLine(Zeroizing<String>);

impl ProtectedKeyLine {
    fn new(value: String) -> Self {
        Self(Zeroizing::new(value))
    }

    pub(crate) fn as_str(&self) -> &str {
        self.0.as_str()
    }

    fn as_bytes(&self) -> &[u8] {
        self.0.as_bytes()
    }
}

impl std::fmt::Debug for ProtectedKeyLine {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str("ProtectedKeyLine([REDACTED])")
    }
}

/// Move a credential String out of an owned IPC payload so its source slot is emptied and
/// the only remaining application owner is zeroizing.
fn take_secret_text(payload: &mut serde_json::Map<String, Value>) -> Option<ProtectedKeyLine> {
    let value = payload.get_mut("value")?;
    let Value::String(value) = value else { return None };
    Some(ProtectedKeyLine::new(std::mem::take(value)))
}

/// The first switched-on Google key. A connection test checks only that one.
fn first_key(stored: &str) -> &str {
    stored
        .lines()
        .map(str::trim)
        .find(|line| !line.is_empty() && !is_disabled(line))
        .map(key_text)
        .unwrap_or("")
}

/// Appends `incoming` keys (one per line) to `existing`, keeping order and skipping any key that
/// is already present. Returns the merged text and how many keys were new.
fn merge_google_keys(existing: &str, incoming: &str) -> (ProtectedKeyLine, usize) {
    let mut before: Vec<&str> = Vec::new();
    for line in existing.lines().map(str::trim).filter(|line| !line.is_empty()) {
        if !before.contains(&line) {
            before.push(line);
        }
    }
    let mut merged: Vec<&str> = before.clone();
    for line in incoming.lines().map(str::trim).filter(|line| !line.is_empty()) {
        if !merged.contains(&line) {
            merged.push(line);
        }
    }
    let added = merged.len() - before.len();
    (ProtectedKeyLine::new(merged.join("\n")), added)
}

/// Clone a protected line only into another zeroizing owner. No ordinary String escapes.
fn clone_secret_lines(lines: &[ProtectedKeyLine]) -> Vec<ProtectedKeyLine> {
    lines.iter().map(|line| ProtectedKeyLine::new(line.as_str().to_owned())).collect()
}

/// Removes the line at 1-based `position`, keeping the order of the others. `None` when the
/// position is outside the list.
fn remove_key_at(lines: &[ProtectedKeyLine], position: usize) -> Option<Vec<ProtectedKeyLine>> {
    if position == 0 || position > lines.len() {
        return None;
    }
    let mut remaining = clone_secret_lines(lines);
    remaining.remove(position - 1);
    Some(remaining)
}

/// Switches the line at 1-based `position` on or off. The key text itself is never changed.
/// `None` when the position is outside the list.
fn set_key_enabled(lines: &[ProtectedKeyLine], position: usize, enabled: bool) -> Option<Vec<ProtectedKeyLine>> {
    if position == 0 || position > lines.len() {
        return None;
    }
    let mut updated = clone_secret_lines(lines);
    let key = ProtectedKeyLine::new(key_text(updated[position - 1].as_str()).to_owned());
    updated[position - 1] = if enabled {
        key
    } else {
        ProtectedKeyLine::new(format!("#{}", key.as_str()))
    };
    Some(updated)
}

fn read_secret<A>(
    settings: &SettingsHandle<A>,
    key_name: &str,
) -> Result<SecretLease, CredentialAvailability>
where
    A: SettingsAuthorizer + 'static,
{
    match settings.read_secret_lease_for_provider(key_name) {
        Err(_) => Err(CredentialAvailability::VaultUnavailable),
        Ok(Err(SecretState::NotConfigured)) => Err(CredentialAvailability::NotConfigured),
        Ok(Err(SecretState::NeedsReentry)) => Err(CredentialAvailability::NeedsReentry),
        Ok(Err(SecretState::Unreadable)) => Err(CredentialAvailability::UnreadableForThisUser),
        // `Readable` is never returned for a missing read; fail closed if the contract is violated.
        Ok(Err(SecretState::Readable)) => Err(CredentialAvailability::VaultUnavailable),
        Ok(Ok(lease)) => Ok(lease),
    }
}

/// The stored Google lines, switched-off ones included, in stored order.
pub(crate) fn stored_google_lines<A>(settings: &SettingsHandle<A>) -> Result<Vec<ProtectedKeyLine>, IpcError>
where
    A: SettingsAuthorizer + 'static,
{
    let leases = settings.read_google_key_leases().map_err(google_key_save_error)?;
    let mut lines = Vec::with_capacity(leases.len());
    for lease in leases {
        let text = std::str::from_utf8(lease.as_bytes()).map_err(|_| IpcError::new(
            "credential_invalid_encoding", "stored Google key is not valid UTF-8", false
        ))?;
        lines.push(ProtectedKeyLine::new(text.to_owned()));
    }
    Ok(lines)
}

/// Saves Google key lines without creating any unprotected String copies.
fn save_google_lines<A>(settings: &SettingsHandle<A>, lines: &[ProtectedKeyLine]) -> Result<(), IpcError>
where
    A: SettingsAuthorizer + 'static,
{
    settings.update_google_key_leases(|keys| {
        *keys = lines.iter()
            .map(|line| Zeroizing::new(line.as_bytes().to_vec()))
            .collect();
        Ok(())
    }).map_err(google_key_save_error)
}

fn legacy_state(report: &ConnectionReport) -> &'static str {
    match report.availability {
        Some(value) if value != CredentialAvailability::Available => value.code(),
        _ => match report.validation {
            ProviderValidation::Unknown => "unknown",
            ProviderValidation::Accepted | ProviderValidation::RateLimited => "configured",
            ProviderValidation::RejectedByProvider => "rejected_by_provider",
            ProviderValidation::Unreachable => "provider_unreachable",
        },
    }
}

fn reply(report: &ConnectionReport) -> Value {
    json!({
        "provider_id": report.provider,
        "state": legacy_state(report),
        "availability": report.availability.map(CredentialAvailability::code),
        "validation": report.validation.code(),
        "http_status": report.http_status,
    })
}

/// Tests one Google key on its own and reports status only.
fn probe_google_key(key: &str) -> ConnectionReport {
    probe(&ConnectionProbe {
        provider: "google",
        url: GOOGLE_MODELS_URL,
        auth_header: Some(("x-goog-api-key", key)),
        timeout: TIMEOUT,
        allow_loopback: false,
        allow_public_https: true,
    })
}

pub fn register<A>(
    d: &mut Dispatcher,
    registry: Arc<RouteRegistry>,
    settings: SettingsHandle<A>,
    data_dir: std::path::PathBuf,
) -> Result<(), String>
where
    A: SettingsAuthorizer + 'static,
{
    let add_settings = settings.clone();
    d.register_mut(
        "providers.add_google_keys",
        Box::new(move |r| {
            let incoming = take_secret_text(&mut r.payload)
                .filter(|value| !value.as_str().trim().is_empty())
                .ok_or_else(|| IpcError::new("invalid_payload", "value is required", false))?;
            let (added, total) = add_settings.update_google_key_leases(|keys| {
                let existing_lines: Vec<&str> = keys.iter().map(|key| {
                    std::str::from_utf8(key.as_slice())
                        .map_err(|_| SettingsError::SecretUnavailable)
                }).collect::<Result<_, _>>()?;
                let existing = ProtectedKeyLine::new(existing_lines.join("\n"));
                let (merged, added) = merge_google_keys(existing.as_str(), incoming.as_str());
                let lines: Vec<Zeroizing<Vec<u8>>> = merged.as_str().lines()
                    .map(|line| Zeroizing::new(line.as_bytes().to_vec()))
                    .collect();
                if lines.len() > MAX_GOOGLE_KEY_COUNT { return Err(SettingsError::TooManyKeys); }
                *keys = lines;
                Ok((added, keys.len()))
            }).map_err(google_key_save_error)?;
            Ok(json!({"added": added, "total": total}))
        }),
    )?;

    let replace_settings = settings.clone();
    let replace_dir = data_dir.clone();
    d.register_mut(
        "providers.replace_google_keys",
        Box::new(move |r| {
            let incoming = take_secret_text(&mut r.payload)
                .filter(|value| !value.as_str().trim().is_empty())
                .ok_or_else(|| IpcError::new("invalid_payload", "value is required", false))?;
            let lines: Vec<Zeroizing<Vec<u8>>> = incoming.as_str().lines().map(str::trim)
                .filter(|line| !line.is_empty())
                .map(|line| Zeroizing::new(line.as_bytes().to_vec()))
                .collect();
            if lines.len() > MAX_GOOGLE_KEY_COUNT {
                return Err(IpcError::new("invalid_payload", "too many Google keys (maximum 1,024)", false));
            }
            let total = lines.len();
            replace_settings.replace_google_key_leases(|keys| {
                *keys = lines;
                Ok(())
            }).map_err(google_key_save_error)?;
            crate::model_commands::reset_legacy_key_projects(&replace_dir);
            Ok(json!({"total": total}))
        }),
    )?;

    let list_settings = settings.clone();
    d.register(
        "providers.list_google_keys",
        Box::new(move |_r| {
            let lines = stored_google_lines(&list_settings)?;
            let total = lines.len();
            let mut entries = Vec::with_capacity(total.min(MAX_LISTED_GOOGLE_KEYS));
            let mut probed = 0usize;
            for (position, line) in lines.iter().take(MAX_LISTED_GOOGLE_KEYS).enumerate() {
                if is_disabled(line.as_str()) {
                    // Switched off: shown for control, never tested or tried.
                    entries.push(json!({
                        "index": position + 1,
                        "enabled": false,
                        "state": "disabled",
                        "validation": "disabled",
                        "http_status": Value::Null,
                    }));
                    continue;
                }
                if probed >= MAX_GOOGLE_KEYS_TO_PROBE {
                    entries.push(json!({
                        "index": position + 1,
                        "enabled": true,
                        "state": "not_tested",
                        "validation": "unknown",
                        "http_status": Value::Null,
                    }));
                    continue;
                }
                let report = probe_google_key(key_text(line.as_str()));
                probed += 1;
                entries.push(json!({
                    "index": position + 1,
                    "enabled": true,
                    "state": legacy_state(&report),
                    "validation": report.validation.code(),
                    "http_status": report.http_status,
                }));
            }
            Ok(json!({"keys": entries, "total": total, "listed": entries.len()}))
        }),
    )?;

    let remove_settings = settings.clone();
    let remove_dir = data_dir.clone();
    d.register(
        "providers.remove_google_key",
        Box::new(move |r| {
            let index = r
                .payload
                .get("index")
                .and_then(Value::as_u64)
                .and_then(|value| usize::try_from(value).ok())
                .ok_or_else(|| IpcError::new("invalid_payload", "index is required", false))?;
            let lines = stored_google_lines(&remove_settings)?;
            let remaining = remove_key_at(&lines, index).ok_or_else(|| {
                IpcError::new("invalid_payload", "no stored key has that index", false)
            })?;
            save_google_lines(&remove_settings, &remaining)?;
            crate::model_commands::forget_key(&remove_dir, index);
            Ok(json!({"removed": true, "remaining": remaining.len()}))
        }),
    )?;

    let toggle_settings = settings.clone();
    d.register(
        "providers.set_google_key_enabled",
        Box::new(move |r| {
            let index = r
                .payload
                .get("index")
                .and_then(Value::as_u64)
                .and_then(|value| usize::try_from(value).ok())
                .ok_or_else(|| IpcError::new("invalid_payload", "index is required", false))?;
            let enabled = r
                .payload
                .get("enabled")
                .and_then(Value::as_bool)
                .ok_or_else(|| IpcError::new("invalid_payload", "enabled is required", false))?;
            let lines = stored_google_lines(&toggle_settings)?;
            let updated = set_key_enabled(&lines, index, enabled).ok_or_else(|| {
                IpcError::new("invalid_payload", "no stored key has that index", false)
            })?;
            save_google_lines(&toggle_settings, &updated)?;
            Ok(json!({"index": index, "enabled": enabled}))
        }),
    )?;

    d.register(
        "usage.summary",
        Box::new(move |_r| {
            let s = kira_providers::usage::shared().summary();
            let models: Vec<Value> = s
                .models
                .iter()
                .map(|m| {
                    json!({
                        "model": m.model,
                        "requests_day": m.requests_day,
                        "requests_month": m.requests_month,
                        "tokens_month": m.tokens_month,
                        "rpd": m.rpd,
                        "monthly_cap": m.monthly_cap,
                        "avg_is_estimate": m.avg_is_estimate,
                        "last_error": m.last_error.as_ref().map(|error| error.to_json()),
                    })
                })
                .collect();
            Ok(json!({
                "used": s.used,
                "by_provider": s.by_provider,
                "by_key": s.by_key,
                "monthly_cap": s.monthly_cap,
                "models": models,
                "catalog": kira_providers::usage::catalog_json(),
            }))
        }),
    )?;
    d.register(
        "providers.test_connection",
        Box::new(move |r| {
            let id = r
                .payload
                .get("provider_id")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .ok_or_else(|| IpcError::new("invalid_payload", "provider_id is required", false))?
                .to_owned();
            let user = registry.user_provider(&id);
            let local = user.as_ref().is_some_and(|(_, local)| *local);
            let target = target_for(&id, user)
                .ok_or_else(|| IpcError::new("invalid_payload", "unknown provider", false))?;
            let secret = if id == "google" {
                match settings.read_google_key_leases() {
                    Ok(leases) => {
                        let selected = leases.into_iter().find(|lease| {
                            std::str::from_utf8(lease.as_bytes())
                                .ok().is_some_and(|text| !first_key(text).is_empty())
                        });
                        selected.map(Ok).unwrap_or(Err(CredentialAvailability::NotConfigured))
                    }
                    Err(SettingsError::SecretUnavailable) => Err(CredentialAvailability::UnreadableForThisUser),
                    Err(_) => Err(CredentialAvailability::VaultUnavailable),
                }
            } else {
                read_secret(&settings, &format!("providers.{id}.api_key"))
            };
            let report = match secret {
                Ok(lease) => {
                    let stored = lease.as_str().map_err(|_| {
                        IpcError::new(
                            "credential_invalid_encoding",
                            "stored credential is not valid UTF-8",
                            false,
                        )
                    })?;
                    let key = first_key(stored);
                    let bearer = target
                        .bearer
                        .then(|| Zeroizing::new(format!("Bearer {key}")));
                    let header_value = bearer.as_ref().map(|value| value.as_str()).unwrap_or(key);
                    let mut report = probe(&ConnectionProbe {
                        provider: &id,
                        url: &target.url,
                        auth_header: Some((target.header, header_value)),
                        timeout: TIMEOUT,
                        allow_loopback: local,
                        allow_public_https: !local,
                    });
                    report.availability = Some(CredentialAvailability::Available);
                    drop((lease, bearer));
                    report
                }
                Err(CredentialAvailability::NotConfigured) if local => {
                    let mut report = probe(&ConnectionProbe {
                        provider: &id,
                        url: &target.url,
                        auth_header: None,
                        timeout: TIMEOUT,
                        allow_loopback: local,
                        allow_public_https: !local,
                    });
                    report.availability = Some(CredentialAvailability::NotConfigured);
                    report
                }
                Err(value) => ConnectionReport {
                    provider: id.clone(),
                    availability: Some(value),
                    validation: ProviderValidation::Unknown,
                    http_status: None,
                },
            };
            Ok(reply(&report))
        }),
    )?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn google_key_save_errors_explain_vault_and_capacity_failures_without_secret_data() {
        let vault = google_key_save_error(SettingsError::SecretVaultUnavailable);
        assert_eq!(vault.code, "credential_store_unavailable");
        assert!(vault.message.contains("Windows Credential Manager"));
        assert!(!vault.message.contains("api_key"));

        let oversized = google_key_save_error(SettingsError::SecretTooLong);
        assert_eq!(oversized.code, "credential_too_large");
        assert!(oversized.message.contains("2,560-byte"));

        let conflict = google_key_save_error(SettingsError::ConcurrentUpdate);
        assert_eq!(conflict.code, "settings_conflict");
        assert!(conflict.recoverable);
    }

    #[test]
    fn models_url_covers_v1_openai_and_plain_bases() {
        assert_eq!(
            models_url("https://api.openai.com/v1"),
            "https://api.openai.com/v1/models"
        );
        assert_eq!(
            models_url("https://api.openai.com/v1/"),
            "https://api.openai.com/v1/models"
        );
        assert_eq!(
            models_url("https://generativelanguage.googleapis.com/v1beta/openai"),
            "https://generativelanguage.googleapis.com/v1beta/openai/models"
        );
        assert_eq!(
            models_url("http://127.0.0.1:1234"),
            "http://127.0.0.1:1234/v1/models"
        );
    }

    #[test]
    fn built_in_google_uses_the_key_header_and_user_providers_use_bearer() {
        let google = target_for("google", None).unwrap();
        assert_eq!((google.header, google.bearer), ("x-goog-api-key", false));
        let custom = target_for(
            "custom-x",
            Some(("https://api.example.com/v1".into(), false)),
        )
        .unwrap();
        assert_eq!((custom.header, custom.bearer), ("Authorization", true));
        assert_eq!(custom.url, "https://api.example.com/v1/models");
    }

    #[test]
    fn unknown_provider_has_no_target() {
        assert!(target_for("custom-missing", None).is_none());
        assert!(target_for("ollama", None).is_none());
    }

    #[test]
    fn first_key_skips_blank_and_switched_off_lines() {
        assert_eq!(first_key("\n  gsk_first \ngsk_second\n"), "gsk_first");
        assert_eq!(first_key("#gsk_off\ngsk_on"), "gsk_on");
        assert_eq!(first_key("gsk_only"), "gsk_only");
        assert_eq!(first_key(" \n\n"), "");
        assert_eq!(first_key("#gsk_off"), "");
    }

    fn secret_lines(values: &[&str]) -> Vec<ProtectedKeyLine> {
        values.iter().map(|value| ProtectedKeyLine::new((*value).to_owned())).collect()
    }

    #[test]
    fn secret_payload_moves_its_original_string_into_zeroizing_storage() {
        let mut payload = serde_json::Map::from_iter([(
            "value".to_owned(),
            Value::String("canary-google-key".to_owned()),
        )]);
        let original = payload["value"].as_str().unwrap().as_ptr();
        let secret = take_secret_text(&mut payload).expect("secret value");
        assert_eq!(secret.as_str(), "canary-google-key");
        assert_eq!(secret.as_str().as_ptr(), original);
        assert_eq!(payload["value"], "");
        assert_eq!(format!("{secret:?}"), "ProtectedKeyLine([REDACTED])");
        assert!(!format!("{secret:?}").contains("canary-google-key"));
    }

    #[test]
    fn adding_keys_keeps_existing_keys_and_skips_duplicates() {
        let (merged, added) = merge_google_keys("key-a\nkey-b", "key-c\nkey-a\n\n key-d ");
        assert_eq!(merged.as_str(), "key-a\nkey-b\nkey-c\nkey-d");
        assert_eq!(added, 2);
    }

    #[test]
    fn adding_to_an_empty_credential_stores_only_the_new_keys() {
        let (merged, added) = merge_google_keys("", "key-one\nkey-two");
        assert_eq!(merged.as_str(), "key-one\nkey-two");
        assert_eq!(added, 2);
    }

    #[test]
    fn adding_only_duplicates_changes_nothing() {
        let (merged, added) = merge_google_keys("key-a\nkey-b", "key-b\nkey-a");
        assert_eq!(merged.as_str(), "key-a\nkey-b");
        assert_eq!(added, 0);
    }

    #[test]
    fn removing_a_key_keeps_the_others_in_order() {
        let lines = secret_lines(&["a", "#b", "c"]);
        let removed = remove_key_at(&lines, 2).unwrap();
        assert_eq!(removed.iter().map(|line| line.as_str()).collect::<Vec<_>>(), vec!["a", "c"]);
        let removed = remove_key_at(&lines, 1).unwrap();
        assert_eq!(removed.iter().map(|line| line.as_str()).collect::<Vec<_>>(), vec!["#b", "c"]);
    }

    #[test]
    fn removing_an_out_of_range_position_is_refused() {
        let lines = secret_lines(&["a"]);
        assert!(remove_key_at(&lines, 0).is_none());
        assert!(remove_key_at(&lines, 2).is_none());
        assert!(remove_key_at(&[], 1).is_none());
    }

    #[test]
    fn switching_a_key_off_and_on_keeps_its_text() {
        let lines = secret_lines(&["a", "b"]);
        let off = set_key_enabled(&lines, 2, false).unwrap();
        assert_eq!(off.iter().map(|line| line.as_str()).collect::<Vec<_>>(), vec!["a", "#b"]);
        assert!(is_disabled(off[1].as_str()));
        let on = set_key_enabled(&off, 2, true).unwrap();
        assert_eq!(on.iter().map(|line| line.as_str()).collect::<Vec<_>>(), vec!["a", "b"]);
    }

    #[test]
    fn switching_off_twice_does_not_double_the_marker() {
        let lines = secret_lines(&["#a"]);
        let switched = set_key_enabled(&lines, 1, false).unwrap();
        assert_eq!(switched[0].as_str(), "#a");
    }

    #[test]
    fn switching_an_out_of_range_position_is_refused() {
        let lines = secret_lines(&["a"]);
        assert!(set_key_enabled(&lines, 0, true).is_none());
        assert!(set_key_enabled(&lines, 2, false).is_none());
    }

    #[test]
    fn reply_contains_state_code_and_status_only() {
        let value = reply(&ConnectionReport {
            provider: "custom-x".into(),
            availability: Some(CredentialAvailability::Available),
            validation: ProviderValidation::RejectedByProvider,
            http_status: Some(401),
        });
        assert_eq!(
            value,
            json!({
                "provider_id": "custom-x",
                "state": "rejected_by_provider",
                "availability": "available",
                "validation": "rejected_by_provider",
                "http_status": 401
            })
        );
    }
}
