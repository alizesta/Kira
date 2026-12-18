//! Typed capabilities. Mutations are `Control` so the Authorizer's approval/intent rules apply;
//! the model cannot approve itself.
use crate::controller::{Controller, DesktopError};
use kira_capability::authorize::Args;
use kira_capability::broker::{Adapter, AdapterError};
use kira_capability::catalogue::{ArgSpec, ArgType, Capability, Catalogue, CatalogueError, Permission};
use std::sync::atomic::AtomicBool;
use std::sync::Arc;

pub const BACKEND: &str = "desktop";

fn cap(id: &str, p: Permission, args: Vec<ArgSpec>, kw: &[&str]) -> Capability {
    let mut c = Capability::new(id, p, BACKEND);
    c.domain = "desktop".into();
    c.args = args;
    c.external = p == Permission::Read; // on-screen text is somebody else's content
    c.intent_keywords = kw.iter().map(|s| (*s).to_owned()).collect();
    c
}

pub fn register(cat: &mut Catalogue) -> Result<(), CatalogueError> {
    let s = |n: &str, req: bool| {
        let mut a = ArgSpec::new(n, ArgType::Str, req);
        a.max_len = if n == "text" { 500 } else { 200 };
        a
    };
    let i = |n: &str| ArgSpec::new(n, ArgType::Int, false);
    cat.register(cap("desktop.snapshot", Permission::Read, vec![], &[]))?;
    cat.register(cap(
        "desktop.click",
        Permission::Elevated,
        vec![s("name", true), s("role", false), i("ordinal"), i("x"), i("y")],
        &[],
    ))?;
    cat.register(cap("desktop.key", Permission::Elevated, vec![s("key", true)], &[]))?;
    cat.register(cap(
        "desktop.drag",
        Permission::Elevated,
        vec![s("from", true), s("to", true)],
        &[],
    ))?;
    let mut direction = s("direction", true);
    direction.allowed = vec!["up".into(), "down".into()];
    cat.register(cap(
        "desktop.scroll",
        Permission::Elevated,
        vec![direction, i("amount")],
        &[],
    ))?;
    let mut app = s("app", true);
    app.allowed = crate::controller::OPEN_APPS.iter().map(|a| (*a).to_owned()).collect();
    cat.register(cap("desktop.discover_apps", Permission::Read, vec![s("query", false)], &[]))?;
    cat.register(cap(
        "desktop.launch_discovered_app",
        Permission::Elevated,
        vec![s("target_id", true), s("app_name", true)],
        &[],
    ))?;
    cat.register(cap("desktop.open_app", Permission::Elevated, vec![app], &[]))?;
    cat.register(cap("desktop.processes", Permission::Read, vec![], &[]))?;
    cat.register(cap("desktop.windows", Permission::Read, vec![], &[]))?;
    cat.register(cap(
        "desktop.activate_window",
        Permission::Elevated,
        vec![s("target_id", true)],
        &[],
    ))?;
    cat.register(cap(
        "desktop.close_window",
        Permission::Elevated,
        vec![s("target_id", true)],
        &[],
    ))?;
    cat.register(cap(
        "desktop.close_process",
        Permission::Elevated,
        vec![s("target_id", true)],
        &[],
    ))?;
    cat.register(cap(
        "desktop.type",
        Permission::Elevated,
        vec![s("name", true), s("role", false), i("ordinal"), s("text", true)],
        &[],
    ))
}

pub struct DesktopAdapter {
    ctl: Arc<Controller>,
}

impl DesktopAdapter {
    pub fn new(ctl: Arc<Controller>) -> Self {
        Self { ctl }
    }
}

fn arg<'a>(args: &'a Args, k: &str) -> Option<&'a str> {
    args.get(k).and_then(|v| v.as_str())
}

fn ordinal(args: &Args) -> Result<Option<usize>, AdapterError> {
    let Some(v) = args.get("ordinal") else {
        return Ok(None);
    };
    v.as_u64()
        .and_then(|n| usize::try_from(n).ok())
        .filter(|n| *n > 0)
        .map(Some)
        .ok_or_else(|| AdapterError::Failed("ordinal must be a positive integer".into()))
}

fn point(args: &Args) -> Result<Option<(i64, i64)>, AdapterError> {
    match (args.get("x"), args.get("y")) {
        (None, None) => Ok(None),
        (Some(x), Some(y)) => match (x.as_i64(), y.as_i64()) {
            (Some(x), Some(y)) => Ok(Some((x, y))),
            _ => Err(AdapterError::Failed(DesktopError::RawCoordinates.message())),
        },
        _ => Err(AdapterError::Failed(DesktopError::RawCoordinates.message())),
    }
}

impl Adapter for DesktopAdapter {
    fn execute(&self, capability: &str, args: &Args, cancel: &AtomicBool) -> Result<String, AdapterError> {
        let need = |k: &str| arg(args, k).ok_or_else(|| AdapterError::Failed(format!("missing {k}")));
        let r = match capability {
            "desktop.snapshot" => self.ctl.snapshot(),
            "desktop.click" => {
                self.ctl.click_target(need("name")?, arg(args, "role"), ordinal(args)?, point(args)?, cancel)
            }
            "desktop.type" => {
                self.ctl.type_target(need("name")?, arg(args, "role"), ordinal(args)?, need("text")?, cancel)
            }
            "desktop.scroll" => {
                let amount = match args.get("amount") {
                    None => 3,
                    Some(v) => v
                        .as_u64()
                        .and_then(|n| u32::try_from(n).ok())
                        .ok_or_else(|| AdapterError::Failed(DesktopError::BadScroll.message()))?,
                };
                self.ctl.scroll(need("direction")?, amount, cancel)
            }
            "desktop.discover_apps" => self.ctl.discover_apps(arg(args, "query"), cancel),
            "desktop.launch_discovered_app" => self.ctl.launch_discovered_app(need("target_id")?, need("app_name")?, cancel),
            "desktop.open_app" => self.ctl.open_app(need("app")?, cancel),
            "desktop.processes" => self.ctl.processes(cancel),
            "desktop.windows" => self.ctl.windows(cancel),
            "desktop.activate_window" => self.ctl.activate_window(need("target_id")?, cancel),
            "desktop.close_window" => self.ctl.close_window(need("target_id")?, cancel),
            "desktop.close_process" => self.ctl.close_process(need("target_id")?, cancel),
            "desktop.key" => self.ctl.press_key(need("key")?, cancel),
            "desktop.drag" => self.ctl.drag(need("from")?, need("to")?, cancel),
            _ => return Err(AdapterError::Unavailable),
        };
        r.map_err(|e| AdapterError::Failed(e.message()))
    }
}
