//! Bridge from MCP tools to the KRP-019 capability catalogue and execution broker (feature
//! `capability`). MCP tools are untrusted: this module only DECLARES them (permission, argument
//! types, external-content taint) and RUNS them when the broker hands over an `Authorized` call.
//! It never decides permission.
//!
//! Mapping: `Level::Read` → `Permission::Read`, `Action` → `Control`, `Sensitive` → `Elevated`.
//! Every MCP capability is `external` (its result taints the turn). Server keywords become the
//! intent gate: the user's current message must mention one. Tools whose schema needs nested
//! (object/array) arguments cannot be validated by the catalogue and are not registered.
use crate::mcp::config::{Level, ServerConfig};
use crate::mcp::registry::McpTool;
use kira_capability::authorize::Args;
use kira_capability::broker::{Adapter, AdapterError};
use kira_capability::catalogue::{
    ArgSpec, ArgType, Capability, Catalogue, CatalogueError, Permission,
};
use serde_json::Value;
use std::collections::BTreeMap;
use std::sync::atomic::AtomicBool;
use std::sync::Arc;
use std::time::Duration;

pub const BACKEND: &str = "mcp";
const MAX_ID: usize = 96;
const MAX_RESULT_CHARS: usize = 20_000;

pub fn permission_for(level: Level) -> Permission {
    match level {
        Level::Read => Permission::Read,
        Level::Action => Permission::Control,
        Level::Sensitive => Permission::Elevated,
    }
}

fn id_part(raw: &str) -> String {
    raw.to_lowercase()
        .chars()
        .map(|c| {
            if c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_' {
                c
            } else {
                '_'
            }
        })
        .collect()
}

/// `mcp.<server>.<tool>`; `None` when it would not fit the catalogue's id rules.
pub fn capability_id(tool: &McpTool) -> Option<String> {
    let id = format!("mcp.{}.{}", id_part(&tool.server), id_part(&tool.name));
    (id.len() <= MAX_ID).then_some(id)
}

fn arg_specs(schema: &Value) -> Option<Vec<ArgSpec>> {
    let props = schema.get("properties").and_then(Value::as_object);
    let required: Vec<&str> = schema
        .get("required")
        .and_then(Value::as_array)
        .map(|a| a.iter().filter_map(Value::as_str).collect())
        .unwrap_or_default();
    let mut out = Vec::new();
    for (name, spec) in props.into_iter().flatten() {
        let ty = match spec.get("type").and_then(Value::as_str)? {
            "string" => ArgType::Str,
            "integer" => ArgType::Int,
            "number" => ArgType::Num,
            "boolean" => ArgType::Bool,
            _ => return None,
        };
        let mut arg = ArgSpec::new(name, ty, required.contains(&name.as_str()));
        if let Some(values) = spec.get("enum").and_then(Value::as_array) {
            arg.allowed = values
                .iter()
                .filter_map(Value::as_str)
                .map(str::to_owned)
                .collect();
        }
        out.push(arg);
    }
    if required.iter().any(|r| !out.iter().any(|a| a.name == *r)) {
        return None;
    }
    Some(out)
}

/// The capability declaration of one MCP tool, or `None` when it cannot be represented safely.
pub fn capability_for(tool: &McpTool, server: &ServerConfig) -> Option<Capability> {
    let id = capability_id(tool)?;
    let mut cap = Capability::new(&id, permission_for(tool.level), BACKEND);
    cap.domain = "mcp".into();
    cap.external = true;
    cap.intent_keywords = server.keywords.clone();
    cap.args = arg_specs(&tool.input_schema)?;
    cap.timeout = Duration::from_secs(server.timeout_secs);
    Some(cap)
}

/// Registers every representable tool; returns the ids that were registered and how many were
/// skipped (unsupported schema, bad id, duplicate).
pub fn register_all(
    catalogue: &mut Catalogue,
    servers: &BTreeMap<String, ServerConfig>,
    tools: &[McpTool],
) -> (Vec<String>, usize) {
    let mut registered = Vec::new();
    let mut skipped = 0;
    for tool in tools {
        let server = servers
            .values()
            .find(|s| crate::mcp::config::safe_name(&s.name) == tool.server);
        let cap = server.and_then(|s| capability_for(tool, s));
        match cap {
            Some(cap) => {
                let id = cap.id.clone();
                match catalogue.register(cap) {
                    Ok(()) => registered.push(id),
                    Err(CatalogueError::InvalidId | CatalogueError::Duplicate)
                    | Err(CatalogueError::NoBackend) => skipped += 1,
                }
            }
            None => skipped += 1,
        }
    }
    (registered, skipped)
}

