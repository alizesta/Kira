//! Transport-neutral MCP client (JSON-RPC 2.0). Concrete process/stdio transport belongs to Host.
//! HTTP remains a separate, dependency-gated transport implementing the same `Transport` port.
//!
//! Security rules kept here:
//! * the child process gets ONLY the variables written in `kira_mcp.json` plus a short allow-list of system
//!   variables, never Kira's own environment (API keys); no shell is involved;
//! * every request the SERVER sends to us (sampling, roots, elicitation, ...) is refused with -32601, so a
//!   server can never reach a model or the disk through this client (`ping` is answered);
//! * a server's text is data: the caller treats results as untrusted;
//! * every wait is bounded: reads by `MAX_LINE`, tool lists by `MAX_TOOLS`/pagination limits, requests by a
//!   deadline, and a dead process wakes every waiter with a failure.

use serde_json::{json, Map, Value};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

pub const PROTOCOL: &str = "2025-03-26";
pub const MAX_LINE: usize = 4_000_000;
pub const MAX_TOOLS: usize = 200;
const MAX_PAGES: usize = 10;
const MAX_ERROR_CHARS: usize = 300;
const STDERR_KEEP: usize = 2000;
const SYSTEM_ENV: [&str; 20] = [
    "PATH", "PATHEXT", "SYSTEMROOT", "WINDIR", "COMSPEC", "TEMP", "TMP", "TMPDIR", "USERPROFILE", "HOME", "APPDATA", "LOCALAPPDATA",
    "PROGRAMDATA", "PROGRAMFILES", "PROGRAMFILES(X86)", "PROGRAMW6432", "SYSTEMDRIVE", "LANG", "LC_ALL", "USERNAME",
];

/// A failure with a message that is safe to show.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct McpError(pub String);

impl std::fmt::Display for McpError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for McpError {}

fn fail<T>(m: impl Into<String>) -> Result<T, McpError> {
    Err(McpError(m.into()))
}

fn short(s: &str) -> String {
    s.chars().take(MAX_ERROR_CHARS).collect()
}

/// One MCP connection. Implementations must bound every wait by the given timeout.
pub trait Transport {
    fn request(&mut self, method: &str, params: Value, timeout: Duration) -> Result<Value, McpError>;
    /// A cancellable request. Transports should interrupt the wait and notify the server when possible.
    fn request_cancellable(
        &mut self,
        method: &str,
        params: Value,
        timeout: Duration,
        cancel: &AtomicBool,
    ) -> Result<Value, McpError> {
        if cancel.load(Ordering::SeqCst) {
            return fail("request cancelled");
        }
        self.request(method, params, timeout)
    }
    /// A notification. A failure matters only when `required`.
    fn notify(&mut self, method: &str, params: Value, required: bool) -> Result<(), McpError>;
    fn alive(&mut self) -> bool;
    fn stderr_tail(&self) -> String {
        String::new()
    }
    fn close(&mut self) {}
}

/// Protocol logic over any transport: handshake, paginated tool list, tool calls — all validated.
pub struct McpClient<T: Transport> {
    pub transport: T,
    pub server_info: Option<Map<String, Value>>,
    initialized: bool,
}

impl<T: Transport> McpClient<T> {
    pub fn new(transport: T) -> Self {
        Self { transport, server_info: None, initialized: false }
    }

    pub fn initialized(&self) -> bool {
        self.initialized
    }

    pub fn initialize(&mut self, timeout: Duration) -> Result<(), McpError> {
        let result = self.transport.request(
            "initialize",
            json!({"protocolVersion": PROTOCOL, "capabilities": {}, "clientInfo": {"name": "kira", "version": "1"}}),
            timeout,
        )?;
        let Value::Object(result) = result else {
            return fail("initialize returned a malformed result");
        };
        if result.get("protocolVersion").and_then(Value::as_str) != Some(PROTOCOL) {
            return fail("server selected an unsupported MCP protocol version");
        }
        let (Some(Value::Object(_)), Some(Value::Object(info))) = (result.get("capabilities"), result.get("serverInfo")) else {
            return fail("initialize returned malformed capabilities or serverInfo");
        };
        self.server_info = Some(info.clone());
        self.initialized = true;
        self.transport.notify("notifications/initialized", json!({}), true)
    }

    pub fn list_tools(&mut self, timeout: Duration) -> Result<Vec<Map<String, Value>>, McpError> {
        let mut tools: Vec<Map<String, Value>> = Vec::new();
        let mut cursor: Option<String> = None;
        let mut seen: Vec<String> = Vec::new();
        for page_no in 0..MAX_PAGES {
            let params = cursor.as_ref().map_or_else(|| json!({}), |c| json!({"cursor": c}));
            let result = self.transport.request("tools/list", params, timeout)?;
            let Some(page) = result.get("tools").and_then(Value::as_array) else {
                return fail("tools/list returned a malformed tools collection");
            };
            for item in page {
                match item.as_object() {
                    Some(o) if o.get("name").and_then(Value::as_str).is_some_and(|n| !n.trim().is_empty()) => tools.push(o.clone()),
                    _ => return fail("tools/list returned a malformed tool definition"),
                }
            }
            let next = match result.get("nextCursor") {
                None | Some(Value::Null) => None,
                Some(Value::String(s)) if !s.trim().is_empty() => Some(s.clone()),
                Some(_) => return fail("tools/list returned an invalid pagination cursor"),
            };
            let Some(next) = next else {
                break;
            };
            if tools.len() >= MAX_TOOLS {
                break;
            }
            if seen.contains(&next) {
                return fail("tools/list repeated a pagination cursor");
            }
            seen.push(next.clone());
            cursor = Some(next);
            if page_no + 1 == MAX_PAGES {
                return fail("tools/list exceeded the pagination limit");
            }
        }
        tools.truncate(MAX_TOOLS);
        Ok(tools)
    }

    pub fn call_tool(&mut self, name: &str, arguments: Value, timeout: Duration) -> Result<Map<String, Value>, McpError> {
        self.call_tool_cancellable(name, arguments, timeout, &AtomicBool::new(false))
    }

    pub fn call_tool_cancellable(
        &mut self,
        name: &str,
        arguments: Value,
        timeout: Duration,
        cancel: &AtomicBool,
    ) -> Result<Map<String, Value>, McpError> {
        let arguments = if arguments.is_null() { json!({}) } else { arguments };
        let result = self.transport.request_cancellable(
            "tools/call",
            json!({"name": name, "arguments": arguments}),
            timeout,
            cancel,
        )?;
        let Value::Object(result) = result else {
            return fail("tools/call returned a malformed result");
        };
        match result.get("content") {
            None => {}
            Some(Value::Array(items)) if items.iter().all(Value::is_object) => {}
            Some(_) => return fail("tools/call returned malformed content"),
        }
        Ok(result)
    }

    pub fn close(&mut self) {
        self.transport.close();
    }
}

