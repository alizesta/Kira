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
        Permission::Control,
        vec![s("name", true), s("role", false), i("ordinal"), i("x"), i("y")],
        &[],
    ))?;
    cat.register(cap("desktop.key", Permission::Control, vec![s("key", true)], &[]))?;
    cat.register(cap(
        "desktop.drag",
        Permission::Control,
        vec![s("from", true), s("to", true)],
        &[],
    ))?;
    cat.register(cap(
        "desktop.type",
        Permission::Control,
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
            "desktop.key" => self.ctl.press_key(need("key")?, cancel),
            "desktop.drag" => self.ctl.drag(need("from")?, need("to")?, cancel),
            _ => return Err(AdapterError::Unavailable),
        };
        r.map_err(|e| AdapterError::Failed(e.message()))
    }
}
