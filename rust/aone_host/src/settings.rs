//! `settings.*` handlers over the single Settings owner in `aone_app`.
use crate::chat::HostEvent;
use crate::settings_runtime::SettingsHandle;
use aone_app::events::EventHub;
use aone_app::settings::{
    SettingsAuthorizer, SettingsChangeSink, SettingsChanged, SettingsError, SettingsOperation,
    MAX_SECRET_LEN,
};
use aone_core::boundary::IntoEnvelope;
use aone_ipc::dispatch::Dispatcher;
use aone_ipc::envelope::{CommandRequest, IpcError, Scope};
use serde_json::{json, Value};
use std::collections::HashSet;
use std::sync::{Arc, Mutex};

/// Keys that widen what AOne may do or reach. They change only with a one-shot approval
/// recorded through `grant`; there is no permissive default.
pub const PROTECTED_KEYS: [&str; 9] = [
    "network_policy",
    "tools_allowed_paths",
    "tools_mode",
    "mcp_mode",
    "role_provider_allowlist",
    "role_route_models",
    "desktop_vision_enabled",
    "desktop_vision_allowlist",
    "desktop_vision_blocklist",
];

#[derive(Default)]
pub struct HostSettingsAuthorizer {
    grants: Mutex<HashSet<String>>,
}

impl HostSettingsAuthorizer {
    fn grant_once(&self, key: &str) -> Result<(), SettingsError> {
        if !PROTECTED_KEYS.contains(&key) {
            return Err(SettingsError::Unauthorized);
        }
        let mut grants = self
            .grants
            .lock()
            .map_err(|_| SettingsError::LockPoisoned)?;
        grants.insert(key.to_owned());
        Ok(())
    }
}

pub(crate) struct HostSettingsChangeSink(pub(crate) Arc<EventHub<HostEvent>>);

impl SettingsChangeSink for HostSettingsChangeSink {
    fn publish(&self, change: SettingsChanged) {
        let apply_mode = match change.apply_mode {
            aone_app::settings::ApplyMode::Live => "live",
            aone_app::settings::ApplyMode::NextUse => "next_use",
            aone_app::settings::ApplyMode::Restart => "restart",
        };
        self.0.publish(HostEvent {
            event_type: "settings_changed",
            scope: Scope {
                character_id: change.character_id,
                session_id: None,
            },
            payload: serde_json::json!({
                "key": change.key,
                "apply_mode": apply_mode,
                "generation": change.generation,
            }),
        });
    }
}

impl SettingsAuthorizer for HostSettingsAuthorizer {
    fn grant_once(&self, key: &str) -> Result<(), SettingsError> {
        HostSettingsAuthorizer::grant_once(self, key)
    }

    fn authorize(&self, key: &str, op: SettingsOperation) -> Result<(), SettingsError> {
        let top = key.split('.').next().unwrap_or(key);
        // a bulk import/reset can touch protected keys, so it needs the same approval
        let protected = PROTECTED_KEYS.contains(&top) || op == SettingsOperation::Import;
        if !protected {
            return Ok(());
        }
        let mut g = self
            .grants
            .lock()
            .map_err(|_| SettingsError::LockPoisoned)?;
        if g.remove(key) {
            Ok(())
        } else {
            Err(SettingsError::Unauthorized)
        }
    }
}

/// Owns the incoming plaintext buffer and zeroizes it on every exit path. No Debug/Clone.
struct SecretInput(zeroize::Zeroizing<Vec<u8>>);

impl SecretInput {
    fn new(bytes: Vec<u8>) -> Self {
        Self(zeroize::Zeroizing::new(bytes))
    }

    fn as_bytes(&self) -> &[u8] {
        &self.0
    }

    fn len(&self) -> usize {
        self.0.len()
    }
}

fn map(e: SettingsError) -> IpcError {
    let retry = matches!(e, SettingsError::ConcurrentUpdate | SettingsError::NotReady);
    IpcError::new(e.code(), e.safe_message(), retry)
}

fn s<'a>(r: &'a CommandRequest, k: &str) -> Option<&'a str> {
    r.payload.get(k).and_then(Value::as_str)
}

