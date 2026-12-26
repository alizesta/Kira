//! `providers.*`: route selection plus a persisted registry of user-added providers/routes.
//! Built-in routes are read-only. User routes are recorded but never offered to the planner until
//! a driver for them exists (KRP-018), so adding one cannot widen network reach.
use aone_app::settings::{SettingsAuthorizer};
use crate::settings_runtime::{SettingsHandle};
use aone_chat::route::{Kind, Route};
use aone_chat::gateway::{ModelProvider, ModelRequest, RouteLimits};
use aone_chat::retry::ProviderError;
use aone_providers::credential::{CredentialAvailability, SecretLease};
use aone_providers::gemini::{GeminiProvider, GoogleKeySource, KeySource};
use aone_ipc::dispatch::Dispatcher;
use aone_ipc::envelope::IpcError;
use serde_json::{json, Value};
use std::path::PathBuf;
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};
use std::time::Duration;

fn bad(m: &str) -> IpcError {
    IpcError::new("invalid_payload", m, false)
}

/// User-added providers and routes, persisted atomically in `providers_user.json`.
pub struct RouteRegistry {
    base: Vec<Route>,
    path: PathBuf,
    user: Mutex<Value>,
    load_error: Option<&'static str>,
}

/// BUG-054: structural validation with `url::Url`. Credentials (userinfo), any query and any
/// fragment are rejected before anything is persisted; the returned string is the cleaned URL.
fn clean_url(u: &str) -> Option<String> {
    let u = u.trim();
    if u.chars().any(char::is_control) {
        return None;
    }
    let parsed = url::Url::parse(u).ok()?;
    let ok = matches!(parsed.scheme(), "http" | "https")
        && parsed.host_str().is_some_and(|h| !h.is_empty())
        && parsed.username().is_empty()
        && parsed.password().is_none()
        && parsed.query().is_none()
        && parsed.fragment().is_none();
    ok.then(|| u.to_owned())
}

/// Plain HTTP is accepted only for loopback hosts; remote endpoints must use HTTPS.
fn clean_user_url(u: &str) -> Option<String> {
    let cleaned = clean_url(u)?;
    let parsed = url::Url::parse(&cleaned).ok()?;
    if parsed.scheme() == "https" {
        return Some(cleaned);
    }
    let loopback = match parsed.host()? {
        url::Host::Domain(d) => d.eq_ignore_ascii_case("localhost"),
        url::Host::Ipv4(ip) => ip.is_loopback(),
        url::Host::Ipv6(ip) => ip.is_loopback(),
    };
    loopback.then_some(cleaned)
}

impl RouteRegistry {
    pub fn open(base: Vec<Route>, path: PathBuf) -> Self {
        Self::open_with_legacy(base, path, &Value::Null, &Value::Null)
    }

