//! MCP runtime for the Host: every configured stdio or Streamable HTTP server named in `kira_mcp.json`
//! is started on an owned worker, handshaken and its tools listed, so `mcp.list` reports live state.
//! Only ready, allow-listed tools with supported bounded schemas are exposed to Chat. Calls use the shared
//! Capability Authorizer/ExecutionBroker and the same owner-approval event handled by `coding.approve`.
//! The client keeps the security rules of `aone_app::mcp_client` (scrubbed stdio child environment, no shell,
//! server requests refused, bounded waits and cooperative cancellation). HTTP endpoints use the shared
//! outbound SSRF policy and DNS pinning; redirects, private destinations and environment proxies are disabled.
use crate::chat_tools::{Approver, ToolContext, ToolFactory};
use aone_app::mcp_client::{McpClient, Transport};
use crate::mcp_http::HttpTransport;
use crate::mcp_stdio::StdioTransport;
use aone_app::mcp_config::{ServerConfig, LEVEL_ACTION, LEVEL_READ};
use crate::mcp_config_store;
use aone_capability::authorize::{AuthContext, Authorizer, Decision, Deny};
use aone_capability::broker::{Adapter, AdapterError, ExecutionBroker, Status as BrokerStatus};
use aone_capability::catalogue::{ArgSpec, ArgType, Capability, Catalogue, Permission};
use aone_chat::gateway::{ToolCall, ToolSpec};
use aone_chat::tools::{ToolPort, ToolResult};
use aone_core::kernel::SystemMonotonic;
use aone_ipc::dispatch::{Dispatcher, Handler};
use aone_ipc::envelope::IpcError;
use serde_json::{json, Map, Value};
use std::collections::{BTreeMap, HashMap};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::thread::{self, JoinHandle};
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::time::Duration;

const MAX_DESCRIPTION: usize = 300;
const MAX_TOOL_SCHEMA_BYTES: usize = 64 * 1024;
const MAX_TOOL_ARGUMENT_BYTES: usize = 64 * 1024;
const MAX_TOOL_OUTPUT_BYTES: usize = 16 * 1024;
const MAX_SCHEMA_DEPTH: usize = 16;
const MAX_EXPOSED_MCP_TOOLS: usize = 64;
const MCP_BACKEND: &str = "mcp";

#[derive(Clone)]
enum Status {
    Starting,
    Ready,
    Failed(String),
}

#[derive(Clone)]
struct Tool {
    name: String,
    display_name: String,
    description: String,
    level: u8,
    input_schema: Value,
    wire_name: String,
    capability_id: String,
    timeout_secs: u32,
}

struct Entry {
    status: Status,
    tools: Vec<Tool>,
}

type McpClientHandle = Arc<Mutex<McpClient<ErasedTransport>>>;

/// Local newtype required by Rust's orphan rules when erasing Host-owned transports.
struct ErasedTransport(Box<dyn Transport>);

impl Transport for ErasedTransport {
    fn request(&mut self, method: &str, params: Value, timeout: Duration) -> Result<Value, aone_app::mcp_client::McpError> {
        self.0.request(method, params, timeout)
    }

    fn request_cancellable(
        &mut self,
        method: &str,
        params: Value,
        timeout: Duration,
        cancel: &AtomicBool,
    ) -> Result<Value, aone_app::mcp_client::McpError> {
        self.0.request_cancellable(method, params, timeout, cancel)
    }

    fn notify(&mut self, method: &str, params: Value, required: bool) -> Result<(), aone_app::mcp_client::McpError> {
        self.0.notify(method, params, required)
    }

    fn alive(&mut self) -> bool {
        self.0.alive()
    }

    fn stderr_tail(&self) -> String {
        self.0.stderr_tail()
    }

    fn close(&mut self) {
        self.0.close();
    }
}

pub struct McpRuntime {
    entries: Mutex<BTreeMap<String, Entry>>,
    /// Per-server locks keep a slow MCP call from blocking unrelated servers.
    /// The map lock is held only while cloning/removing a connection handle.
    clients: Mutex<BTreeMap<String, McpClientHandle>>,
    workers: Mutex<Vec<JoinHandle<()>>>,
}

