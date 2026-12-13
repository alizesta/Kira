//! Chat tools over the one capability Authorizer + ExecutionBroker (KRP-018). Chat does not get a
//! second tool system: it exposes the registered Kode capabilities to the model as native tools,
//! and every call goes through the same `CapabilityActions` the Harness engine uses, including
//! owner approval for elevated actions.
use kira_capability::authorize::{AuthContext, Authorizer};
use kira_capability::broker::ExecutionBroker;
use kira_capability::catalogue::{ArgType, Capability, Catalogue};
use kira_chat::gateway::{ToolCall, ToolSpec};
use kira_chat::tools::{ToolPort, ToolResult};
use kira_harness_core::engine::{ActionOutcome, ActionPort, Call};
use kira_kode::agent::CapabilityActions;
use kira_kode::capabilities::{register as register_capabilities, KodeAdapter, BACKEND};
use kira_kode::workspace::Workspace;
use serde_json::{json, Map, Value};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

#[derive(Clone)]
pub struct ToolContext {
    pub character: String,
    pub session: String,
    pub run_id: String,
    pub user_text: String,
    pub cancel: Arc<AtomicBool>,
}

/// Asks the owner to approve one elevated action; returns the answer (false on silence/cancel).
pub type Approver = Arc<dyn Fn(&str) -> bool + Send + Sync>;

pub trait ToolFactory: Send + Sync {
    /// `None` = no tools for this turn (the turn then runs as plain chat).
    fn open(&self, ctx: ToolContext, approve: Approver) -> Option<Box<dyn ToolPort>>;
}

/// Kode capabilities bound to one workspace folder. Only the owner character (kira) gets tools,
/// matching who can answer `coding.approve`.
pub struct WorkspaceTools {
    workspace: PathBuf,
}

impl WorkspaceTools {
    pub fn new(workspace: PathBuf) -> Self {
        Self { workspace }
    }
}

fn wire_name(id: &str) -> String {
    id.chars()
        .map(|c| if c.is_ascii_alphanumeric() || c == '_' || c == '-' { c } else { '_' })
        .collect()
}

fn spec_for(cap: &Capability) -> ToolSpec {
    let mut props = Map::new();
    let mut required = Vec::new();
    for a in &cap.args {
        let ty = match a.ty {
            ArgType::Str => "string",
            ArgType::Int => "integer",
            ArgType::Num => "number",
            ArgType::Bool => "boolean",
        };
        let mut p = json!({"type": ty});
        if !a.allowed.is_empty() {
            p["enum"] = json!(a.allowed);
        }
        props.insert(a.name.clone(), p);
        if a.required {
            required.push(a.name.clone());
        }
    }
    ToolSpec {
        name: wire_name(&cap.id),
        description: format!("Workspace tool {} (elevated actions need owner approval)", cap.id),
        schema: json!({"type": "object", "properties": props, "required": required}),
    }
}

impl ToolFactory for WorkspaceTools {
    fn open(&self, ctx: ToolContext, approve: Approver) -> Option<Box<dyn ToolPort>> {
        if ctx.character != "kira" {
            return None;
        }
        let workspace = Workspace::open(&self.workspace).ok()?;
        let mut cat = Catalogue::new();
        register_capabilities(&mut cat).ok()?;
        let mut specs = Vec::new();
        let mut names = HashMap::new();
        for cap in cat.list() {
            specs.push(spec_for(cap));
            names.insert(wire_name(&cap.id), cap.id.clone());
        }
        specs.sort_by(|a, b| a.name.cmp(&b.name));
        let mut broker = ExecutionBroker::new(Arc::new(kira_core::kernel::SystemMonotonic::new()));
        broker.register(BACKEND, Arc::new(KodeAdapter::new(workspace)));
        Some(Box::new(CapabilityToolPort {
            authorizer: Authorizer::new(cat, 1),
            broker,
            context: AuthContext {
                character_id: ctx.character,
                session_id: ctx.session,
                run_id: ctx.run_id,
                workspace: Some(self.workspace.to_string_lossy().into_owned()),
                user_text: ctx.user_text,
            },
            cancel: ctx.cancel,
            approve,
            specs,
            names,
        }))
    }
}