    /// Load the current registry when present; otherwise adapt legacy Settings routes in memory.
    /// Credentials remain exclusively in the Settings owner's protected secret store.
    pub fn open_with_legacy(
        base: Vec<Route>,
        path: PathBuf,
        legacy_providers: &Value,
        legacy_routes: &Value,
    ) -> Self {
        let empty = || json!({"providers": [], "routes": []});
        let (user, load_error) = match std::fs::read_to_string(&path) {
            Ok(text) => match serde_json::from_str::<Value>(&text) {
                Ok(value)
                    if value.get("providers").is_some_and(Value::is_array)
                        && value.get("routes").is_some_and(Value::is_array) =>
                {
                    (value, None)
                }
                _ => (empty(), Some("provider registry is corrupt; the original file was preserved")),
            },
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                (Self::legacy_registry(legacy_providers, legacy_routes), None)
            }
            Err(_) => (empty(), Some("provider registry could not be read; the original file was preserved")),
        };
        Self { base, path, user: Mutex::new(user), load_error }
    }

    fn legacy_registry(providers: &Value, routes: &Value) -> Value {
        let mut migrated_providers = Vec::new();
        let mut migrated_routes = Vec::new();
        if let Some(map) = providers.as_object() {
            for (id, provider) in map {
                if !id.starts_with("custom-") {
                    continue;
                }
                let Some(base_url) = provider.get("base_url").and_then(Value::as_str)
                    .and_then(clean_url) else { continue };
                migrated_providers.push(json!({
                    "provider_id": id,
                    "label": provider.get("label").or_else(|| provider.get("name"))
                        .and_then(Value::as_str).unwrap_or(id),
                    "base_url": base_url,
                    "local": provider.get("local").and_then(Value::as_bool).unwrap_or(false),
                    "enabled": provider.get("enabled").and_then(Value::as_bool).unwrap_or(true)
                }));
            }
        }
        if let Some(items) = routes.as_array() {
            for route in items {
                let (Some(id), Some(provider_id), Some(model)) = (
                    route.get("id").and_then(Value::as_str),
                    route.get("provider").and_then(Value::as_str),
                    route.get("model").and_then(Value::as_str),
                ) else { continue };
                if !provider_id.starts_with("custom-") { continue; }
                let mut migrated = json!({
                    "route_id": id,
                    "provider_id": provider_id,
                    "model": model,
                    "enabled": route.get("enabled").and_then(Value::as_bool).unwrap_or(true)
                });
                if let Some(timeout) = route.get("timeout").and_then(Value::as_f64) {
                    migrated["timeout_seconds"] = json!(timeout);
                }
                if let Some(cooldown) = route.get("cooldown").and_then(Value::as_f64) {
                    migrated["cooldown_seconds"] = json!(cooldown);
                }
                migrated_routes.push(migrated);
            }
        }
        json!({"providers": migrated_providers, "routes": migrated_routes})
    }

    pub fn is_valid(&self) -> bool {
        self.load_error.is_none()
    }

    pub fn load_error(&self) -> Option<&'static str> {
        self.load_error
    }

    pub fn base(&self) -> &[Route] {
        &self.base
    }

    fn save(&self, v: &Value) -> Result<(), IpcError> {
        let err = || IpcError::new("internal_error", "could not save providers", true);
        let tmp = self.path.with_extension("tmp");
        std::fs::write(&tmp, serde_json::to_vec(v).map_err(|_| err())?).map_err(|_| err())?;
        std::fs::rename(&tmp, &self.path).map_err(|_| err())
    }

    fn with<T>(&self, f: impl FnOnce(&mut Value) -> Result<T, IpcError>) -> Result<T, IpcError> {
        if self.load_error.is_some() {
            return Err(IpcError::new(
                "registry_corrupt",
                "Provider registry is invalid; the original file was preserved.",
                false,
            ));
        }
        let mut g = self
            .user
            .lock()
            .map_err(|_| IpcError::new("internal_error", "providers unavailable", true))?;
        let mut next = g.clone();
        let out = f(&mut next)?;
        self.save(&next)?;
        *g = next;
        Ok(out)
    }

    fn snapshot(&self) -> Value {
        self.user
            .lock()
            .map(|g| g.clone())
            .unwrap_or_else(|_| json!({"providers": [], "routes": []}))
    }

    /// Enabled user routes of enabled user providers, as planner routes (never built-ins).
    pub fn user_routes(&self) -> Vec<Route> {
        let v = self.snapshot();
        let providers = v["providers"].as_array().cloned().unwrap_or_default();
        v["routes"]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|r| r["enabled"].as_bool().unwrap_or(true))
            .filter_map(|r| {
                let p = providers.iter().find(|p| {
                    p["provider_id"] == r["provider_id"] && p["enabled"].as_bool().unwrap_or(true)
                })?;
                Some(Route {
                        minimal_thinking: false,
                    id: r["route_id"].as_str()?.to_owned(),
                    provider: p["provider_id"].as_str()?.to_owned(),
                    model: r["model"].as_str()?.to_owned(),
                    kind: if p["local"].as_bool().unwrap_or(false) {
                        Kind::Local
                    } else {
                        Kind::Cloud
                    },
                    is_google: false,
                    supports_vision: false,
                    vision_enabled: false,
                })
            })
            .collect()
    }

    /// Resolve bounded per-route overrides from the persisted custom-provider registry.
    /// Built-in routes and malformed/out-of-range values retain Gateway defaults.
    pub fn route_limits(&self, route_id: &str) -> RouteLimits {
        if self.base.iter().any(|route| route.id == route_id) {
            return RouteLimits::default();
        }
        let snapshot = self.snapshot();
        let Some(route) = snapshot["routes"]
            .as_array()
            .into_iter()
            .flatten()
            .find(|route| route["route_id"].as_str() == Some(route_id))
        else {
            return RouteLimits::default();
        };
        let Some(provider_id) = route["provider_id"].as_str() else {
            return RouteLimits::default();
        };
        let provider_enabled = snapshot["providers"]
            .as_array()
            .into_iter()
            .flatten()
            .any(|provider| {
                provider["provider_id"].as_str() == Some(provider_id)
                    && provider["enabled"].as_bool().unwrap_or(true)
            });
        if !provider_enabled || !route["enabled"].as_bool().unwrap_or(true) {
            return RouteLimits::default();
        }
        let bounded_duration = |key: &str, minimum: f64, maximum: f64| {
            let seconds = route.get(key)?.as_f64()?;
            (seconds.is_finite() && seconds >= minimum && seconds <= maximum)
                .then(|| Duration::from_secs_f64(seconds))
        };
        RouteLimits {
            timeout: bounded_duration("timeout_seconds", 1.0, 600.0),
            cooldown: bounded_duration("cooldown_seconds", 0.0, 3600.0),
        }
    }

    /// (base_url, local) of an enabled user provider.
    pub fn user_provider(&self, id: &str) -> Option<(String, bool)> {
        let v = self.snapshot();
        let p = v["providers"]
            .as_array()?
            .iter()
            .find(|p| p["provider_id"] == id && p["enabled"].as_bool().unwrap_or(true))?;
        Some((
            p["base_url"].as_str()?.to_owned(),
            p["local"].as_bool().unwrap_or(false),
        ))
    }

    pub fn route_ids(&self) -> Vec<String> {
        let mut ids: Vec<String> = self.base.iter().map(|r| r.id.clone()).collect();
        if let Some(a) = self.snapshot()["routes"].as_array() {
            ids.extend(
                a.iter()
                    .filter_map(|r| r["route_id"].as_str().map(String::from)),
            );
        }
        ids
    }

    /// Return user Provider identities from the live registry. Unlike snapshot(), this fails
    /// closed on a poisoned lock so startup reconciliation never mistakes a lock failure for
    /// an empty registry and deletes valid credentials.
    pub fn user_provider_ids(&self) -> Result<Vec<String>, IpcError> {
        if self.load_error.is_some() {
            return Err(IpcError::new("registry_corrupt", "Provider registry is invalid.", false));
        }
        let guard = self.user
            .lock()
            .map_err(|_| IpcError::new("internal_error", "providers unavailable", true))?;
        Ok(guard["providers"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|provider| provider["provider_id"].as_str().map(str::to_owned))
            .collect())
    }
}

fn s<'a>(r: &'a aone_ipc::envelope::CommandRequest, k: &str) -> &'a str {
    r.payload.get(k).and_then(Value::as_str).unwrap_or_default()
}

fn find<'a>(v: &'a mut Value, list: &str, key: &str, id: &str) -> Option<&'a mut Value> {
    v[list].as_array_mut()?.iter_mut().find(|x| x[key] == id)
}

type ProviderRegistrar = Arc<dyn Fn(&str) -> Result<(), IpcError> + Send + Sync>;
type ProviderRetirer = Arc<dyn Fn(&str) -> Result<(), IpcError> + Send + Sync>;
type ProviderFinalizer = Arc<dyn Fn(&str) -> Result<(), IpcError> + Send + Sync>;

