//! `settings.*` handlers over the single Settings owner in `kira_app`.
use crate::chat::HostEvent;
use kira_app::events::EventHub;
use kira_app::settings::{SettingsAuthorizer, SettingsChangeSink, SettingsChanged, SettingsError, SettingsHandle, SettingsOperation, MAX_SECRET_LEN};
use kira_core::boundary::IntoEnvelope;
use kira_ipc::dispatch::Dispatcher;
use kira_ipc::envelope::{CommandRequest, IpcError, Scope};
use serde_json::{json, Value};
use std::collections::HashSet;
use std::sync::{Arc, Mutex};
use std::sync::atomic::{compiler_fence, Ordering};

/// Keys that widen what Kira may do or reach. They change only with a one-shot approval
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
    pub fn grant(&self, key: &str) {
        if let Ok(mut g) = self.grants.lock() {
            g.insert(key.into());
        }
    }
}

pub(crate) struct HostSettingsChangeSink(pub(crate) Arc<EventHub<HostEvent>>);

impl SettingsChangeSink for HostSettingsChangeSink {
    fn publish(&self, change: SettingsChanged) {
        let apply_mode = match change.apply_mode {
            kira_app::settings::ApplyMode::Live => "live",
            kira_app::settings::ApplyMode::NextUse => "next_use",
            kira_app::settings::ApplyMode::Restart => "restart",
        };
        self.0.publish(HostEvent {
            event_type: "settings_changed",
            scope: Scope { character_id: change.character_id, session_id: None },
            payload: serde_json::json!({
                "key": change.key,
                "apply_mode": apply_mode,
                "revision": change.revision,
            }),
        });
    }
}

impl SettingsAuthorizer for HostSettingsAuthorizer {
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

/// Owns the incoming plaintext buffer and clears it on every exit path.
struct SecretInput(Vec<u8>);

impl SecretInput {
    fn as_bytes(&self) -> &[u8] {
        &self.0
    }

    fn len(&self) -> usize {
        self.0.len()
    }
}

impl Drop for SecretInput {
    fn drop(&mut self) {
        for byte in &mut self.0 {
            // Volatile writes prevent the compiler from eliding the clear.
            unsafe { std::ptr::write_volatile(byte, 0) };
        }
        compiler_fence(Ordering::SeqCst);
    }
}

fn map(e: SettingsError) -> IpcError {
    let retry = matches!(e, SettingsError::ConcurrentUpdate | SettingsError::NotReady);
    IpcError::new(e.code(), e.safe_message(), retry)
}

fn s<'a>(r: &'a CommandRequest, k: &str) -> Option<&'a str> {
    r.payload.get(k).and_then(Value::as_str)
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
            let scope = r.character_id.clone();
            let mut values = hh
                .with(|st| st.get_many(&keys, scope.as_deref()))
                .map_err(map)?;
            if keys.iter().any(|k| k == ACTIVE_CHARACTER_KEY) {
                // fail closed: no registry answer means no stale second copy is served
                let active = active_character().ok_or_else(|| {
                    IpcError::new("not_ready", "Active character is unavailable", true)
                })?;
                values.insert(ACTIVE_CHARACTER_KEY.to_owned(), Value::String(active));
            }
            Ok(json!({"values": values}))
        }),
    )?;
    let hh = h.clone();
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
        let scope = s(r, "character_id").map(String::from).or_else(|| r.character_id.clone());
        let w = hh.with(|st| st.set(&key, value, scope.as_deref())).map_err(map)?;
        Ok(json!({"key": w.key, "value": w.value, "apply_mode": format!("{:?}", w.apply_mode), "revision": w.revision}))
    }))?;
    let hh = h.clone();
    d.register(
        "settings.set_secret",
        Box::new(move |mut r| {
            let key = s(r, "secret_key").unwrap_or_default().to_string();
            let provider = s(r, "provider_id")
                .filter(|p| !p.is_empty())
                .map(String::from);
            let value = match r.payload.remove("value") {
                Some(Value::String(value)) => SecretInput(value.into_bytes()),
                _ => SecretInput(Vec::new()),
            };
            if value.len() > MAX_SECRET_LEN {
                return Err(map(SettingsError::SecretTooLong));
            }
            let w = hh
                .with(|st| st.set_secret(&key, value.as_bytes(), provider.as_deref()))
                .map_err(map)?;
            // only presence ever leaves the Core
            Ok(json!({"key": w.key, "configured": w.configured, "revision": w.revision}))
        }),
    )?;
    let hh = h.clone();
    d.register(
        "settings.catalog",
        Box::new(move |_| Ok(json!({"catalog": hh.with(|st| Ok(st.catalog())).map_err(map)?}))),
    )?;
    let hh = h.clone();
    d.register(
        "settings.search",
        Box::new(move |r| {
            let q = s(r, "query").unwrap_or_default().to_string();
            let limit = r.payload.get("limit").and_then(Value::as_u64).unwrap_or(50) as usize;
            Ok(json!({"results": hh.with(|st| st.search(&q, limit)).map_err(map)?}))
        }),
    )?;
    let hh = h.clone();
    d.register(
        "settings.reset",
        Box::new(move |r| {
            let (key, group) = (
                s(r, "key").map(String::from),
                s(r, "group").map(String::from),
            );
            let scope = s(r, "character_id")
                .map(String::from)
                .or_else(|| r.character_id.clone());
            let w = hh
                .with(|st| st.reset(key.as_deref(), group.as_deref(), scope.as_deref()))
                .map_err(map)?;
            Ok(json!({"reset": w.reset, "revision": w.revision}))
        }),
    )?;
    let export_handle = h.clone();
    d.register(
        "settings.export",
        Box::new(move |_| {
            Ok(json!({"document": export_handle.with(|st| Ok(st.export())).map_err(map)?}))
        }),
    )?;
    d.register(
        "settings.import",
        Box::new(move |r| {
            let document = r
                .payload
                .get("document")
                .cloned()
                .ok_or_else(|| IpcError::new("invalid_argument", "Missing settings document", false))?;
            let result = h
                .with(|st| st.import(&document))
                .map_err(map)?;
            Ok(json!({
                "imported_keys": result.imported_keys,
                "revision": result.revision,
                "warnings": result.warnings
            }))
        }),
    )
}