/// Acquire a per-server client lock without blocking past its deadline or ignoring cancel.
fn lock_with_deadline<'a, T>(
    mutex: &'a Mutex<T>,
    deadline: std::time::Instant,
    cancel: &AtomicBool,
) -> Result<std::sync::MutexGuard<'a, T>, String> {
    loop {
        if cancel.load(Ordering::SeqCst) {
            return Err("tool call cancelled".into());
        }
        match mutex.try_lock() {
            Ok(guard) => return Ok(guard),
            Err(std::sync::TryLockError::Poisoned(poisoned)) => return Ok(poisoned.into_inner()),
            Err(std::sync::TryLockError::WouldBlock) => {
                let remaining = deadline.saturating_duration_since(std::time::Instant::now());
                if remaining.is_zero() {
                    return Err("MCP tool call timed out waiting for the server".into());
                }
                std::thread::sleep(remaining.min(Duration::from_millis(5)));
            }
        }
    }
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

fn safe_component(text: &str, limit: usize) -> String {
    let value: String = text
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c.to_ascii_lowercase() } else { '_' })
        .take(limit)
        .collect();
    if value.is_empty() { "tool".into() } else { value }
}

fn stable_suffix(text: &str) -> u32 {
    text.bytes().fold(2_166_136_261u32, |hash, byte| (hash ^ u32::from(byte)).wrapping_mul(16_777_619))
}

fn schema_shape_supported(schema: &Value, depth: usize) -> bool {
    if depth > MAX_SCHEMA_DEPTH {
        return false;
    }
    let Some(object) = schema.as_object() else { return false };
    const ALLOWED: &[&str] = &[
        "$schema", "$id", "title", "description", "default", "examples", "type",
        "properties", "required", "additionalProperties", "items", "enum",
        "minimum", "maximum", "minLength", "maxLength", "minItems", "maxItems",
        "minProperties", "maxProperties",
    ];
    if object.keys().any(|key| !ALLOWED.contains(&key.as_str())) {
        return false;
    }
    if let Some(kind) = object.get("type") {
        if !kind.as_str().is_some_and(|kind| matches!(kind, "object" | "array" | "string" | "integer" | "number" | "boolean" | "null")) {
            return false;
        }
    }
    if let Some(required) = object.get("required") {
        if !required.as_array().is_some_and(|items| items.iter().all(Value::is_string)) {
            return false;
        }
    }
    if let Some(values) = object.get("enum") {
        if !values.is_array() {
            return false;
        }
    }
    for key in ["minimum", "maximum"] {
        if object.get(key).is_some_and(|value| !value.is_number()) {
            return false;
        }
    }
    for key in ["minLength", "maxLength", "minItems", "maxItems", "minProperties", "maxProperties"] {
        if object.get(key).is_some_and(|value| value.as_u64().is_none()) {
            return false;
        }
    }
    if let Some(properties) = object.get("properties") {
        let Some(properties) = properties.as_object() else { return false };
        if properties.len() > 64 || properties.values().any(|value| !schema_shape_supported(value, depth + 1)) {
            return false;
        }
    }
    if let Some(items) = object.get("items") {
        if !schema_shape_supported(items, depth + 1) {
            return false;
        }
    }
    if let Some(additional) = object.get("additionalProperties") {
        if additional.is_object() && !schema_shape_supported(additional, depth + 1) {
            return false;
        }
        if !additional.is_object() && !additional.is_boolean() {
            return false;
        }
    }
    true
}

fn validate_tool_schema(schema: &Value) -> bool {
    schema.get("type").and_then(Value::as_str).is_none_or(|kind| kind == "object")
        && serde_json::to_vec(schema).is_ok_and(|bytes| bytes.len() <= MAX_TOOL_SCHEMA_BYTES)
        && schema_shape_supported(schema, 0)
}

fn sanitize_tool_schema(schema: &mut Value) {
    let Some(object) = schema.as_object_mut() else { return };
    for key in ["$schema", "$id", "title", "description", "default", "examples"] {
        object.remove(key);
    }
    if let Some(properties) = object.get_mut("properties").and_then(Value::as_object_mut) {
        for property in properties.values_mut() {
            sanitize_tool_schema(property);
        }
    }
    if let Some(items) = object.get_mut("items") {
        sanitize_tool_schema(items);
    }
    if let Some(additional) = object.get_mut("additionalProperties") {
        if additional.is_object() {
            sanitize_tool_schema(additional);
        }
    }
}