struct CapabilityToolPort {
    authorizer: Authorizer,
    broker: ExecutionBroker,
    context: AuthContext,
    cancel: Arc<AtomicBool>,
    approve: Approver,
    specs: Vec<ToolSpec>,
    names: HashMap<String, String>,
}

fn err(text: &str) -> ToolResult {
    ToolResult { text: text.into(), is_error: true }
}

impl ToolPort for CapabilityToolPort {
    fn specs(&self) -> Vec<ToolSpec> {
        self.specs.clone()
    }

    fn execute(&self, call: &ToolCall, cancel: &AtomicBool) -> ToolResult {
        let Some(id) = self.names.get(&call.name) else {
            return err("unknown tool");
        };
        if !call.arguments.is_object() {
            return err("arguments must be a JSON object");
        }
        let engine_call = Call { tool: id.clone(), args: call.arguments.to_string() };
        let mut actions = CapabilityActions {
            authorizer: &self.authorizer,
            broker: &self.broker,
            context: self.context.clone(),
            cancel: Arc::clone(&self.cancel),
        };
        let mut outcome = actions.execute(&engine_call, false);
        if let ActionOutcome::NeedsConfirm { summary } = &outcome {
            if cancel.load(Ordering::SeqCst) || !(self.approve)(summary) {
                return err("the owner did not approve this action");
            }
            outcome = actions.execute(&engine_call, true);
        }
        match outcome {
            ActionOutcome::Done { ok: true, text, .. } => ToolResult { text, is_error: false },
            ActionOutcome::Done { status, text, .. } => err(&format!("{status}: {text}")),
            ActionOutcome::NeedsConfirm { .. } => err("approval did not resolve"),
            ActionOutcome::Unknown(_) => err("the outcome of this action is unknown"),
        }
    }
}

/// Combines independent tool providers into one native-tool surface without creating a second
/// execution or authorization path. Names are unique; the first provider owns a duplicate.
pub struct CompositeToolFactory {
    factories: Vec<Arc<dyn ToolFactory>>,
}

impl CompositeToolFactory {
    pub fn new(factories: Vec<Arc<dyn ToolFactory>>) -> Self {
        Self { factories }
    }
}

struct CompositeToolPort {
    ports: Vec<Box<dyn ToolPort>>,
    owners: HashMap<String, usize>,
    specs: Vec<ToolSpec>,
}

impl ToolFactory for CompositeToolFactory {
    fn open(&self, ctx: ToolContext, approve: Approver) -> Option<Box<dyn ToolPort>> {
        let mut ports = Vec::new();
        let mut owners = HashMap::new();
        let mut specs = Vec::new();
        for factory in &self.factories {
            let Some(port) = factory.open(ctx.clone(), Arc::clone(&approve)) else {
                continue;
            };
            let index = ports.len();
            for spec in port.specs() {
                if owners.contains_key(&spec.name) {
                    continue;
                }
                owners.insert(spec.name.clone(), index);
                specs.push(spec);
            }
            ports.push(port);
        }
        if ports.is_empty() {
            None
        } else {
            specs.sort_by(|a, b| a.name.cmp(&b.name));
            Some(Box::new(CompositeToolPort { ports, owners, specs }))
        }
    }
}

impl ToolPort for CompositeToolPort {
    fn specs(&self) -> Vec<ToolSpec> {
        self.specs.clone()
    }

    fn execute(&self, call: &ToolCall, cancel: &AtomicBool) -> ToolResult {
        match self.owners.get(&call.name).and_then(|index| self.ports.get(*index)) {
            Some(port) => port.execute(call, cancel),
            None => err("unknown tool"),
        }
    }
}