/// Text of a `tools/call` result and whether the server flagged it as an error. Non-text blocks
/// are named, never inlined.
pub fn render_result(result: &Value) -> (String, bool) {
    let is_error = result
        .get("isError")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let mut parts = Vec::new();
    for block in result
        .get("content")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
    {
        match (
            block.get("type").and_then(Value::as_str),
            block.get("text").and_then(Value::as_str),
        ) {
            (Some("text"), Some(text)) => parts.push(text.to_owned()),
            (Some(kind), _) => parts.push(format!("[{kind} content omitted]")),
            _ => {}
        }
    }
    (
        parts.join("\n").chars().take(MAX_RESULT_CHARS).collect(),
        is_error,
    )
}

/// How the adapter reaches a connected server (stdio or HTTP client owned by the hub).
pub trait McpCaller: Send + Sync {
    fn call(
        &self,
        server: &str,
        tool: &str,
        arguments: Value,
        timeout: Duration,
        cancel: &AtomicBool,
    ) -> Result<Value, String>;
}

struct Target {
    server: String,
    tool: String,
    timeout: Duration,
}

/// The broker backend named [`BACKEND`].
pub struct McpAdapter {
    caller: Arc<dyn McpCaller>,
    targets: BTreeMap<String, Target>,
}

impl McpAdapter {
    pub fn new(
        caller: Arc<dyn McpCaller>,
        servers: &BTreeMap<String, ServerConfig>,
        tools: &[McpTool],
    ) -> Self {
        let mut targets = BTreeMap::new();
        for tool in tools {
            let Some(id) = capability_id(tool) else {
                continue;
            };
            let timeout = servers
                .values()
                .find(|s| crate::mcp::config::safe_name(&s.name) == tool.server)
                .map_or(Duration::from_secs(30), |s| {
                    Duration::from_secs(s.timeout_secs)
                });
            targets.entry(id).or_insert(Target {
                server: tool.server.clone(),
                tool: tool.name.clone(),
                timeout,
            });
        }
        Self { caller, targets }
    }
}