fn validate_schema_value(schema: &Value, value: &Value, depth: usize) -> Result<(), &'static str> {
    if depth > MAX_SCHEMA_DEPTH {
        return Err("schema nesting limit exceeded");
    }
    let object = schema.as_object().ok_or("invalid tool schema")?;
    if let Some(values) = object.get("enum").and_then(Value::as_array) {
        if !values.contains(value) {
            return Err("argument value is not allowed");
        }
    }
    let kind = object.get("type").and_then(Value::as_str).or_else(|| {
        if object.contains_key("properties") || object.contains_key("required") || object.contains_key("additionalProperties") {
            Some("object")
        } else if object.contains_key("items") {
            Some("array")
        } else if object.contains_key("minLength") || object.contains_key("maxLength") {
            Some("string")
        } else if object.contains_key("minimum") || object.contains_key("maximum") {
            Some("number")
        } else {
            None
        }
    });
    let Some(kind) = kind else { return Ok(()) };
    match kind {
        "object" => {
            let args = value.as_object().ok_or("arguments must be an object")?;
            let count = args.len() as u64;
            if count > 64
                || object.get("minProperties").and_then(Value::as_u64).is_some_and(|min| count < min)
                || object.get("maxProperties").and_then(Value::as_u64).is_some_and(|max| count > max)
            {
                return Err("argument property count is outside the allowed range");
            }
            if let Some(required) = object.get("required").and_then(Value::as_array) {
                for key in required {
                    let key = key.as_str().ok_or("invalid required property")?;
                    if !args.contains_key(key) {
                        return Err("a required argument is missing");
                    }
                }
            }
            let properties = object.get("properties").and_then(Value::as_object);
            let additional = object.get("additionalProperties");
            for (key, item) in args {
                match properties.and_then(|props| props.get(key)) {
                    Some(property_schema) => validate_schema_value(property_schema, item, depth + 1)?,
                    None if additional == Some(&Value::Bool(false)) => return Err("unknown argument property"),
                    None => {
                        if let Some(additional_schema) = additional.filter(|value| value.is_object()) {
                            validate_schema_value(additional_schema, item, depth + 1)?;
                        }
                    }
                }
            }
        }
        "array" => {
            let items = value.as_array().ok_or("argument must be an array")?;
            let count = items.len() as u64;
            if count > 256
                || object.get("minItems").and_then(Value::as_u64).is_some_and(|min| count < min)
                || object.get("maxItems").and_then(Value::as_u64).is_some_and(|max| count > max)
            {
                return Err("argument array size is outside the allowed range");
            }
            if let Some(item_schema) = object.get("items") {
                for item in items {
                    validate_schema_value(item_schema, item, depth + 1)?;
                }
            }
        }
        "string" => {
            let text = value.as_str().ok_or("argument must be a string")?;
            let length = text.chars().count() as u64;
            if length > 65_536
                || object.get("minLength").and_then(Value::as_u64).is_some_and(|min| length < min)
                || object.get("maxLength").and_then(Value::as_u64).is_some_and(|max| length > max)
            {
                return Err("string argument length is outside the allowed range");
            }
        }
        "integer" => {
            if !(value.is_i64() || value.is_u64()) {
                return Err("argument must be an integer");
            }
        }
        "number" => {
            if !value.is_number() {
                return Err("argument must be a number");
            }
        }
        "boolean" => {
            if !value.is_boolean() {
                return Err("argument must be a boolean");
            }
        }
        "null" => {
            if !value.is_null() {
                return Err("argument must be null");
            }
        }
        _ => return Err("tool schema uses an unsupported type"),
    }
    if let Some(number) = value.as_f64().filter(|_| value.is_number()) {
        if object.get("minimum").and_then(Value::as_f64).is_some_and(|min| number < min)
            || object.get("maximum").and_then(Value::as_f64).is_some_and(|max| number > max)
        {
            return Err("numeric argument is outside the allowed range");
        }
    }
    Ok(())
}

fn validate_tool_arguments(schema: &Value, arguments: &Value) -> Result<(), &'static str> {
    if serde_json::to_vec(arguments).map_err(|_| "arguments could not be encoded")?.len() > MAX_TOOL_ARGUMENT_BYTES {
        return Err("tool arguments exceed the size limit");
    }
    validate_schema_value(schema, arguments, 0)
}

