//! Minimal MCP client (JSON-RPC 2.0) with a stdio transport (KRP-024). Ports `kira/mcp/client.py`
//! (protocol rules and `StdioClient`). The HTTP transport needs an HTTP client dependency and is a
//! separate, dependency-gated step; it plugs into the same `Transport` trait.
//!
//! Security rules kept here:
//! * the child process gets ONLY the variables written in `kira_mcp.json` plus a short allow-list of system
//!   variables, never Kira's own environment (API keys); no shell is involved;
//! * every request the SERVER sends to us (sampling, roots, elicitation, ...) is refused with -32601, so a
//!   server can never reach a model or the disk through this client (`ping` is answered);
//! * a server's text is data: the caller treats results as untrusted;
//! * every wait is bounded: reads by `MAX_LINE`, tool lists by `MAX_TOOLS`/pagination limits, requests by a
//!   deadline, and a dead process wakes every waiter with a failure.

use crate::mcp_config::ServerConfig;
use serde_json::{json, Map, Value};
use std::collections::HashMap;
use std::io::{BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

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

// ---------------------------------------------------------------- stdio transport

/// The environment a server process may see: the system allow-list plus exactly what the user configured.
pub fn child_env(config_env: &std::collections::BTreeMap<String, String>, lookup: impl Fn(&str) -> Option<String>) -> Vec<(String, String)> {
    let mut env: Vec<(String, String)> = SYSTEM_ENV.iter().filter_map(|k| lookup(k).map(|v| ((*k).to_owned(), v))).collect();
    for (k, v) in config_env {
        env.retain(|(have, _)| have != k);
        env.push((k.clone(), v.clone()));
    }
    env
}

/// Find an executable without a shell: a command with a path separator is used as is; a bare name is
/// searched in `path_env` (with `PATHEXT` extensions on Windows).
pub fn resolve_command(command: &str, path_env: &str, pathext: &str) -> PathBuf {
    if command.contains('/') || command.contains('\\') {
        return PathBuf::from(command);
    }
    let sep = if cfg!(windows) { ';' } else { ':' };
    let exts: Vec<&str> = if cfg!(windows) {
        std::iter::once("").chain(pathext.split(';').filter(|e| !e.is_empty())).collect()
    } else {
        vec![""]
    };
    for dir in path_env.split(sep).filter(|d| !d.is_empty()) {
        for ext in &exts {
            let candidate = Path::new(dir).join(format!("{command}{ext}"));
            if candidate.is_file() {
                return candidate;
            }
        }
    }
    PathBuf::from(command)
}

type Pending = Arc<Mutex<HashMap<u64, Sender<Result<Value, String>>>>>;
type Stdin = Arc<Mutex<Option<ChildStdin>>>;

fn send(stdin: &Stdin, msg: &Value) -> Result<(), McpError> {
    let mut line = serde_json::to_string(msg).map_err(|_| McpError("could not encode the request".into()))?;
    line.push('\n');
    let mut guard = stdin.lock().unwrap_or_else(|p| p.into_inner());
    let pipe = guard.as_mut().ok_or_else(|| McpError("server process is not reachable".into()))?;
    pipe.write_all(line.as_bytes()).and_then(|()| pipe.flush()).map_err(|_| McpError("server process is not reachable".into()))
}

/// Read one line of at most `MAX_LINE` bytes. An oversized line is drained and reported as `Ok(None)` (ignored).
fn read_line(reader: &mut impl BufRead, buf: &mut Vec<u8>) -> std::io::Result<Option<Option<()>>> {
    buf.clear();
    let n = reader.by_ref().take(MAX_LINE as u64 + 1).read_until(b'\n', buf)?;
    if n == 0 {
        return Ok(None); // EOF
    }
    if buf.len() > MAX_LINE && buf.last() != Some(&b'\n') {
        let mut sink = Vec::new();
        loop {
            sink.clear();
            let m = reader.by_ref().take(64 * 1024).read_until(b'\n', &mut sink)?;
            if m == 0 || sink.last() == Some(&b'\n') {
                break;
            }
        }
        return Ok(Some(None));
    }
    Ok(Some(Some(())))
}

fn on_message(msg: &Map<String, Value>, pending: &Pending, stdin: &Stdin) {
    let id = msg.get("id");
    let slot = || id.and_then(Value::as_u64).and_then(|n| pending.lock().unwrap_or_else(|p| p.into_inner()).get(&n).cloned());
    if msg.get("jsonrpc").and_then(Value::as_str) != Some("2.0") {
        if let Some(tx) = slot() {
            let _ = tx.send(Err("invalid JSON-RPC version".into()));
        }
        return;
    }
    if let Some(method) = msg.get("method").and_then(Value::as_str) {
        // a request or notification FROM the server
        if let Some(id) = id {
            let reply = if method == "ping" {
                json!({"jsonrpc": "2.0", "id": id, "result": {}})
            } else {
                json!({"jsonrpc": "2.0", "id": id, "error": {"code": -32601, "message": "not supported by this client"}})
            };
            let _ = send(stdin, &reply);
        }
        return;
    }
    let Some(tx) = slot() else {
        return;
    };
    let outcome = match (msg.get("error"), msg.get("result")) {
        (Some(_), Some(_)) | (None, None) => Err("malformed JSON-RPC response".to_owned()),
        (Some(Value::Object(e)), None) => Err(short(e.get("message").and_then(Value::as_str).unwrap_or("error"))),
        (Some(other), None) => Err(short(&other.to_string())),
        (None, Some(result)) => Ok(result.clone()),
    };
    let _ = tx.send(outcome);
}

pub struct StdioTransport {
    child: Option<Child>,
    stdin: Stdin,
    pending: Pending,
    next_id: u64,
    stderr: Arc<Mutex<String>>,
    ended: Arc<AtomicBool>,
    name: String,
    readers: Vec<thread::JoinHandle<()>>,
}

impl StdioTransport {
    /// Spawn the configured server. `lookup` reads the host environment (injectable for tests).
    pub fn spawn(cfg: &ServerConfig, lookup: impl Fn(&str) -> Option<String>) -> Result<Self, McpError> {
        if cfg.command.is_empty() {
            return fail("this server is not a stdio server");
        }
        let env = child_env(&cfg.env, &lookup);
        let path = env.iter().find(|(k, _)| k == "PATH").map(|(_, v)| v.as_str()).unwrap_or("");
        let pathext = env.iter().find(|(k, _)| k == "PATHEXT").map(|(_, v)| v.as_str()).unwrap_or("");
        let exe = resolve_command(&cfg.command, path, pathext);
        let mut cmd = Command::new(&exe);
        cmd.args(&cfg.args).env_clear().envs(env.iter().map(|(k, v)| (k, v))).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped());
        if !cfg.cwd.is_empty() {
            if !Path::new(&cfg.cwd).is_dir() {
                return fail("cwd does not exist");
            }
            cmd.current_dir(&cfg.cwd);
        }
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
        }
        let mut child = cmd.spawn().map_err(|e| McpError(format!("cannot start '{}': {}", cfg.command, short(&e.kind().to_string()))))?;
        let stdin: Stdin = Arc::new(Mutex::new(child.stdin.take()));
        let pending: Pending = Arc::new(Mutex::new(HashMap::new()));
        let stderr = Arc::new(Mutex::new(String::new()));
        let ended = Arc::new(AtomicBool::new(false));
        let mut readers = Vec::new();
        if let Some(out) = child.stdout.take() {
            let (pending, stdin, ended) = (Arc::clone(&pending), Arc::clone(&stdin), Arc::clone(&ended));
            let spawned = thread::Builder::new()
                .name(format!("mcp-out-{}", cfg.name))
                .spawn(move || {
                    let mut reader = BufReader::new(out);
                    let mut buf = Vec::new();
                    while let Ok(Some(line)) = read_line(&mut reader, &mut buf) {
                        if line.is_none() {
                            continue; // oversized line: ignored
                        }
                        let text = String::from_utf8_lossy(&buf);
                        // a server may log on stdout: anything that is not a JSON object is ignored
                        if let Ok(Value::Object(msg)) = serde_json::from_str::<Value>(text.trim()) {
                            on_message(&msg, &pending, &stdin);
                        }
                    }
                    // the process ended: new requests fail at once, current waiters are woken with a failure
                    ended.store(true, Ordering::SeqCst);
                    for tx in pending.lock().unwrap_or_else(|p| p.into_inner()).values() {
                        let _ = tx.send(Err("server process ended".into()));
                    }
                });
            match spawned {
                Ok(reader) => readers.push(reader),
                Err(_) => {
                    let _ = child.kill();
                    let _ = child.wait();
                    return fail("cannot start the stdout reader thread");
                }
            }
        }
        if let Some(err) = child.stderr.take() {
            let keep = Arc::clone(&stderr);
            let spawned = thread::Builder::new().name(format!("mcp-err-{}", cfg.name)).spawn(move || {
                let mut reader = BufReader::new(err);
                let mut buf = Vec::new();
                while reader.by_ref().take(64 * 1024).read_until(b'\n', &mut buf).map(|n| n > 0).unwrap_or(false) {
                    let mut s = keep.lock().unwrap_or_else(|p| p.into_inner());
                    s.push_str(&String::from_utf8_lossy(&buf));
                    if s.len() > STDERR_KEEP {
                        let cut = s.len() - STDERR_KEEP;
                        let cut = (cut..s.len()).find(|i| s.is_char_boundary(*i)).unwrap_or(s.len());
                        s.drain(..cut);
                    }
                    buf.clear();
                }
            });
            match spawned {
                Ok(reader) => readers.push(reader),
                Err(_) => {
                    let _ = child.kill();
                    let _ = child.wait();
                    for reader in readers.drain(..) {
                        let _ = reader.join();
                    }
                    return fail("cannot start the stderr reader thread");
                }
            }
        }
        Ok(Self { child: Some(child), stdin, pending, next_id: 0, stderr, ended, name: cfg.name.clone(), readers })
    }

    fn request_inner(
        &mut self,
        method: &str,
        params: Value,
        timeout: Duration,
        cancel: Option<&AtomicBool>,
    ) -> Result<Value, McpError> {
        self.next_id += 1;
        let id = self.next_id;
        let (tx, rx): (Sender<_>, Receiver<_>) = mpsc::channel();
        self.pending.lock().unwrap_or_else(|p| p.into_inner()).insert(id, tx);
        let outcome = (|| {
            if self.ended.load(Ordering::SeqCst) {
                return fail("server process ended");
            }
            send(&self.stdin, &json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params}))?;
            let deadline = Instant::now() + timeout;
            loop {
                if cancel.is_some_and(|flag| flag.load(Ordering::SeqCst)) {
                    let _ = send(&self.stdin, &json!({"jsonrpc": "2.0", "method": "notifications/cancelled", "params": {"requestId": id, "reason": "cancelled"}}));
                    return fail("request cancelled");
                }
                let remaining = deadline.saturating_duration_since(Instant::now());
                if remaining.is_zero() {
                    let _ = send(&self.stdin, &json!({"jsonrpc": "2.0", "method": "notifications/cancelled", "params": {"requestId": id, "reason": "timeout"}}));
                    return fail(format!("no answer within {} s", timeout.as_secs()));
                }
                match rx.recv_timeout(remaining.min(Duration::from_millis(50))) {
                    Ok(Ok(result)) => return Ok(result),
                    Ok(Err(message)) => return fail(message),
                    Err(RecvTimeoutError::Timeout) => continue,
                    Err(RecvTimeoutError::Disconnected) => return fail("server process ended"),
                }
            }
        })();
        self.pending.lock().unwrap_or_else(|p| p.into_inner()).remove(&id);
        outcome
    }

    pub fn server_name(&self) -> &str {
        &self.name
    }
}

