//! MCP runtime for the Host: every stdio server named in `kira_mcp.json` is started automatically in the
//! background, handshaken and its tools listed, so `mcp.list` reports real state instead of "unavailable".
//! Starting a server never executes a tool: tool calls (and the owner approval they need) are a separate step.
//! The client keeps the security rules of `kira_app::mcp_client` (scrubbed child environment, no shell, server
//! requests refused, bounded waits). HTTP servers are reported as `unsupported` until that transport is wired.
use kira_app::mcp_client::{McpClient, StdioTransport};
use kira_app::mcp_config::{self, ServerConfig, LEVEL_ACTION, LEVEL_READ};
use kira_ipc::dispatch::{Dispatcher, Handler};
use kira_ipc::envelope::IpcError;
use serde_json::{json, Map, Value};
use std::collections::BTreeMap;
use std::path::Path;
use std::sync::{Arc, Mutex, OnceLock};
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::time::Duration;

const MAX_DESCRIPTION: usize = 300;

#[derive(Clone)]
enum Status {
    Starting,
    Ready,
    Failed(String),
    Unsupported,
}

#[derive(Clone)]
struct Tool {
    name: String,
    description: String,
    level: &'static str,
}

struct Entry {
    status: Status,
    tools: Vec<Tool>,
}

pub struct McpRuntime {
    entries: Mutex<BTreeMap<String, Entry>>,
    /// Live connections; dropping one ends its child process.
    clients: Mutex<BTreeMap<String, McpClient<StdioTransport>>>,
}

fn level_name(level: u8) -> &'static str {
    match level {
        LEVEL_READ => "read",
        LEVEL_ACTION => "action",
        _ => "sensitive",
    }
}

fn clean(text: &str) -> String {
    text.chars().filter(|c| !c.is_control()).take(MAX_DESCRIPTION).collect()
}

impl McpRuntime {
    /// Reads `<data_dir>/kira_mcp.json` and starts every stdio server on its own thread.
    pub fn start(data_dir: &Path) -> Arc<Self> {
        let config = mcp_config::load(data_dir);
        let runtime = Arc::new(Self { entries: Mutex::new(BTreeMap::new()), clients: Mutex::new(BTreeMap::new()) });
        for (name, server) in &config.servers {
            let stdio = server.url.is_empty();
            let status = if stdio { Status::Starting } else { Status::Unsupported };
            runtime.entries().insert(name.clone(), Entry { status, tools: Vec::new() });
            if !stdio {
                continue;
            }
            let (rt, server) = (Arc::clone(&runtime), server.clone());
            let panic_runtime = Arc::clone(&rt);
            let panic_name = server.name.clone();
            let spawned = std::thread::Builder::new()
                .name(format!("kira-mcp-{name}"))
                .spawn(move || {
                    if catch_unwind(AssertUnwindSafe(|| rt.boot(&server))).is_err() {
                        panic_runtime.finish(&panic_name, Err("the server worker failed unexpectedly".into()));
                    }
                });
            if spawned.is_err() {
                runtime.finish(name, Err("the server thread could not start".into()));
            }
        }
        runtime
    }