fn register_crud(
    d: &mut Dispatcher,
    reg: Arc<RouteRegistry>,
    registrar: ProviderRegistrar,
    retirer: ProviderRetirer,
    finalizer: ProviderFinalizer,
) -> Result<(), String> {
    let g = reg.clone();
    let rollback_retire = retirer.clone();
    let rollback_finalize = finalizer.clone();
    d.register(
        "providers.add_provider",
        Box::new(move |r| {
            let label = s(r, "label").trim().to_owned();
            let url = clean_user_url(s(r, "base_url")).ok_or_else(|| bad("base_url must be an https URL (http only for loopback) without credentials, query or fragment"))?;
            let local = r.payload.get("local").and_then(Value::as_bool).unwrap_or(false);
            let model = s(r, "first_model").trim().to_owned();
            let registered_id = Arc::new(Mutex::new(None::<String>));
            let registered_id_for_commit = Arc::clone(&registered_id);
            let result = g.with(|v| {
                let slug: String = label.to_lowercase().chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '-' }).collect();
                let mut id = format!("custom-{slug}");
                // Count up: a fixed suffix looped forever when that id was also taken.
                let mut n = 1usize;
                while v["providers"].as_array().is_some_and(|a| a.iter().any(|p| p["provider_id"] == id.as_str()))
                    || g.base.iter().any(|b| b.provider == id)
                {
                    n += 1;
                    id = format!("custom-{slug}-{n}");
                }
                registrar(&id)?;
                *registered_id_for_commit
                    .lock()
                    .map_err(|_| IpcError::new("internal_error", "provider registration rollback unavailable", true))? =
                    Some(id.clone());
                v["providers"].as_array_mut().map(|a| {
                    a.push(json!({"provider_id": id, "label": label, "base_url": url, "local": local, "enabled": true}))
                });
                if !model.is_empty() {
                    let rid = format!("{id}/{model}");
                    v["routes"].as_array_mut().map(|a| a.push(json!({"route_id": rid, "provider_id": id, "model": model, "label": model, "enabled": true})));
                }
                Ok(json!({"provider_id": id}))
            });

            if result.is_err() {
                let id = registered_id.lock().ok().and_then(|mut value| value.take());
                if let Some(id) = id {
                    if rollback_retire(&id).is_ok() {
                        let _ = rollback_finalize(&id);
                    }
                }
            }
            result
        }),
    )?;
    let g = reg.clone();
    d.register(
        "providers.update_provider",
        Box::new(move |r| {
            let id = s(r, "provider_id").to_owned();
            let ch = r.payload.get("changes").cloned().unwrap_or_default();
            g.with(|v| {
                let p = find(v, "providers", "provider_id", &id)
                    .ok_or_else(|| bad("unknown or built-in provider"))?;
                if let Some(u) = ch.get("base_url").and_then(Value::as_str) {
                    p["base_url"] = json!(clean_user_url(u).ok_or_else(|| bad("invalid base_url"))?);
                }
                if let Some(label) = ch.get("label") {
                    p["label"] = json!(label.as_str().ok_or_else(|| bad("label must be text"))?.trim());
                }
                if let Some(enabled) = ch.get("enabled") {
                    p["enabled"] = json!(enabled.as_bool().ok_or_else(|| bad("enabled must be true or false"))?);
                }
                Ok(json!({"provider_id": id}))
            })
        }),
    )?;
    let g = reg.clone();
    let remove_secret = retirer.clone();
    let finalize_secret = finalizer.clone();
    d.register(
        "providers.remove_provider",
        Box::new(move |r| {
            let id = s(r, "provider_id").to_owned();
            let exists = g.snapshot()["providers"]
                .as_array()
                .is_some_and(|providers| providers.iter().any(|p| p["provider_id"] == id.as_str()));

            if !exists {
                // A previous attempt may have committed route removal but failed while
                // finalizing Settings metadata. Retry that second saga phase idempotently.
                finalize_secret(&id)?;
                return Ok(json!({"removed": false}));
            }

            // Phase 1: a durable Settings tombstone is persisted and the Vault credential is
            // removed. Provider metadata remains available until the route registry commits.
            remove_secret(&id)?;

            // Phase 2: atomically persist provider/route removal in providers_user.json.
            g.with(|v| {
                let providers = v["providers"]
                    .as_array()
                    .ok_or_else(|| bad("registry unavailable"))?;
                if !providers.iter().any(|p| p["provider_id"] == id.as_str()) {
                    return Ok(false);
                }
                let a = v["providers"]
                    .as_array_mut()
                    .ok_or_else(|| bad("registry unavailable"))?;
                a.retain(|p| p["provider_id"] != id.as_str());
                if let Some(rs) = v["routes"].as_array_mut() {
                    rs.retain(|x| x["provider_id"] != id.as_str());
                }
                Ok(true)
            })?;

            // Phase 3: only after the external registry commit succeeded may Settings metadata
            // be removed. If this fails, a retry/startup reconciliation finishes the saga.
            finalize_secret(&id)?;
            Ok(json!({"removed": true}))
        }),
    )?;
    let g = reg.clone();
    d.register(
        "providers.add_route",
        Box::new(move |r| {
            let (pid, model) = (s(r, "provider_id").to_owned(), s(r, "model").trim().to_owned());
            let en = r.payload.get("enabled").and_then(Value::as_bool).unwrap_or(true);
            if model.is_empty() {
                return Err(bad("model is required"));
            }
            g.with(|v| {
                find(v, "providers", "provider_id", &pid).ok_or_else(|| bad("unknown or built-in provider"))?;
                let rid = format!("{pid}/{model}");
                if v["routes"].as_array().is_some_and(|a| a.iter().any(|x| x["route_id"] == rid.as_str())) {
                    return Err(bad("route already exists"));
                }
                v["routes"].as_array_mut().map(|a| a.push(json!({"route_id": rid, "provider_id": pid, "model": model, "label": model, "enabled": en})));
                Ok(json!({"route_id": rid}))
            })
        }),
    )?;
    let g = reg.clone();
    d.register(
        "providers.update_route",
        Box::new(move |r| {
            let id = s(r, "route_id").to_owned();
            let ch = r.payload.get("changes").cloned().unwrap_or_default();
            for (key, minimum, maximum) in [
                ("timeout_seconds", 1.0, 600.0),
                ("cooldown_seconds", 0.0, 3600.0),
            ] {
                if let Some(value) = ch.get(key) {
                    let valid = value.as_f64().is_some_and(|seconds| {
                        seconds.is_finite() && seconds >= minimum && seconds <= maximum
                    });
                    if !valid {
                        return Err(bad("route timeout/cooldown is outside the supported range"));
                    }
                }
            }
            g.with(|v| {
                let x = find(v, "routes", "route_id", &id)
                    .ok_or_else(|| bad("unknown or built-in route"))?;
                for k in [
                    "label",
                    "model",
                    "enabled",
                    "timeout_seconds",
                    "cooldown_seconds",
                    "context_length",
                    "max_tokens",
                    "predict",
                ] {
                    if let Some(val) = ch.get(k) {
                        x[k] = val.clone();
                    }
                }
                Ok(json!({"route_id": id}))
            })
        }),
    )?;
    d.register(
        "providers.remove_route",
        Box::new(move |r| {
            let id = s(r, "route_id").to_owned();
            reg.with(|v| {
                let a = v["routes"]
                    .as_array_mut()
                    .ok_or_else(|| bad("registry unavailable"))?;
                let before = a.len();
                a.retain(|x| x["route_id"] != id.as_str());
                if a.len() == before {
                    return Err(bad("unknown or built-in route"));
                }
                Ok(json!({"removed": true}))
            })
        }),
    )
}