impl Transport for StdioTransport {
    fn request(&mut self, method: &str, params: Value, timeout: Duration) -> Result<Value, McpError> {
        self.request_inner(method, params, timeout, None)
    }

    fn request_cancellable(
        &mut self,
        method: &str,
        params: Value,
        timeout: Duration,
        cancel: &AtomicBool,
    ) -> Result<Value, McpError> {
        self.request_inner(method, params, timeout, Some(cancel))
    }

    fn notify(&mut self, method: &str, params: Value, required: bool) -> Result<(), McpError> {
        match send(&self.stdin, &json!({"jsonrpc": "2.0", "method": method, "params": params})) {
            Err(e) if required => Err(e),
            _ => Ok(()),
        }
    }

    fn alive(&mut self) -> bool {
        self.child.as_mut().is_some_and(|c| matches!(c.try_wait(), Ok(None)))
    }

    fn stderr_tail(&self) -> String {
        let s = self.stderr.lock().unwrap_or_else(|p| p.into_inner());
        let start = s.len().saturating_sub(600);
        let start = (start..s.len()).find(|i| s.is_char_boundary(*i)).unwrap_or(s.len());
        s[start..].to_owned()
    }

    fn close(&mut self) {
        self.stdin.lock().unwrap_or_else(|p| p.into_inner()).take(); // EOF on stdin asks the server to stop
        if let Some(mut child) = self.child.take() {
            let deadline = Instant::now() + Duration::from_secs(3);
            let mut exited = false;
            while Instant::now() < deadline {
                match child.try_wait() {
                    Ok(Some(_)) => {
                        exited = true;
                        break;
                    }
                    Ok(None) => thread::sleep(Duration::from_millis(20)),
                    Err(_) => {
                        let _ = child.kill();
                        let _ = child.wait();
                        exited = true;
                        break;
                    }
                }
            }
            if !exited {
                let _ = child.kill();
                let _ = child.wait();
            }
        }
        // Reader workers are owned by the transport and joined after the child closes its pipes.
        for reader in self.readers.drain(..) {
            let _ = reader.join();
        }
    }
}