impl Adapter for McpAdapter {
    fn execute(
        &self,
        capability: &str,
        args: &Args,
        cancel: &AtomicBool,
    ) -> Result<String, AdapterError> {
        let Some(target) = self.targets.get(capability) else {
            return Err(AdapterError::Unavailable);
        };
        let result = self
            .caller
            .call(
                &target.server,
                &target.tool,
                Value::Object(args.clone()),
                target.timeout,
                cancel,
            )
            .map_err(AdapterError::Failed)?;
        let (text, is_error) = render_result(&result);
        if is_error {
            Err(AdapterError::Failed(text))
        } else {
            Ok(text)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mcp::config::Transport;
    use crate::mcp::registry::build_catalog;
    use kira_capability::authorize::{AuthContext, Authorizer, Decision, Deny};
    use kira_capability::broker::{ExecutionBroker, Status};
    use serde_json::json;
    use std::sync::Mutex;

    fn server(keywords: &[&str]) -> ServerConfig {
        ServerConfig {
            name: "Notes".into(),
            transport: Transport::Http {
                url: "https://m.example/mcp".into(),
                headers_env: BTreeMap::new(),
            },
            allow: vec![],
            deny: vec![],
            levels: BTreeMap::from([("search".to_owned(), Level::Read)]),
            default_level: Level::Sensitive,
            timeout_secs: 20,
            max_tools: 20,
            keywords: keywords.iter().map(|s| (*s).to_owned()).collect(),
        }
    }

    fn tools(cfg: &ServerConfig) -> Vec<McpTool> {
        build_catalog(
            cfg,
            &[
                json!({"name":"search","inputSchema":{"type":"object",
                    "properties":{"q":{"type":"string"},"limit":{"type":"integer"}},
                    "required":["q"]}}),
                json!({"name":"wipe","inputSchema":{"type":"object","properties":{}}}),
                json!({"name":"nested","inputSchema":{"type":"object",
                    "properties":{"o":{"type":"object"}}}}),
            ],
        )
    }

    struct Fake(Mutex<Vec<(String, String, Value)>>, Value);
    impl McpCaller for Fake {
        fn call(
            &self,
            server: &str,
            tool: &str,
            arguments: Value,
            _t: Duration,
            _c: &AtomicBool,
        ) -> Result<Value, String> {
            self.0
                .lock()
                .expect("lock")
                .push((server.into(), tool.into(), arguments));
            Ok(self.1.clone())
        }
    }

    fn ctx(text: &str) -> AuthContext {
        AuthContext {
            character_id: "c".into(),
            session_id: "s".into(),
            run_id: "r".into(),
            workspace: None,
            user_text: text.into(),
        }
    }

    #[test]
    fn levels_map_to_permissions_and_unrepresentable_tools_are_skipped() {
        let cfg = server(&[]);
        let list = tools(&cfg);
        let mut cat = Catalogue::new();
        let servers = BTreeMap::from([("notes".to_owned(), cfg)]);
        let (ids, skipped) = register_all(&mut cat, &servers, &list);
        assert_eq!(ids, ["mcp.notes.search", "mcp.notes.wipe"]);
        assert_eq!(skipped, 1);
        let search = cat.get("mcp.notes.search").expect("search");
        assert_eq!(search.permission, Permission::Read);
        assert!(search.external);
        assert_eq!(
            cat.get("mcp.notes.wipe").expect("wipe").permission,
            Permission::Elevated
        );
    }

    #[test]
    fn broker_runs_an_authorized_call_and_taints_the_turn() {
        let cfg = server(&[]);
        let list = tools(&cfg);
        let servers = BTreeMap::from([("notes".to_owned(), cfg)]);
        let mut cat = Catalogue::new();
        register_all(&mut cat, &servers, &list);
        let fake = Arc::new(Fake(
            Mutex::new(vec![]),
            json!({"content":[{"type":"text","text":"found 2"},{"type":"image"}]}),
        ));
        let mut broker =
            ExecutionBroker::new(Arc::new(kira_core::kernel::SystemMonotonic::default()));
        broker.register(
            BACKEND,
            Arc::new(McpAdapter::new(fake.clone(), &servers, &list)),
        );
        let auth = Authorizer::new(cat, 1);
        let args: Args = json!({"q": "tea"}).as_object().cloned().expect("obj");
        let Decision::Allow(call) = auth.authorize(&ctx("hi"), "mcp.notes.search", &args) else {
            panic!("search must be allowed");
        };
        let res = broker.execute(&call, &AtomicBool::new(false));
        assert_eq!(res.status, Status::Ok);
        assert_eq!(res.text, "found 2\n[image content omitted]");
        auth.record_result(&call, true);
        assert!(auth.is_tainted("s"));
        let seen = fake.0.lock().expect("lock");
        assert_eq!(seen[0].0, "notes");
        assert_eq!(seen[0].2["q"], "tea");
    }

    #[test]
    fn broker_never_runs_what_authorization_refuses() {
        let cfg = server(&["notes"]);
        let list = tools(&cfg);
        let servers = BTreeMap::from([("notes".to_owned(), cfg)]);
        let mut cat = Catalogue::new();
        register_all(&mut cat, &servers, &list);
        let auth = Authorizer::new(cat, 1);
        let args: Args = json!({"q": "tea"}).as_object().cloned().expect("obj");
        assert_eq!(
            auth.authorize(&ctx("hello"), "mcp.notes.search", &args),
            Decision::Deny(Deny::IntentRequired)
        );
        let bad: Args = json!({"q": 5}).as_object().cloned().expect("obj");
        assert!(matches!(
            auth.authorize(&ctx("my notes"), "mcp.notes.search", &bad),
            Decision::Deny(Deny::BadArgs(_))
        ));
        let none: Args = Args::new();
        assert!(matches!(
            auth.authorize(&ctx("my notes"), "mcp.notes.wipe", &none),
            Decision::RequireApproval { .. }
        ));
    }

    #[test]
    fn server_errors_and_unknown_ids_are_reported_not_hidden() {
        let cfg = server(&[]);
        let list = tools(&cfg);
        let servers = BTreeMap::from([("notes".to_owned(), cfg)]);
        let fake = Arc::new(Fake(
            Mutex::new(vec![]),
            json!({"isError": true, "content":[{"type":"text","text":"boom"}]}),
        ));
        let adapter = McpAdapter::new(fake, &servers, &list);
        let cancel = AtomicBool::new(false);
        assert_eq!(
            adapter.execute("mcp.notes.search", &Args::new(), &cancel),
            Err(AdapterError::Failed("boom".into()))
        );
        assert_eq!(
            adapter.execute("mcp.other.x", &Args::new(), &cancel),
            Err(AdapterError::Unavailable)
        );
    }
}