/// One request-scoped lookup for a single non-Google provider credential.
pub(crate) type SecretLookup = Arc<
    dyn Fn(&str) -> Result<SecretLease, CredentialAvailability> + Send + Sync,
>;
/// Google keys are separate leases; no combined credential can exceed the vault entry limit.
pub(crate) type GoogleKeysLookup = Arc<
    dyn Fn() -> Result<Vec<SecretLease>, CredentialAvailability> + Send + Sync,
>;

struct GoogleKey {
    keys: GoogleKeysLookup,
}

impl GoogleKeySource for GoogleKey {
    fn leases(&self) -> Result<Vec<SecretLease>, CredentialAvailability> {
        (self.keys)().and_then(|keys| {
            if keys.is_empty() { Err(CredentialAvailability::NotConfigured) } else { Ok(keys) }
        })
    }
}

fn non_empty_lease(lease: SecretLease) -> Result<SecretLease, CredentialAvailability> {
    if lease.is_empty() {
        Err(CredentialAvailability::NotConfigured)
    } else {
        Ok(lease)
    }
}

/// Routes a request to the driver that matches the route's provider.
pub(crate) struct ProviderSwitch {
    gemini: GeminiProvider,
    registry: Arc<RouteRegistry>,
    secret: SecretLookup,
}

/// API key of one user provider, fetched per call from the Settings owner.
struct ProviderKey {
    provider: String,
    secret: SecretLookup,
}

impl KeySource for ProviderKey {
    fn lease(&self) -> Result<SecretLease, CredentialAvailability> {
        (self.secret)(&self.provider).and_then(non_empty_lease)
    }
}

impl ProviderSwitch {
    pub(crate) fn new(
        gemini_url: &str,
        registry: Arc<RouteRegistry>,
        secret: SecretLookup,
        google_keys: GoogleKeysLookup,
    ) -> Self {
        Self {
            gemini: GeminiProvider::new(gemini_url, Arc::new(GoogleKey { keys: google_keys })),
            registry,
            secret,
        }
    }

    /// Picks the driver for the route's provider and runs one (tool-aware) turn.
    fn turn(
        &self,
        route: &Route,
        q: &ModelRequest,
        tools: &[aone_chat::gateway::ToolSpec],
        history: &[aone_chat::gateway::ToolExchange],
        cancel: &AtomicBool,
        emit: &mut dyn FnMut(&str),
    ) -> Result<aone_chat::gateway::TurnOutput, ProviderError> {
        match route.provider.as_str() {
            "google" => self.gemini.stream_turn(route, q, tools, history, cancel, emit),
            other => match self.registry.user_provider(other) {
                // user-added providers speak the OpenAI-compatible protocol
                Some((url, local)) => {
                    let keys = Arc::new(ProviderKey {
                        provider: other.to_owned(),
                        secret: self.secret.clone(),
                    });
                    // the Anthropic API host speaks its own protocol; everything else is OpenAI-compatible
                    let anthropic = url
                        .split("://")
                        .nth(1)
                        .and_then(|r| r.split(['/', ':']).next())
                        .is_some_and(|h| h.eq_ignore_ascii_case("api.anthropic.com"));
                    if anthropic {
                        aone_providers::anthropic::AnthropicProvider::new(&url, keys)
                            .stream_turn(route, q, tools, history, cancel, emit)
                    } else {
                        aone_providers::openai::OpenAiProvider::new(&url, keys, !local)
                            .stream_turn(route, q, tools, history, cancel, emit)
                    }
                }
                None => Err(ProviderError::new("no_route", "unknown provider", false)),
            },
        }
    }
}

impl ModelProvider for ProviderSwitch {
    fn stream(
        &self,
        route: &Route,
        q: &ModelRequest,
        cancel: &AtomicBool,
        emit: &mut dyn FnMut(&str),
    ) -> Result<String, ProviderError> {
        self.turn(route, q, &[], &[], cancel, emit).map(|o| o.text)
    }

    fn stream_turn(
        &self,
        route: &Route,
        q: &ModelRequest,
        tools: &[aone_chat::gateway::ToolSpec],
        history: &[aone_chat::gateway::ToolExchange],
        cancel: &AtomicBool,
        emit: &mut dyn FnMut(&str),
    ) -> Result<aone_chat::gateway::TurnOutput, ProviderError> {
        self.turn(route, q, tools, history, cancel, emit)
    }
}