impl McpRuntime {
    /// Reads `<data_dir>/kira_mcp.json` and starts every stdio server on its own thread.
    pub fn start(data_dir: &Path) -> Arc<Self> {
        let config = mcp_config_store::load(data_dir);
        let runtime = Arc::new(Self {
            entries: Mutex::new(BTreeMap::new()),
            clients: Mutex::new(BTreeMap::new()),
            workers: Mutex::new(Vec::new()),
        });
        for (name, server) in &config.servers {
            runtime.entries().insert(name.clone(), Entry { status: Status::Starting, tools: Vec::new() });
            let (rt, server) = (Arc::clone(&runtime), server.clone());
            let panic_runtime = Arc::clone(&rt);
            let panic_name = server.name.clone();
            let spawned = thread::Builder::new()
                .name(format!("aone-mcp-{name}"))
                .spawn(move || {
                    if catch_unwind(AssertUnwindSafe(|| rt.boot(&server))).is_err() {
                        panic_runtime.finish(&panic_name, Err("the server worker failed unexpectedly".into()));
                    }
                });
            match spawned {
                Ok(worker) => runtime.workers.lock().unwrap_or_else(|p| p.into_inner()).push(worker),
                Err(_) => runtime.finish(name, Err("the server thread could not start".into())),
            }
        }
        runtime
    }

    fn entries(&self) -> std::sync::MutexGuard<'_, BTreeMap<String, Entry>> {
        self.entries.lock().unwrap_or_else(|p| p.into_inner())
    }

    fn boot(&self, server: &ServerConfig) {
        let timeout = Duration::from_secs(u64::from(server.timeout_secs.max(1)));
        let started = (|| -> Result<(McpClient<ErasedTransport>, Vec<Tool>), String> {
            // Errors are fixed phrases: they must never echo the command line, paths or server text.
            let transport: Box<dyn Transport> = if server.command.is_empty() {
                Box::new(HttpTransport::connect(server)
                    .map_err(|_| "the HTTP server could not be connected".to_owned())?)
            } else {
                Box::new(StdioTransport::spawn(server, |key| std::env::var(key).ok())
                    .map_err(|_| "the server process could not be started".to_owned())?)
            };
            let mut client = McpClient::new(ErasedTransport(transport));
            client.initialize(timeout).map_err(|_| "the server did not complete the MCP handshake".to_owned())?;
            let listed = client.list_tools(timeout).map_err(|_| "the server's tool list could not be read".to_owned())?;
            let tools = listed
                .iter()
                .enumerate()
                .filter_map(|(index, t)| {
                    let name = t.get("name").and_then(Value::as_str)?.to_owned();
                    let allowed = server.allow.is_empty() || server.allow.contains(&name);
                    if !allowed || server.deny.contains(&name) {
                        return None;
                    }
                    let level = server.levels.get(&name).copied().unwrap_or(server.default_level);
                    let mut input_schema = t.get("inputSchema").cloned()
                        .unwrap_or_else(|| json!({"type": "object", "properties": {}, "additionalProperties": false}));
                    let Some(schema_object) = input_schema.as_object_mut() else { return None };
                    if !schema_object.contains_key("type") {
                        schema_object.insert("type".into(), json!("object"));
                    }
                    if !validate_tool_schema(&input_schema) {
                        return None;
                    }
                    sanitize_tool_schema(&mut input_schema);
                    let server_part = safe_component(&server.name, 32);
                    let tool_part = safe_component(&name, 32);
                    let suffix = stable_suffix(&format!("{}\0{}\0{}", server.name, name, index));
                    let wire_name = format!("mcp__{}__{}_{suffix:08x}", safe_component(&server.name, 16), safe_component(&name, 16));
                    let capability_id = format!("mcp.{server_part}.{tool_part}.{index}");
                    let description = clean(t.get("description").and_then(Value::as_str).unwrap_or(""));
                    let display_name = clean(&name);
                    if display_name.is_empty() {
                        return None;
                    }
                    Some(Tool {
                        name,
                        display_name,
                        description,
                        level,
                        input_schema,
                        wire_name,
                        capability_id,
                        timeout_secs: server.timeout_secs.max(1),
                    })
                })
                .take(server.max_tools as usize)
                .collect();
            Ok((client, tools))
        })();
        match started {
            Ok((client, tools)) => {
                self.clients.lock().unwrap_or_else(|p| p.into_inner()).insert(server.name.clone(), Arc::new(Mutex::new(client)));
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

    /// Tools from servers that completed the MCP handshake and passed the configured allow/deny list.
    fn available_tools(&self) -> Vec<(String, Tool)> {
        self.entries()
            .iter()
            .filter(|(_, entry)| matches!(&entry.status, Status::Ready))
            .flat_map(|(server, entry)| entry.tools.iter().cloned().map(|tool| (server.clone(), tool)))
            .take(MAX_EXPOSED_MCP_TOOLS)
            .collect()
    }

    fn execute_tool(
        &self,
        server: &str,
        tool: &str,
        arguments: Value,
        timeout: Duration,
        cancel: &AtomicBool,
    ) -> Result<Value, String> {
        if cancel.load(Ordering::SeqCst) {
            return Err("tool call cancelled".into());
        }
        let client = self.clients
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .get(server)
            .cloned()
            .ok_or_else(|| "MCP server is unavailable".to_owned())?;
        // Never hold the global connection-map lock while waiting on a server response.
        // Calls to different MCP servers can proceed independently; one server's JSON-RPC
        // transport remains serialized by its own client mutex. Waiting for that per-server
        // lock is cancellation- and deadline-aware so one hung call cannot park later ones.
        let deadline = std::time::Instant::now() + timeout;
        let mut guard = lock_with_deadline(&client, deadline, cancel)?;
        let remaining = deadline.saturating_duration_since(std::time::Instant::now());
        if remaining.is_zero() {
            return Err("MCP tool call timed out waiting for the server".into());
        }
        let result = guard
            .call_tool_cancellable(tool, arguments, remaining, cancel)
            .map(Value::Object)
            .map_err(|error| error.to_string());
        drop(guard);
        result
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
        };
        out.insert("status".into(), json!(status));
        out.insert("server_error".into(), error);
        let tools: Vec<Value> = entry
            .tools
            .iter()
            .map(|t| json!({"name": clean(&t.display_name), "description": t.description, "level": level_name(t.level)}))
            .collect();
        out.insert("tools".into(), Value::Array(tools));
        out
    }
}

fn aggregate_runtime_state(
    configuration_valid: bool,
    configured: usize,
    ready: usize,
    starting: usize,
) -> &'static str {
    if !configuration_valid {
        "failed"
    } else if configured == 0 {
        "no_servers"
    } else if ready == configured {
        "connected"
    } else if ready > 0 {
        "degraded"
    } else if starting > 0 {
        "starting"
    } else {
        "failed"
    }
}

