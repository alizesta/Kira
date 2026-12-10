//! Kode tools as `kira_capability` capabilities (KRP-025). The catalogue declares them; the one
//! `ExecutionBroker` runs them through [`KodeAdapter`], which is bound to exactly one workspace.
//! Authorization (scope, intent, approval) stays with the capability `Authorizer`.
use crate::command::parse_run;
use crate::process::{run, Exit};
use crate::workspace::{Workspace, WsError};
use kira_capability::authorize::Args;
use kira_capability::broker::{Adapter, AdapterError};
use kira_capability::catalogue::{
    ArgSpec, ArgType, Capability, Catalogue, CatalogueError, Permission,
};
use std::sync::atomic::AtomicBool;
use std::time::Duration;

pub const BACKEND: &str = "kode";
const MAX_READ: u64 = 256 * 1024;
const RUN_TIMEOUT: Duration = Duration::from_secs(120);
const RUN_CAPTURE: usize = 20_000;

fn cap(id: &str, permission: Permission, args: Vec<ArgSpec>) -> Capability {
    let mut c = Capability::new(id, permission, BACKEND);
    c.domain = "kode".into();
    c.args = args;
    c.needs_workspace = permission != Permission::Read;
    c
}

/// Registers `kode.read`, `kode.write`, `kode.replace` and `kode.run`.
pub fn register(catalogue: &mut Catalogue) -> Result<(), CatalogueError> {
    let s = |n: &str| ArgSpec::new(n, ArgType::Str, true);
    catalogue.register(cap("kode.read", Permission::Read, vec![s("path")]))?;
    catalogue.register(cap(
        "kode.write",
        Permission::File,
        vec![s("path"), s("content")],
    ))?;
    catalogue.register(cap(
        "kode.replace",
        Permission::File,
        vec![s("path"), s("old"), s("new")],
    ))?;
    let mut run_cap = cap("kode.run", Permission::Elevated, vec![s("command")]);
    run_cap.timeout = RUN_TIMEOUT + Duration::from_secs(5);
    run_cap.verifies = true;
    catalogue.register(run_cap)
}

pub struct KodeAdapter {
    workspace: Workspace,
}

impl KodeAdapter {
    pub fn new(workspace: Workspace) -> Self {
        Self { workspace }
    }
}

fn text<'a>(args: &'a Args, key: &str) -> Result<&'a str, AdapterError> {
    args.get(key)
        .and_then(|v| v.as_str())
        .ok_or_else(|| AdapterError::Failed(format!("missing {key}")))
}

fn ws_err(e: WsError) -> AdapterError {
    AdapterError::Failed(match e {
        WsError::Escape => "path leaves the workspace".to_owned(),
        WsError::Sensitive => "sensitive path refused".to_owned(),
        WsError::NotFound => "not found".to_owned(),
        WsError::TooLarge => "file too large".to_owned(),
        WsError::NotUnique(n) => format!("old text must match exactly once (found {n})"),
        WsError::Io(k) => format!("io error: {k}"),
    })
}

impl Adapter for KodeAdapter {
    fn execute(
        &self,
        capability: &str,
        args: &Args,
        cancel: &AtomicBool,
    ) -> Result<String, AdapterError> {
        match capability {
            "kode.read" => self
                .workspace
                .read(text(args, "path")?, MAX_READ)
                .map_err(ws_err),
            "kode.write" => {
                let content = text(args, "content")?;
                self.workspace
                    .write(text(args, "path")?, content)
                    .map_err(ws_err)?;
                Ok(format!("wrote {} bytes", content.len()))
            }
            "kode.replace" => {
                self.workspace
                    .replace(text(args, "path")?, text(args, "old")?, text(args, "new")?)
                    .map_err(ws_err)?;
                Ok("replaced".into())
            }
            "kode.run" => {
                // whitespace-split argument list: never a shell string
                let argv: Vec<String> = text(args, "command")?
                    .split_whitespace()
                    .map(str::to_owned)
                    .collect();
                let cmd = parse_run(&argv)
                    .map_err(|e| AdapterError::Failed(format!("command refused: {e:?}")))?;
                let out = run(
                    cmd.program,
                    &cmd.args,
                    self.workspace.root(),
                    RUN_TIMEOUT,
                    RUN_CAPTURE,
                    cancel,
                );
                match out.exit {
                    Exit::Code(0) => Ok(out.tail),
                    Exit::Code(c) => Err(AdapterError::Failed(format!("exit {c}\n{}", out.tail))),
                    Exit::Timeout => Err(AdapterError::Failed("timed out".into())),
                    Exit::Cancelled => Err(AdapterError::Failed("cancelled".into())),
                    Exit::SpawnFailed(m) => Err(AdapterError::Failed(format!("spawn failed: {m}"))),
                }
            }
            _ => Err(AdapterError::Unavailable),
        }
    }
}