pub fn register<A>(
    d: &mut Dispatcher,
    reg: Arc<RouteRegistry>,
    h: SettingsHandle<A>,
) -> Result<(), String>
where
    A: SettingsAuthorizer + 'static,
{
    let hs = h.clone();
    let registrar: ProviderRegistrar = Arc::new(move |id| {
        hs.register_provider(id)
            .map_err(|_| IpcError::new("internal_error", "could not register the provider", true))
    });
    let hs_remove = h.clone();
    let retirer: ProviderRetirer = Arc::new(move |id| {
        hs_remove.retire_provider_credential(id)
            .map(|_| ())
            .map_err(|_| IpcError::new("internal_error", "could not retire provider credentials", true))
    });
    let hs_finalize = h.clone();
    let finalizer: ProviderFinalizer = Arc::new(move |id| {
        hs_finalize.finalize_provider_removal(id)
            .map(|_| ())
            .map_err(|_| IpcError::new("internal_error", "could not finalize provider removal", true))
    });
    register_crud(d, reg.clone(), registrar, retirer, finalizer)?;
    let table = reg;
    let get = {
        let h = h.clone();
        move |k: &str| h.get(k, None).ok()
    };
    let (t, g) = (table.clone(), get.clone());
    d.register(
        "providers.get_routes",
        Box::new(move |_| {
            let default = g("default_route_id").and_then(|v| v.as_str().map(String::from)).unwrap_or_default();
            let manual = g("manual_route_id").and_then(|v| v.as_str().map(String::from)).unwrap_or_default();
            let failover = g("failover_enabled").and_then(|v| v.as_bool()).unwrap_or(true);
            let mut routes: Vec<Value> = t
                .base()
                .iter()
                .map(|r| json!({"route_id": r.id, "provider_id": r.provider, "model": r.model,
                    "kind": if r.kind == Kind::Local { "local" } else { "cloud" },
                    "supports_vision": r.supports_vision, "built_in": true, "enabled": true}))
                .collect();
            let user = t.snapshot();
            if let Some(a) = user["routes"].as_array() {
                routes.extend(a.iter().map(|x| {
                    let mut x = x.clone();
                    x["built_in"] = json!(false);
                    x
                }));
            }
            // The Settings UI reads the short names; keep both spellings so the lists cannot diverge.
            for r in routes.iter_mut() {
                r["id"] = r["route_id"].clone();
                r["provider"] = r["provider_id"].clone();
                if let Some(v) = r.get("timeout_seconds").cloned() {
                    r["timeout"] = v;
                }
                if let Some(v) = r.get("cooldown_seconds").cloned() {
                    r["cooldown"] = v;
                }
            }
            Ok(json!({"providers": user["providers"], "routes": routes, "default_route_id": default, "manual_route_id": manual, "failover_enabled": failover, "routing_strategy": g("routing_strategy").and_then(|v| v.as_str().map(String::from)).unwrap_or_else(|| "manual".into()), "routing_weights": g("routing_weights").unwrap_or_else(|| json!({"reliability": 50, "speed": 25, "intelligence": 25})), "registry_valid": t.is_valid(), "registry_error": t.load_error()}))
        }),
    )?;
    for (cmd, key, allow_empty) in [
        ("providers.set_default_route", "default_route_id", false),
        ("providers.set_manual_route", "manual_route_id", true),
    ] {
        let (t, h) = (table.clone(), h.clone());
        d.register(
            cmd,
            Box::new(move |r| {
                let id = r
                    .payload
                    .get("route_id")
                    .and_then(Value::as_str)
                    .unwrap_or_default();
                if !(allow_empty && id.is_empty()) && !t.route_ids().iter().any(|x| x == id) {
                    return Err(bad("unknown route"));
                }
                h.set(key, json!(id), None).map_err(|_| {
                    IpcError::new("internal_error", "could not save route setting", true)
                })?;
                Ok(json!({"route_id": id}))
            }),
        )?;
    }
    {
        let h = h.clone();
        d.register(
            "providers.set_routing_strategy",
            Box::new(move |r| {
                let id = r.payload.get("strategy").and_then(Value::as_str).unwrap_or_default();
                if !["manual", "balanced", "smartest", "fastest", "reliable", "custom"].contains(&id) {
                    return Err(bad("unknown routing strategy"));
                }
                h.set("routing_strategy", json!(id), None).map_err(|_| {
                    IpcError::new("internal_error", "could not save routing strategy", true)
                })?;
                Ok(json!({"strategy": id}))
            }),
        )?;
    }
    {
        let h = h.clone();
        d.register(
            "providers.set_routing_weights",
            Box::new(move |r| {
                let read = |k: &str| {
                    r.payload
                        .get(k)
                        .and_then(Value::as_f64)
                        .filter(|v| v.is_finite() && *v >= 0.0 && *v <= 100.0)
                };
                let (Some(reliability), Some(speed), Some(intelligence)) =
                    (read("reliability"), read("speed"), read("intelligence"))
                else {
                    return Err(bad("weights must be numbers from 0 to 100"));
                };
                let value = json!({"reliability": reliability, "speed": speed, "intelligence": intelligence});
                h.set("routing_weights", value.clone(), None).map_err(|_| {
                    IpcError::new("internal_error", "could not save routing weights", true)
                })?;
                Ok(value)
            }),
        )?;
    }
    d.register(
        "providers.set_failover",
        Box::new(move |r| {
            let on = r
                .payload
                .get("enabled")
                .and_then(Value::as_bool)
                .unwrap_or(true);
            h.set("failover_enabled", json!(on), None)
                .map_err(|_| {
                    IpcError::new("internal_error", "could not save failover setting", true)
                })?;
            Ok(json!({"failover_enabled": on}))
        }),
    )
}


#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct ProviderReconciliationReport {
    pub settings_records_repaired: usize,
    pub orphan_settings_records_retired: usize,
    pub failures: usize,
    pub skipped_invalid_registry: bool,
}

/// Reconcile the Settings credential index with the authoritative persisted custom Provider
/// registry. Missing registry records retire their Settings/Vault credentials; missing Settings
/// mirrors are recreated so a live route can accept a new key. A corrupt/poisoned registry is
/// never interpreted as empty, and all failures remain retryable on the next startup.
pub fn reconcile_provider_settings<A>(
    registry: &RouteRegistry,
    settings: &SettingsHandle<A>,
) -> ProviderReconciliationReport
where
    A: SettingsAuthorizer + 'static,
{
    let mut report = ProviderReconciliationReport::default();
    if !registry.is_valid() {
        report.skipped_invalid_registry = true;
        return report;
    }
    let route_ids = match registry.user_provider_ids() {
        Ok(ids) => ids,
        Err(_) => {
            report.failures += 1;
            return report;
        }
    };
    let settings_ids = match settings.registered_provider_ids() {
        Ok(ids) => ids,
        Err(_) => {
            report.failures += 1;
            return report;
        }
    };

    for id in settings_ids.iter().filter(|id| !route_ids.contains(id)) {
        match settings.remove_provider(id) {
            Ok(true) => report.orphan_settings_records_retired += 1,
            Ok(false) => {}
            Err(_) => report.failures += 1,
        }
    }
    for id in route_ids.iter().filter(|id| !settings_ids.contains(id)) {
        match settings.register_provider(id) {
            Ok(()) => report.settings_records_repaired += 1,
            Err(_) => report.failures += 1,
        }
    }
    report
}

#[cfg(test)]
mod provider_secret_retirement_tests {
    use super::*;
    use aone_ipc::schema::Registry;
    use std::sync::Mutex;

    fn request(id: &str, command: &str, payload: Value) -> String {
        json!({
            "protocol_version": 1,
            "request_id": id,
            "command": command,
            "payload": payload
        }).to_string()
    }