/// Wraps the existing `mcp.list` so its configuration rows gain live status and tools.
pub fn install(d: &mut Dispatcher, data_dir: &Path) -> Result<Arc<McpRuntime>, String> {
    let runtime = McpRuntime::start(data_dir);
    let previous: Arc<OnceLock<Handler>> = Arc::new(OnceLock::new());
    let (prev, rt) = (Arc::clone(&previous), Arc::clone(&runtime));
    let old = d.replace(
        "mcp.list",
        Box::new(move |request| {
            let base = prev.get().ok_or_else(|| IpcError::new("internal_error", "mcp.list is not ready", true))?;
            let mut value = base(request)?;
            if let Some(object) = value.as_object_mut() {
                let mut ready = 0usize;
                let mut starting = 0usize;
                let configured = object
                    .get("configured_server_count")
                    .and_then(Value::as_u64)
                    .unwrap_or_default() as usize;
                if let Some(Value::Array(servers)) = object.get_mut("servers") {
                    for server in servers {
                        let name = server.get("name").and_then(Value::as_str).unwrap_or_default().to_owned();
                        if let Some(row) = server.as_object_mut() {
                            row.extend(rt.view(&name));
                            match row.get("status").and_then(Value::as_str) {
                                Some("ready") => ready += 1,
                                Some("starting") => starting += 1,
                                _ => {}
                            }
                        }
                    }
                }
                let configuration_valid = object
                    .get("configuration_valid")
                    .and_then(Value::as_bool)
                    .unwrap_or(false);
                let state = aggregate_runtime_state(configuration_valid, configured, ready, starting);
                object.insert("available".into(), json!(ready > 0));
                object.insert("runtime_state".into(), json!(state));
                object.insert("ready_server_count".into(), json!(ready));
                object.insert("starting_server_count".into(), json!(starting));
                object.insert("failed_server_count".into(), json!(configured.saturating_sub(ready + starting)));
            }
            Ok(value)
        }),
    )?;
    previous.set(old).map_err(|_| "mcp.list wrapper installed twice".to_owned())?;
    Ok(runtime)
}


#[cfg(test)]
mod runtime_state_tests {
    use super::aggregate_runtime_state;

