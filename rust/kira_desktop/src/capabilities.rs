//! Typed capabilities. Mutations are `Control` so the Authorizer's approval/intent rules apply;
//! the model cannot approve itself.
use crate::controller::Controller;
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
    cat.register(cap("desktop.snapshot", Permission::Read, vec![], &[]))?;
    cat.register(cap(
        "desktop.click",
        Permission::Control,
        vec![s("name", true), s("role", false)],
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
        vec![s("name", true), s("role", false), s("text", true)],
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

impl Adapter for DesktopAdapter {
    fn execute(&self, capability: &str, args: &Args, cancel: &AtomicBool) -> Result<String, AdapterError> {
        let need = |k: &str| arg(args, k).ok_or_else(|| AdapterError::Failed(format!("missing {k}")));
        let r = match capability {
            "desktop.snapshot" => self.ctl.snapshot(),
            "desktop.click" => self.ctl.click(need("name")?, arg(args, "role"), cancel),
            "desktop.type" => self.ctl.type_into(need("name")?, arg(args, "role"), need("text")?, cancel),
            "desktop.key" => self.ctl.press_key(need("key")?, cancel),
            "desktop.drag" => self.ctl.drag(need("from")?, need("to")?, cancel),
            _ => return Err(AdapterError::Unavailable),
        };
        r.map_err(|e| AdapterError::Failed(e.message()))
    }
}