    fn entries(&self) -> std::sync::MutexGuard<'_, BTreeMap<String, Entry>> {
        self.entries.lock().unwrap_or_else(|p| p.into_inner())
    }

    fn boot(&self, server: &ServerConfig) {
        let timeout = Duration::from_secs(u64::from(server.timeout_secs.max(1)));
        let started = (|| -> Result<(McpClient<StdioTransport>, Vec<Tool>), String> {
            // Errors are fixed phrases: they must never echo the command line, paths or server text.
            let transport = StdioTransport::spawn(server, |key| std::env::var(key).ok())
                .map_err(|_| "the server process could not be started".to_owned())?;
            let mut client = McpClient::new(transport);
            client.initialize(timeout).map_err(|_| "the server did not complete the MCP handshake".to_owned())?;
            let listed = client.list_tools(timeout).map_err(|_| "the server's tool list could not be read".to_owned())?;
            let tools = listed
                .iter()
                .filter_map(|t| {
                    let name = t.get("name").and_then(Value::as_str)?.to_owned();
                    let allowed = server.allow.is_empty() || server.allow.contains(&name);
                    if !allowed || server.deny.contains(&name) {
                        return None;
                    }
                    let level = server.levels.get(&name).copied().unwrap_or(server.default_level);
                    let description = clean(t.get("description").and_then(Value::as_str).unwrap_or(""));
                    Some(Tool { name, description, level: level_name(level) })
                })
                .take(server.max_tools as usize)
                .collect();
            Ok((client, tools))
        })();
        match started {
            Ok((client, tools)) => {
                self.clients.lock().unwrap_or_else(|p| p.into_inner()).insert(server.name.clone(), client);
                self.finish(&server.name, Ok(tools));
            }
            Err(why) => self.finish(&server.name, Err(why)),
        }
    }

    fn finish(&self, name: &str, outcome: Result<Vec<Tool>, String>) {
        match outcome {
            Ok(tools) => {
                if let Some(entry) = self.entries().get_mut(name) {
                    entry.status = Status::Ready;
                    entry.tools = tools;
                }
            }
            Err(why) => {
                // Keep lock order consistent with boot's clients-then-entries path.
                // A worker panic after inserting a client must also terminate that child.
                self.clients.lock().unwrap_or_else(|p| p.into_inner()).remove(name);
                if let Some(entry) = self.entries().get_mut(name) {
                    entry.status = Status::Failed(why);
                }
            }
        }
    }

    /// Runtime fields for one server, merged into its `mcp.list` row.
    fn view(&self, name: &str) -> Map<String, Value> {
        let mut out = Map::new();
        let entries = self.entries();
        let Some(entry) = entries.get(name) else { return out };
        let (status, error) = match &entry.status {
            Status::Starting => ("starting", Value::Null),
            Status::Ready => ("ready", Value::Null),
            Status::Failed(why) => ("failed", json!(why)),
            Status::Unsupported => ("unsupported", json!("the HTTP transport is not available yet")),
        };
        out.insert("status".into(), json!(status));
        out.insert("server_error".into(), error);
        let tools: Vec<Value> = entry
            .tools
            .iter()
            .map(|t| json!({"name": t.name, "description": t.description, "level": t.level}))
            .collect();
        out.insert("tools".into(), Value::Array(tools));
        out
    }
}

/// Wraps the existing `mcp.list` so its configuration rows gain live status and tools.
pub fn install(d: &mut Dispatcher, data_dir: &Path) -> Result<(), String> {
    let runtime = McpRuntime::start(data_dir);
    let previous: Arc<OnceLock<Handler>> = Arc::new(OnceLock::new());
    let (prev, rt) = (Arc::clone(&previous), runtime);
    let old = d.replace(
        "mcp.list",
        Box::new(move |request| {
            let base = prev.get().ok_or_else(|| IpcError::new("internal_error", "mcp.list is not ready", true))?;
            let mut value = base(request)?;
            if let Some(object) = value.as_object_mut() {
                let mut ready = false;
                if let Some(Value::Array(servers)) = object.get_mut("servers") {
                    for server in servers {
                        let name = server.get("name").and_then(Value::as_str).unwrap_or_default().to_owned();
                        if let Some(row) = server.as_object_mut() {
                            row.extend(rt.view(&name));
                            ready |= row.get("status").and_then(Value::as_str) == Some("ready");
                        }
                    }
                }
                // The runtime counts as connected only once a server finished its handshake.
                if ready {
                    object.insert("available".into(), json!(true));
                    object.insert("runtime_state".into(), json!("running"));
                }
            }
            Ok(value)
        }),
    )?;
    previous.set(old).map_err(|_| "mcp.list wrapper installed twice".to_owned())
}