    #[test]
    fn removing_custom_provider_retires_its_secret_and_routes() {
        let directory = tempfile::tempdir().expect("temporary provider directory");
        let path = directory.path().join("providers_user.json");
        let registry = Arc::new(RouteRegistry::open(Vec::new(), path));
        let retired = Arc::new(Mutex::new(Vec::<String>::new()));
        let retired_by_callback = Arc::clone(&retired);
        let registrar: ProviderRegistrar = Arc::new(|_| Ok(()));
        let retirer: ProviderRetirer = Arc::new(move |id| {
            retired_by_callback.lock().unwrap().push(id.to_owned());
            Ok(())
        });
        let finalized = Arc::new(Mutex::new(Vec::<String>::new()));
        let finalized_by_callback = Arc::clone(&finalized);
        let finalizer: ProviderFinalizer = Arc::new(move |id| {
            finalized_by_callback.lock().unwrap().push(id.to_owned());
            Ok(())
        });
        let mut dispatcher = Dispatcher::new(Registry::load().expect("canonical IPC schema"));
        register_crud(&mut dispatcher, Arc::clone(&registry), registrar, retirer, finalizer)
            .expect("register provider CRUD");

        let added: Value = serde_json::from_str(&dispatcher.dispatch(&request(
            "add-1",
            "providers.add_provider",
            json!({
                "label": "Test Provider",
                "base_url": "https://provider.example/v1",
                "local": false,
                "first_model": "model-a"
            }),
        ))).unwrap();
        assert_eq!(added["ok"], true);
        let provider_id = added["payload"]["provider_id"].as_str().unwrap().to_owned();

        let removed: Value = serde_json::from_str(&dispatcher.dispatch(&request(
            "remove-1",
            "providers.remove_provider",
            json!({"provider_id": provider_id.clone()}),
        ))).unwrap();
        assert_eq!(removed["ok"], true);
        assert_eq!(retired.lock().unwrap().clone(), vec![provider_id.clone()]);
        assert_eq!(finalized.lock().unwrap().clone(), vec![provider_id]);
        let snapshot = registry.snapshot();
        assert_eq!(snapshot["providers"].as_array().unwrap().len(), 0);
        assert_eq!(snapshot["routes"].as_array().unwrap().len(), 0);
    }

    #[test]
    fn secret_retirement_failure_keeps_provider_and_routes_registered() {
        let directory = tempfile::tempdir().expect("temporary provider directory");
        let registry = Arc::new(RouteRegistry::open(Vec::new(), directory.path().join("providers_user.json")));
        let registrar: ProviderRegistrar = Arc::new(|_| Ok(()));
        let retirer: ProviderRetirer = Arc::new(|_| Err(IpcError::new("internal_error", "credential retirement failed", true)));
        let finalizer: ProviderFinalizer = Arc::new(|_| Ok(()));
        let mut dispatcher = Dispatcher::new(Registry::load().expect("canonical IPC schema"));
        register_crud(&mut dispatcher, Arc::clone(&registry), registrar, retirer, finalizer).unwrap();

        let added: Value = serde_json::from_str(&dispatcher.dispatch(&request(
            "add-2", "providers.add_provider",
            json!({"label":"Test","base_url":"https://provider.example","local":false,"first_model":"model-a"}),
        ))).unwrap();
        let provider_id = added["payload"]["provider_id"].as_str().unwrap().to_owned();
        let failed: Value = serde_json::from_str(&dispatcher.dispatch(&request(
            "remove-2", "providers.remove_provider", json!({"provider_id":provider_id}),
        ))).unwrap();
        assert_eq!(failed["ok"], false);
        assert_eq!(registry.snapshot()["providers"].as_array().unwrap().len(), 1);
        assert_eq!(registry.snapshot()["routes"].as_array().unwrap().len(), 1);
    }
}


#[cfg(test)]
mod corrupt_registry_tests {
    use super::*;
    use std::fs;

    #[test]
    fn malformed_provider_registry_is_preserved_and_mutations_fail_closed() {
        let directory = tempfile::tempdir().expect("temporary provider directory");
        let path = directory.path().join("providers_user.json");
        let original = b"{this is not valid json";
        fs::write(&path, original).expect("write corrupt registry");
        let registry = RouteRegistry::open(Vec::new(), path.clone());

        assert!(!registry.is_valid());
        assert_eq!(registry.load_error(), Some("provider registry is corrupt; the original file was preserved"));
        assert_eq!(registry.route_limits("custom/model"), RouteLimits::default());
        assert_eq!(fs::read(&path).unwrap(), original);
        let result = registry.with(|value| {
            value["providers"].as_array_mut().unwrap().push(json!({"provider_id":"custom-new"}));
            Ok(())
        });
        assert_eq!(result.unwrap_err().code, "registry_corrupt");
        assert_eq!(fs::read(&path).unwrap(), original);
    }

    #[test]
    fn missing_provider_registry_starts_empty_but_valid() {
        let directory = tempfile::tempdir().expect("temporary provider directory");
        let path = directory.path().join("providers_user.json");
        let registry = RouteRegistry::open(Vec::new(), path.clone());
        assert!(registry.is_valid());
        registry.with(|value| {
            value["providers"].as_array_mut().unwrap().push(json!({"provider_id":"custom-demo"}));
            Ok(())
        }).expect("first registry write");
        let saved: Value = serde_json::from_slice(&fs::read(path).unwrap()).unwrap();
        assert_eq!(saved["providers"].as_array().unwrap().len(), 1);
    }
}

#[cfg(test)]
mod route_limits_tests {
    use super::*;
    use std::fs;