    #[test]
    fn reports_configuration_and_connection_states_without_a_boolean_ambiguity() {
        assert_eq!(aggregate_runtime_state(true, 0, 0, 0), "no_servers");
        assert_eq!(aggregate_runtime_state(true, 2, 0, 2), "starting");
        assert_eq!(aggregate_runtime_state(true, 2, 2, 0), "connected");
        assert_eq!(aggregate_runtime_state(true, 2, 1, 0), "degraded");
        assert_eq!(aggregate_runtime_state(true, 2, 0, 0), "failed");
        assert_eq!(aggregate_runtime_state(false, 0, 0, 0), "failed");
    }
}

#[derive(Clone)]
#[allow(dead_code)]
struct ToolRef {
    server: String,
    name: String,
    display_name: String,
    capability_id: String,
    input_schema: Value,
}

struct McpAdapter {
    runtime: Arc<McpRuntime>,
    bindings: HashMap<String, (String, String, Duration)>,
}

impl Adapter for McpAdapter {
    fn execute(
        &self,
        capability: &str,
        args: &aone_capability::authorize::Args,
        cancel: &AtomicBool,
    ) -> Result<String, AdapterError> {
        let (server, tool, timeout) = self.bindings.get(capability)
            .ok_or_else(|| AdapterError::Failed("unknown MCP capability".into()))?;
        let raw = args.get("arguments_json").and_then(Value::as_str)
            .ok_or_else(|| AdapterError::Failed("invalid MCP arguments".into()))?;
        let arguments: Value = serde_json::from_str(raw)
            .map_err(|_| AdapterError::Failed("invalid MCP arguments".into()))?;
        let result = self.runtime.execute_tool(server, tool, arguments, *timeout, cancel)
            .map_err(AdapterError::Failed)?;
        let encoded = serde_json::to_string(&result)
            .map_err(|_| AdapterError::Failed("MCP result could not be encoded".into()))?;
        if result.get("isError").and_then(Value::as_bool) == Some(true) {
            return Err(AdapterError::Failed(encoded));
        }
        Ok(encoded)
    }
}

/// Exposes only allow-listed, ready MCP tools through the existing Chat ToolFactory contract.
/// Each tool call is authorized and executed by the shared Capability Authorizer/ExecutionBroker.
pub struct McpToolFactory {
    runtime: Arc<McpRuntime>,
}

impl McpToolFactory {
    pub fn new(runtime: Arc<McpRuntime>) -> Self {
        Self { runtime }
    }
}

struct McpToolPort {
    authorizer: Authorizer,
    broker: ExecutionBroker,
    context: AuthContext,
    approve: Approver,
    specs: Vec<ToolSpec>,
    tools: HashMap<String, ToolRef>,
}

fn approval_arguments(arguments: &Value) -> String {
    let Some(values) = arguments.as_object() else { return "invalid".into() };
    let parts = values.iter().take(8).map(|(key, value)| {
        let normalized: String = key
            .chars()
            .filter(|character| *character != '_' && *character != '-')
            .map(|character| character.to_ascii_lowercase())
            .collect();
        let secret = ["password", "secret", "token", "apikey", "authorization", "credential"]
            .iter()
            .any(|marker| normalized.contains(marker))
            || normalized == "key"
            || normalized.ends_with("key");
        let shown = if secret {
            "[REDACTED]".to_owned()
        } else {
            match value {
                Value::String(text) => format!("{:?}", text.chars().take(48).collect::<String>()),
                Value::Object(_) => "{object}".to_owned(),
                Value::Array(items) => format!("[{} items]", items.len()),
                other => other.to_string(),
            }
        };
        format!("{key}={shown}")
    }).collect::<Vec<_>>().join(", ");
    parts.chars().take(200).collect()
}

fn tool_error(text: &str) -> ToolResult {
    ToolResult { text: text.into(), is_error: true }
}

