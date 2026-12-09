//! `providers.get_routes/set_default_route/set_manual_route/set_failover` over the Host route
//! table and the three scalar route settings. Provider/route CRUD is a separate slice.
use kira_app::settings::{SettingsAuthorizer, SettingsHandle};
use kira_chat::route::{Kind, Route};
use kira_ipc::dispatch::Dispatcher;
use kira_ipc::envelope::IpcError;
use serde_json::{json, Value};
use std::sync::Arc;

fn bad(m: &str) -> IpcError {
    IpcError::new("invalid_payload", m, false)
}

pub fn register<A>(
    d: &mut Dispatcher,
    table: Arc<Vec<Route>>,
    h: SettingsHandle<A>,
) -> Result<(), String>
where
    A: SettingsAuthorizer + 'static,
{
    let get = {
        let h = h.clone();
        move |k: &str| h.with(|st| st.get(k, None)).ok()
    };
    let (t, g) = (table.clone(), get.clone());
    d.register(
        "providers.get_routes",
        Box::new(move |_| {
            let default = g("default_route_id").and_then(|v| v.as_str().map(String::from)).unwrap_or_default();
            let manual = g("manual_route_id").and_then(|v| v.as_str().map(String::from)).unwrap_or_default();
            let failover = g("failover_enabled").and_then(|v| v.as_bool()).unwrap_or(true);
            let routes: Vec<Value> = t
                .iter()
                .map(|r| json!({"route_id": r.id, "provider_id": r.provider, "model": r.model,
                    "kind": if r.kind == Kind::Local { "local" } else { "cloud" },
                    "supports_vision": r.supports_vision}))
                .collect();
            Ok(json!({"routes": routes, "default_route_id": default, "manual_route_id": manual, "failover_enabled": failover}))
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
                if !(allow_empty && id.is_empty()) && !t.iter().any(|x| x.id == id) {
                    return Err(bad("unknown route"));
                }
                h.with(|st| st.set(key, json!(id), None)).map_err(|_| {
                    IpcError::new("internal_error", "could not save route setting", true)
                })?;
                Ok(json!({"route_id": id}))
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
            h.with(|st| st.set("failover_enabled", json!(on), None))
                .map_err(|_| {
                    IpcError::new("internal_error", "could not save failover setting", true)
                })?;
            Ok(json!({"failover_enabled": on}))
        }),
    )
}