    #[test]
    fn google_key_uses_one_lookup_and_has_no_environment_fallback() {
        use std::sync::atomic::{AtomicUsize, Ordering};
        let calls = Arc::new(AtomicUsize::new(0));
        let observed = Arc::clone(&calls);
        let key = GoogleKey {
            keys: Arc::new(move || {
                observed.fetch_add(1, Ordering::SeqCst);
                Err(CredentialAvailability::NotConfigured)
            }),
        };
        assert!(matches!(key.leases(), Err(CredentialAvailability::NotConfigured)));
        assert_eq!(calls.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn custom_provider_key_uses_one_lookup() {
        use std::sync::atomic::{AtomicUsize, Ordering};
        let calls = Arc::new(AtomicUsize::new(0));
        let observed = Arc::clone(&calls);
        let key = ProviderKey {
            provider: "custom-demo".to_owned(),
            secret: Arc::new(move |_| {
                observed.fetch_add(1, Ordering::SeqCst);
                Err(CredentialAvailability::UnreadableForThisUser)
            }),
        };
        assert!(matches!(key.lease(), Err(CredentialAvailability::UnreadableForThisUser)));
        assert_eq!(calls.load(Ordering::SeqCst), 1);
    }

    fn base_route() -> Route {
        Route {
                minimal_thinking: false,
            id: "ollama".into(),
            provider: "test-local".into(),
            model: "qwen".into(),
            kind: Kind::Local,
            is_google: false,
            supports_vision: false,
            vision_enabled: false,
        }
    }

    #[test]
    fn legacy_settings_routes_are_adapted_without_moving_credentials() {
        let providers = json!({
            "custom-google-ai-studio-2": {
                "base_url": "https://generativelanguage.googleapis.com/v1beta/openai",
                "enabled": true,
                "label": "Google AI Studio (2)",
                "local": false,
                "api_key": "must-not-be-copied"
            },
            "google": {"enabled": true}
        });
        let routes = json!([{
            "id": "custom-google-ai-studio-2-2",
            "model": "gemini-3.8-flash",
            "provider": "custom-google-ai-studio-2",
            "enabled": true,
            "timeout": 18,
            "cooldown": 45
        }]);
        let migrated = RouteRegistry::legacy_registry(&providers, &routes);
        assert_eq!(migrated["providers"].as_array().unwrap().len(), 1);
        assert_eq!(migrated["providers"][0]["provider_id"], "custom-google-ai-studio-2");
        assert_eq!(migrated["providers"][0]["base_url"], "https://generativelanguage.googleapis.com/v1beta/openai");
        assert!(migrated["providers"][0].get("api_key").is_none());
        assert_eq!(migrated["routes"].as_array().unwrap().len(), 1);

        let directory = tempfile::tempdir().expect("temporary provider directory");
        let registry = RouteRegistry::open_with_legacy(
            Vec::new(),
            directory.path().join("providers_user.json"),
            &providers,
            &routes,
        );
        let selected = registry.user_routes();
        assert_eq!(selected.len(), 1);
        assert_eq!(selected[0].id, "custom-google-ai-studio-2-2");
        assert_eq!(selected[0].provider, "custom-google-ai-studio-2");
        assert_eq!(selected[0].model, "gemini-3.8-flash");
        assert_eq!(
            registry.user_provider("custom-google-ai-studio-2"),
            Some(("https://generativelanguage.googleapis.com/v1beta/openai".into(), false))
        );
        assert_eq!(
            registry.route_limits("custom-google-ai-studio-2-2").timeout,
            Some(Duration::from_secs(18))
        );
    }

    #[test]
    fn persisted_route_limits_are_bounded_and_scoped_to_enabled_custom_routes() {
        let directory = tempfile::tempdir().expect("temporary provider directory");
        let path = directory.path().join("providers_user.json");
        let document = json!({
            "providers": [
                {"provider_id":"custom","enabled":true,"local":false},
                {"provider_id":"disabled","enabled":false,"local":false}
            ],
            "routes": [
                {"route_id":"custom/model","provider_id":"custom","enabled":true,"timeout_seconds":7.5,"cooldown_seconds":900.25},
                {"route_id":"invalid/model","provider_id":"custom","enabled":true,"timeout_seconds":601,"cooldown_seconds":-1},
                {"route_id":"disabled/model","provider_id":"disabled","enabled":true,"timeout_seconds":9,"cooldown_seconds":12},
                {"route_id":"off/model","provider_id":"custom","enabled":false,"timeout_seconds":9,"cooldown_seconds":12},
                {"route_id":"ollama","provider_id":"custom","enabled":true,"timeout_seconds":9,"cooldown_seconds":12}
            ]
        });
        fs::write(&path, document.to_string()).expect("write provider registry");
        let registry = RouteRegistry::open(vec![base_route()], path);

        assert_eq!(
            registry.route_limits("custom/model"),
            RouteLimits {
                timeout: Some(Duration::from_secs_f64(7.5)),
                cooldown: Some(Duration::from_secs_f64(900.25)),
            }
        );
        assert_eq!(registry.route_limits("invalid/model"), RouteLimits::default());
        assert_eq!(registry.route_limits("disabled/model"), RouteLimits::default());
        assert_eq!(registry.route_limits("off/model"), RouteLimits::default());
        assert_eq!(registry.route_limits("ollama"), RouteLimits::default());
        assert_eq!(registry.route_limits("unknown/model"), RouteLimits::default());
    }

    #[test]
    fn update_route_command_persists_limits_consumed_by_gateway_lookup() {
        use aone_ipc::schema::Registry;

        let directory = tempfile::tempdir().expect("temporary provider directory");
        let registry = Arc::new(RouteRegistry::open(
            Vec::new(),
            directory.path().join("providers_user.json"),
        ));
        let registrar: ProviderRegistrar = Arc::new(|_| Ok(()));
        let retirer: ProviderRetirer = Arc::new(|_| Ok(()));
        let finalizer: ProviderFinalizer = Arc::new(|_| Ok(()));
        let mut dispatcher = Dispatcher::new(Registry::load().expect("canonical IPC schema"));
        register_crud(&mut dispatcher, Arc::clone(&registry), registrar, retirer, finalizer)
            .expect("register provider commands");

        let add: Value = serde_json::from_str(&dispatcher.dispatch(&json!({
            "protocol_version":1,
            "request_id":"add-route-limit-provider",
            "command":"providers.add_provider",
            "payload":{
                "label":"Route limit test",
                "base_url":"https://provider.example/v1",
                "local":false,
                "first_model":"model-a"
            }
        }).to_string())).unwrap();
        assert_eq!(add["ok"], true);
        let provider_id = add["payload"]["provider_id"].as_str().unwrap();
        let route_id = format!("{provider_id}/model-a");

        let update: Value = serde_json::from_str(&dispatcher.dispatch(&json!({
            "protocol_version":1,
            "request_id":"update-route-limits",
            "command":"providers.update_route",
            "payload":{
                "route_id":route_id.clone(),
                "changes":{"timeout_seconds":7.5,"cooldown_seconds":900.25}
            }
        }).to_string())).unwrap();
        assert_eq!(update["ok"], true, "route update must be accepted: {update}");
        assert_eq!(
            registry.route_limits(&route_id),
            RouteLimits {
                timeout: Some(Duration::from_secs_f64(7.5)),
                cooldown: Some(Duration::from_secs_f64(900.25)),
            }
        );
    }

    #[test]
    fn update_route_rejects_out_of_range_limits_without_persisting_them() {
        use aone_ipc::schema::Registry;

        let directory = tempfile::tempdir().expect("temporary provider directory");
        let registry = Arc::new(RouteRegistry::open(
            Vec::new(),
            directory.path().join("providers_user.json"),
        ));
        registry.with(|value| {
            value["providers"].as_array_mut().unwrap().push(json!({
                "provider_id": "custom", "enabled": true, "local": false
            }));
            value["routes"].as_array_mut().unwrap().push(json!({
                "route_id": "custom/model", "provider_id": "custom", "model": "model", "enabled": true
            }));
            Ok(())
        }).expect("seed custom route");
        let registrar: ProviderRegistrar = Arc::new(|_| Ok(()));
        let retirer: ProviderRetirer = Arc::new(|_| Ok(()));
        let finalizer: ProviderFinalizer = Arc::new(|_| Ok(()));
        let mut dispatcher = Dispatcher::new(Registry::load().expect("canonical IPC schema"));
        register_crud(&mut dispatcher, Arc::clone(&registry), registrar, retirer, finalizer)
            .expect("register provider commands");

        let response: Value = serde_json::from_str(&dispatcher.dispatch(&json!({
            "protocol_version": 1,
            "request_id": "reject-invalid-route-limits",
            "command": "providers.update_route",
            "payload": {
                "route_id": "custom/model",
                "changes": {"timeout_seconds": 601, "cooldown_seconds": -1}
            }
        }).to_string())).unwrap();
        assert_eq!(response["ok"], false);
        assert_eq!(registry.route_limits("custom/model"), RouteLimits::default());
        let route = registry.snapshot()["routes"][0].clone();
        assert!(route.get("timeout_seconds").is_none());
        assert!(route.get("cooldown_seconds").is_none());
    }

    struct RouteRecorder {
        timeouts: Mutex<Vec<Duration>>,
    }

    impl ModelProvider for RouteRecorder {
        fn stream(
            &self,
            _route: &Route,
            request: &ModelRequest,
            _cancel: &AtomicBool,
            _emit: &mut dyn FnMut(&str),
        ) -> Result<String, ProviderError> {
            self.timeouts.lock().unwrap().push(request.timeout);
            Err(ProviderError::new("server_error", "route limit test failure", true))
        }
    }

    #[test]
    fn persisted_route_limits_are_consumed_by_the_gateway() {
        use aone_chat::gateway::{GatewayConfig, ModelGateway};
        use aone_chat::state::ProviderRuntimeState;
        use aone_core::kernel::ManualClock;

        let directory = tempfile::tempdir().expect("temporary provider directory");
        let registry = Arc::new(RouteRegistry::open(
            Vec::new(),
            directory.path().join("providers_user.json"),
        ));
        registry.with(|value| {
            value["providers"].as_array_mut().unwrap().push(json!({
                "provider_id": "custom", "enabled": true, "local": false
            }));
            value["routes"].as_array_mut().unwrap().push(json!({
                "route_id": "custom/model",
                "provider_id": "custom",
                "model": "model",
                "enabled": true,
                "timeout_seconds": 7.5,
                "cooldown_seconds": 900.25
            }));
            Ok(())
        }).expect("persist route limits");

        let provider = Arc::new(RouteRecorder { timeouts: Mutex::new(Vec::new()) });
        let state = Arc::new(ProviderRuntimeState::new());
        let clock = Arc::new(ManualClock::new(0));
        let route_registry = Arc::clone(&registry);
        let gateway = ModelGateway::new(
            provider.clone(),
            state.clone(),
            clock.clone(),
            GatewayConfig::default(),
        ).with_route_limits(Arc::new(move |route_id| route_registry.route_limits(route_id)));
        let route = Route {
                minimal_thinking: false,
            id: "custom/model".into(),
            provider: "custom".into(),
            model: "model".into(),
            kind: Kind::Cloud,
            is_google: false,
            supports_vision: false,
            vision_enabled: false,
        };
        let request = ModelRequest {
                minimal_thinking: false,
            system_prompt: "system".into(),
            messages: Vec::new(),
            replay_policy: aone_chat::retry::ReplayPolicy::ReadOnly,
            timeout: Duration::from_secs(120),
        };
        gateway.run(&[route], &request, &AtomicBool::new(false), &mut |_| {});

        let observed = provider.timeouts.lock().unwrap().clone();
        assert!(!observed.is_empty());
        assert!(observed.iter().all(|timeout| *timeout == Duration::from_secs_f64(7.5)));
        assert_eq!(
            state.cooldown_remaining("custom/model", &*clock),
            Duration::from_secs_f64(900.25)
        );
    }

    #[test]
    fn zero_cooldown_is_a_valid_explicit_override() {
        let directory = tempfile::tempdir().expect("temporary provider directory");
        let path = directory.path().join("providers_user.json");
        fs::write(
            &path,
            json!({
                "providers":[{"provider_id":"custom","enabled":true}],
                "routes":[{"route_id":"custom/model","provider_id":"custom","enabled":true,"cooldown_seconds":0}]
            }).to_string(),
        ).expect("write provider registry");
        let registry = RouteRegistry::open(Vec::new(), path);
        assert_eq!(
            registry.route_limits("custom/model"),
            RouteLimits { timeout: None, cooldown: Some(Duration::ZERO) }
        );
    }
}


#[cfg(test)]
mod clean_url_tests {
    use super::{clean_url, clean_user_url};

    #[test]
    fn secrets_in_url_parts_are_rejected() {
        for bad in [
            "https://api.example.com/v1?api_key=SECRET",
            "https://api.example.com/v1?token=x",
            "https://api.example.com/v1?access_token=x",
            "https://api.example.com/v1?password=x",
            "https://api.example.com/v1?",
            "https://user:pw@api.example.com/v1",
            "https://user@api.example.com/v1",
            "https://api.example.com/v1#frag",
            "ftp://api.example.com",
            "https://",
            "https://api.example.com/\nx",
        ] {
            assert!(clean_url(bad).is_none(), "{bad}");
        }
        assert_eq!(clean_url(" https://api.example.com/v1 ").as_deref(), Some("https://api.example.com/v1"));
    }

    #[test]
    fn plain_http_only_for_loopback() {
        assert!(clean_user_url("http://127.0.0.1:1234/v1").is_some());
        assert!(clean_user_url("http://localhost:11434").is_some());
        assert!(clean_user_url("http://[::1]:8080").is_some());
        assert!(clean_user_url("http://api.example.com/v1").is_none());
        assert!(clean_user_url("http://192.168.1.5/v1").is_none());
        assert!(clean_user_url("https://api.example.com/v1").is_some());
    }
}