fn requested_character_scope(
    r: &CommandRequest,
    active_character: &ActiveCharacterSource,
) -> Result<Option<String>, IpcError> {
    let payload_character = s(r, "character_id");
    if let (Some(envelope), Some(payload)) = (r.character_id.as_deref(), payload_character) {
        if envelope != payload {
            return Err(IpcError::new(
                "scope_mismatch",
                "character does not match the request scope",
                false,
            ));
        }
    }

    let requested = payload_character
        .map(String::from)
        .or_else(|| r.character_id.clone());
    let Some(requested) = requested else {
        return Ok(None);
    };
    let active = active_character()
        .ok_or_else(|| IpcError::new("not_ready", "Active character is unavailable", true))?;
    if requested != active {
        return Err(IpcError::new(
            "unknown_character",
            "only AOne is available",
            false,
        ));
    }
    Ok(Some(active))
}

/// Reads the active character from its single durable owner (the profile registry).
pub type ActiveCharacterSource = Arc<dyn Fn() -> Option<String> + Send + Sync>;

/// `active_character_id` is a projection of the profile registry, never a second persisted value.
const ACTIVE_CHARACTER_KEY: &str = "active_character_id";

pub fn register<A>(
    d: &mut Dispatcher,
    h: SettingsHandle<A>,
    active_character: ActiveCharacterSource,
) -> Result<(), String>
where
    A: SettingsAuthorizer + 'static,
{
    let hh = h.clone();
    let active_for_get = Arc::clone(&active_character);
    d.register(
        "settings.get",
        Box::new(move |r| {
            let keys: Vec<String> = r
                .payload
                .get("keys")
                .and_then(Value::as_array)
                .map(|a| {
                    a.iter()
                        .filter_map(|v| v.as_str().map(String::from))
                        .collect()
                })
                .unwrap_or_default();
            let scope = requested_character_scope(r, &active_for_get)?;
            let mut values = hh.get_many(&keys, scope.as_deref()).map_err(map)?;
            if keys.iter().any(|k| k == ACTIVE_CHARACTER_KEY) {
                // fail closed: no registry answer means no stale second copy is served
                let active = active_for_get().ok_or_else(|| {
                    IpcError::new("not_ready", "Active character is unavailable", true)
                })?;
                values.insert(ACTIVE_CHARACTER_KEY.to_owned(), Value::String(active));
            }
            Ok(json!({"values": values}))
        }),
    )?;
    let hh = h.clone();
    let active_for_set = Arc::clone(&active_character);
    d.register("settings.set", Box::new(move |r| {
        let key = s(r, "key").unwrap_or_default().to_string();
        if key == ACTIVE_CHARACTER_KEY {
            return Err(IpcError::new(
                "invalid_argument",
                "The active character is changed with character.set_active",
                false,
            ));
        }
        let value = r.payload.get("value").cloned().unwrap_or(Value::Null);
        let scope = requested_character_scope(r, &active_for_set)?;
        let w = hh.set(&key, value, scope.as_deref()).map_err(map)?;
        Ok(json!({"key": w.key, "value": w.value, "apply_mode": format!("{:?}", w.apply_mode), "revision": w.revision, "generation": w.generation}))
    }))?;
    let hh = h.clone();
    d.register(
        "settings.set_secret",
        Box::new(move |r| {
            let key = s(r, "secret_key").unwrap_or_default().to_string();
            let provider = s(r, "provider_id")
                .filter(|p| !p.is_empty())
                .map(String::from);
            let value = SecretInput::new(s(r, "value").unwrap_or_default().as_bytes().to_vec());
            if value.len() > MAX_SECRET_LEN {
                return Err(map(SettingsError::SecretTooLong));
            }
            let w = hh
                .set_secret(&key, value.as_bytes(), provider.as_deref())
                .map_err(map)?;
            // only presence ever leaves the Core
            Ok(json!({"key": w.key, "configured": w.configured, "revision": w.revision, "generation": w.generation}))
        }),
    )?;
    let hh = h.clone();
    d.register(
        "settings.catalog",
        Box::new(move |_| Ok(json!({"catalog": hh.catalog().map_err(map)?}))),
    )?;
    let hh = h.clone();
    d.register(
        "settings.search",
        Box::new(move |r| {
            let q = s(r, "query").unwrap_or_default().to_string();
            let limit = r.payload.get("limit").and_then(Value::as_u64).unwrap_or(50) as usize;
            Ok(json!({"results": hh.search(&q, limit).map_err(map)?}))
        }),
    )?;
    let hh = h.clone();
    let active_for_reset = Arc::clone(&active_character);
    d.register(
        "settings.reset",
        Box::new(move |r| {
            let (key, group) = (
                s(r, "key").map(String::from),
                s(r, "group").map(String::from),
            );
            let scope = requested_character_scope(r, &active_for_reset)?;
            let w = hh
                .reset(key.as_deref(), group.as_deref(), scope.as_deref())
                .map_err(map)?;
            Ok(json!({"reset": w.reset, "revision": w.revision, "generation": w.generation}))
        }),
    )?;
    let export_handle = h.clone();
    d.register(
        "settings.export",
        Box::new(move |_| Ok(json!({"document": export_handle.export().map_err(map)?}))),
    )?;
    d.register(
        "settings.import",
        Box::new(move |r| {
            let document = r.payload.get("document").cloned().ok_or_else(|| {
                IpcError::new("invalid_argument", "Missing settings document", false)
            })?;
            let result = h.import(&document).map_err(map)?;
            Ok(json!({
                "imported_keys": result.imported_keys,
                "revision": result.revision,
                "generation": result.generation,
                "warnings": result.warnings
            }))
        }),
    )
}