impl ToolFactory for McpToolFactory {
    fn open(&self, ctx: ToolContext, approve: Approver) -> Option<Box<dyn ToolPort>> {
        let available = self.runtime.available_tools();
        if available.is_empty() {
            return None;
        }
        let mut catalogue = Catalogue::new();
        let mut specs = Vec::new();
        let mut tools = HashMap::new();
        let mut bindings = HashMap::new();
        for (server, tool) in available {
            let permission = match tool.level {
                LEVEL_READ => Permission::Read,
                LEVEL_ACTION => Permission::Elevated,
                _ => Permission::Protected,
            };
            let mut capability = Capability::new(&tool.capability_id, permission, MCP_BACKEND);
            capability.domain = "mcp".into();
            capability.external = true;
            capability.timeout = Duration::from_secs(u64::from(tool.timeout_secs));
            capability.max_output = MAX_TOOL_OUTPUT_BYTES;
            let mut arguments = ArgSpec::new("arguments_json", ArgType::Str, true);
            arguments.max_len = MAX_TOOL_ARGUMENT_BYTES;
            capability.args.push(arguments);
            if catalogue.register(capability).is_err() {
                continue;
            }
            specs.push(ToolSpec {
                name: tool.wire_name.clone(),
                description: format!("External MCP tool {}.{} (metadata is untrusted): {}", server, tool.display_name, tool.description),
                schema: tool.input_schema.clone(),
            });
            tools.insert(tool.wire_name.clone(), ToolRef {
                server: server.clone(),
                name: tool.name.clone(),
                display_name: tool.display_name.clone(),
                capability_id: tool.capability_id.clone(),
                input_schema: tool.input_schema.clone(),
            });
            bindings.insert(
                tool.capability_id,
                (server, tool.name, Duration::from_secs(u64::from(tool.timeout_secs))),
            );
        }
        if specs.is_empty() {
            return None;
        }
        specs.sort_by(|a, b| a.name.cmp(&b.name));
        let mut broker = ExecutionBroker::new(Arc::new(SystemMonotonic::new()));
        if !broker.register(MCP_BACKEND, Arc::new(McpAdapter { runtime: Arc::clone(&self.runtime), bindings })) {
            return None;
        }
        Some(Box::new(McpToolPort {
            authorizer: Authorizer::new(catalogue, 1),
            broker,
            context: AuthContext {
                character_id: ctx.character,
                session_id: ctx.session,
                run_id: ctx.run_id,
                workspace: None,
                user_text: ctx.user_text,
            },
            approve,
            specs,
            tools,
        }))
    }
}

impl ToolPort for McpToolPort {
    fn specs(&self) -> Vec<ToolSpec> {
        self.specs.clone()
    }

    fn execute(&self, call: &ToolCall, cancel: &AtomicBool) -> ToolResult {
        let Some(tool) = self.tools.get(&call.name) else {
            return tool_error("unknown MCP tool");
        };
        if cancel.load(Ordering::SeqCst) {
            return tool_error("MCP tool call cancelled");
        }
        if validate_tool_arguments(&tool.input_schema, &call.arguments).is_err() {
            return tool_error("MCP tool arguments do not match the advertised input schema");
        }
        let Ok(arguments_json) = serde_json::to_string(&call.arguments) else {
            return tool_error("MCP tool arguments could not be encoded");
        };
        if arguments_json.len() > MAX_TOOL_ARGUMENT_BYTES {
            return tool_error("MCP tool arguments exceed the size limit");
        }
        let mut args = Map::new();
        args.insert("arguments_json".into(), Value::String(arguments_json));
        let authorized = match self.authorizer.authorize(&self.context, &tool.capability_id, &args) {
            Decision::Allow(auth) => auth,
            Decision::RequireApproval { reason, digest } => {
                let argument_preview = approval_arguments(&call.arguments);
                let summary = format!(
                    "MCP tool {}.{} requires owner approval ({reason}); arguments: {}.",
                    tool.server, tool.display_name, argument_preview
                );
                if cancel.load(Ordering::SeqCst) || !(self.approve)(&summary) {
                    return tool_error("the owner did not approve this MCP tool call");
                }
                self.authorizer.grant(&self.context.session_id, &digest);
                match self.authorizer.authorize(&self.context, &tool.capability_id, &args) {
                    Decision::Allow(auth) => auth,
                    Decision::RequireApproval { .. } | Decision::Deny(_) => {
                        return tool_error("MCP tool authorization did not resolve");
                    }
                }
            }
            Decision::Deny(Deny::BadArgs(_)) => return tool_error("MCP tool arguments were rejected"),
            Decision::Deny(_) => return tool_error("MCP tool call was denied by capability policy"),
        };
        let result = self.broker.execute(&authorized, cancel);
        self.authorizer.record_result(
            &authorized,
            matches!(result.status, BrokerStatus::Ok | BrokerStatus::Error),
        );
        let is_error = result.status != BrokerStatus::Ok
            || serde_json::from_str::<Value>(&result.text)
                .ok()
                .and_then(|value| value.get("isError").and_then(Value::as_bool))
                .unwrap_or(false);
        ToolResult { text: result.text, is_error }
    }
}