impl Drop for StdioTransport {
    fn drop(&mut self) {
        self.close();
    }
}


#[cfg(test)]
mod child_process_environment_tests {
    use super::child_env;
    use std::collections::BTreeMap;

    #[test]
    fn child_environment_excludes_host_secrets_and_uses_explicit_server_values() {
        let config = BTreeMap::from([
            ("OPENAI_API_KEY".to_owned(), "server-scoped-key".to_owned()),
            ("CUSTOM_MCP_TOKEN".to_owned(), "explicit-token".to_owned()),
        ]);
        let environment = child_env(&config, |key| match key {
            "PATH" => Some("C:/Windows/System32".to_owned()),
            "GEMINI_API_KEY" => Some("host-secret".to_owned()),
            "OPENAI_API_KEY" => Some("host-openai-secret".to_owned()),
            _ => None,
        });
        let value = |key: &str| environment.iter().find(|(name, _)| name.as_str() == key).map(|(_, value)| value.as_str());
        assert_eq!(value("PATH"), Some("C:/Windows/System32"));
        assert_eq!(value("OPENAI_API_KEY"), Some("server-scoped-key"));
        assert_eq!(value("CUSTOM_MCP_TOKEN"), Some("explicit-token"));
        assert_eq!(value("GEMINI_API_KEY"), None);
    }
}