#[cfg(test)]
mod authorization_tests {
    use super::*;

    #[test]
    fn protected_setting_requires_a_single_owner_grant() {
        let authorizer = HostSettingsAuthorizer::default();
        assert!(matches!(
            authorizer.authorize("desktop_vision_enabled", SettingsOperation::Write),
            Err(SettingsError::Unauthorized)
        ));
        assert!(authorizer.grant_once("desktop_vision_enabled").is_ok());
        assert!(authorizer
            .authorize("desktop_vision_enabled", SettingsOperation::Write)
            .is_ok());
        assert!(matches!(
            authorizer.authorize("desktop_vision_enabled", SettingsOperation::Write),
            Err(SettingsError::Unauthorized)
        ));
    }

    #[test]
    fn one_shot_grant_cannot_be_created_for_an_unprotected_key() {
        let authorizer = HostSettingsAuthorizer::default();
        assert!(matches!(
            authorizer.grant_once("eye_mode_profile"),
            Err(SettingsError::Unauthorized)
        ));
    }
}

#[cfg(test)]
mod owner_confirmed_settings_tests {
    use super::*;

    #[test]
    fn vision_setting_and_allowlist_writes_need_one_shot_owner_confirmation() {
        let directory = tempfile::tempdir().expect("settings directory");
        let path = directory.path().join("settings.json");
        let service = crate::settings_runtime::SettingsRuntimeService::new(
            &path,
            HostSettingsAuthorizer::default(),
        );
        let handle = service.handle();
        let mut runtime = aone_app::RuntimeBuilder::new()
            .register(service)
            .build()
            .expect("settings runtime");
        runtime.start().expect("settings runtime starts");

        assert!(matches!(
            handle.set("desktop_vision_enabled", serde_json::json!(true), None),
            Err(SettingsError::Unauthorized)
        ));
        handle
            .set_with_owner_confirmation("desktop_vision_enabled", serde_json::json!(true), None)
            .expect("explicit owner action authorizes exactly one Eye setting write");
        assert_eq!(
            handle
                .get("desktop_vision_enabled", None)
                .expect("read Eye setting"),
            serde_json::json!(true)
        );
        assert!(matches!(
            handle.set("desktop_vision_enabled", serde_json::json!(false), None),
            Err(SettingsError::Unauthorized)
        ));
        handle
            .set_with_owner_confirmation("desktop_vision_enabled", serde_json::json!(false), None)
            .expect("a second explicit action is required");

        assert!(matches!(
            handle.append_unique_string("desktop_vision_allowlist", "exe:game.exe", None),
            Err(SettingsError::Unauthorized)
        ));
        handle
            .append_unique_string_with_owner_confirmation(
                "desktop_vision_allowlist",
                "exe:game.exe",
                None,
            )
            .expect("explicit owner action authorizes one privacy-rule write");
        assert_eq!(
            handle
                .get("desktop_vision_allowlist", None)
                .expect("read Vision allowlist"),
            serde_json::json!(["exe:game.exe"])
        );
    }
}