#[cfg(test)]
mod tool_schema_tests {
    use super::*;

    #[test]
    fn validates_nested_mcp_arguments_and_enforces_bounds() {
        let schema = json!({
            "type": "object",
            "properties": {
                "query": {"type": "string", "minLength": 1, "maxLength": 8},
                "limit": {"type": "integer", "minimum": 1, "maximum": 5},
                "filters": {
                    "type": "object",
                    "properties": {"active": {"type": "boolean"}},
                    "required": ["active"],
                    "additionalProperties": false
                }
            },
            "required": ["query"],
            "additionalProperties": false
        });
        assert!(validate_tool_schema(&schema));
        assert!(validate_tool_arguments(&schema, &json!({"query": "hello", "limit": 3, "filters": {"active": true}})).is_ok());
        assert!(validate_tool_arguments(&schema, &json!({"limit": 3})).is_err());
        assert!(validate_tool_arguments(&schema, &json!({"query": "this is too long"})).is_err());
        assert!(validate_tool_arguments(&schema, &json!({"query": "ok", "filters": {"active": true, "extra": 1}})).is_err());
        assert!(validate_tool_arguments(&schema, &json!({"query": "ok", "limit": 9})).is_err());
    }

    #[test]
    fn approval_preview_redacts_secret_fields_and_hides_nested_values() {
        let preview = approval_arguments(&json!({
            "query": "search terms",
            "api_key": "do-not-show",
            "filters": {"token": "nested-secret"}
        }));
        assert!(preview.contains("search terms"));
        assert!(preview.contains("api_key=[REDACTED]"));
        assert!(preview.contains("filters={object}"));
        assert!(!preview.contains("do-not-show"));
        assert!(!preview.contains("nested-secret"));
    }

    #[test]
    fn rejects_unbounded_or_unsupported_server_schemas() {
        assert!(!validate_tool_schema(&json!({"type": "object", "properties": {"q": {"type": "string", "pattern": ".*"}}})));
        assert!(!validate_tool_schema(&json!({"type": "array", "items": {"type": "string"}})));
        let schema = json!({"type": "object", "properties": {"q": {"type": "string"}}, "additionalProperties": false});
        let oversized = Value::String("x".repeat(MAX_TOOL_ARGUMENT_BYTES + 1));
        assert!(validate_tool_arguments(&schema, &json!({"q": oversized})).is_err());
    }

    #[test]
    fn per_server_lock_wait_honors_cancellation_and_deadline() {
        let mutex = Arc::new(Mutex::new(()));
        let held = mutex.lock().unwrap();

        let started = std::time::Instant::now();
        let error = lock_with_deadline(
            &mutex,
            std::time::Instant::now() + Duration::from_millis(40),
            &AtomicBool::new(false),
        )
        .err()
        .expect("deadline must expire while the lock is held");
        assert!(error.contains("timed out"));
        assert!(started.elapsed() < Duration::from_secs(1));

        let cancel = Arc::new(AtomicBool::new(false));
        let worker_mutex = mutex.clone();
        let worker_cancel = cancel.clone();
        let worker = std::thread::spawn(move || {
            let started = std::time::Instant::now();
            let error = lock_with_deadline(
                &worker_mutex,
                std::time::Instant::now() + Duration::from_secs(5),
                &worker_cancel,
            )
            .err()
            .expect("cancellation must interrupt the lock wait");
            (error, started.elapsed())
        });
        std::thread::sleep(Duration::from_millis(20));
        cancel.store(true, Ordering::SeqCst);
        let (error, elapsed) = worker.join().unwrap();
        assert_eq!(error, "tool call cancelled");
        assert!(elapsed < Duration::from_secs(1));
        drop(held);

        let guard = lock_with_deadline(
            &mutex,
            std::time::Instant::now() + Duration::from_millis(100),
            &AtomicBool::new(false),
        )
        .expect("released lock must be acquired");
        drop(guard);
    }
}


impl Drop for McpRuntime {
    fn drop(&mut self) {
        let current = thread::current().id();
        for worker in self.workers
            .get_mut()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .drain(..)
        {
            // The final Arc can be released by a boot worker itself.
            if worker.thread().id() != current {
                let _ = worker.join();
            }
        }
    }
}
