//! Host-owned MCP stdio process adapter. Application owns only the JSON-RPC Transport port.
use kira_app::mcp_client::{McpError, Transport, MAX_LINE};
use kira_app::mcp_config::ServerConfig;
use serde_json::{json, Map, Value};
use std::collections::HashMap;
use std::io::{BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

const SYSTEM_ENV: [&str; 20] = [
    "PATH",
    "PATHEXT",
    "SYSTEMROOT",
    "WINDIR",
    "COMSPEC",
    "TEMP",
    "TMP",
    "TMPDIR",
    "USERPROFILE",
    "HOME",
    "APPDATA",
    "LOCALAPPDATA",
    "PROGRAMDATA",
    "PROGRAMFILES",
    "PROGRAMFILES(X86)",
    "PROGRAMW6432",
    "SYSTEMDRIVE",
    "LANG",
    "LC_ALL",
    "USERNAME",
];
const MAX_ERROR_CHARS: usize = 300;
const STDERR_KEEP: usize = 2000;
const READER_GRACE: Duration = Duration::from_secs(2);
#[cfg(windows)]
const TREE_KILL_GRACE: Duration = Duration::from_secs(2);

fn fail<T>(message: impl Into<String>) -> Result<T, McpError> {
    Err(McpError(message.into()))
}

fn short(value: &str) -> String {
    value.chars().take(MAX_ERROR_CHARS).collect()
}

// ---------------------------------------------------------------- stdio transport

/// The child receives the system allow-list and explicitly mapped values resolved from
/// the host environment. Config files contain variable names, never secret values.
pub fn child_env(
    config_env: &std::collections::BTreeMap<String, String>,
    lookup: impl Fn(&str) -> Option<String>,
) -> Result<Vec<(String, String)>, McpError> {
    let mut env: Vec<(String, String)> = SYSTEM_ENV
        .iter()
        .filter_map(|key| lookup(key).map(|value| ((*key).to_owned(), value)))
        .collect();
    for (key, source_name) in config_env {
        let value = lookup(source_name).ok_or_else(|| {
            McpError(format!(
                "required environment variable '{source_name}' is not set"
            ))
        })?;
        env.retain(|(have, _)| have != key);
        env.push((key.clone(), value));
    }
    Ok(env)
}

/// Find an executable without a shell: a command with a path separator is used as is; a bare name is
/// searched in `path_env` (with `PATHEXT` extensions on Windows).
pub fn resolve_command(command: &str, path_env: &str, pathext: &str) -> PathBuf {
    if command.contains('/') || command.contains('\\') {
        return PathBuf::from(command);
    }
    let sep = if cfg!(windows) { ';' } else { ':' };
    let exts: Vec<&str> = if cfg!(windows) {
        std::iter::once("")
            .chain(pathext.split(';').filter(|e| !e.is_empty()))
            .collect()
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
    let mut line =
        serde_json::to_string(msg).map_err(|_| McpError("could not encode the request".into()))?;
    line.push('\n');
    let mut guard = stdin.lock().unwrap_or_else(|p| p.into_inner());
    let pipe = guard
        .as_mut()
        .ok_or_else(|| McpError("server process is not reachable".into()))?;
    pipe.write_all(line.as_bytes())
        .and_then(|()| pipe.flush())
        .map_err(|_| McpError("server process is not reachable".into()))
}

/// Read one line of at most `MAX_LINE` bytes. An oversized line is drained and reported as `Ok(None)` (ignored).
fn read_line(reader: &mut impl BufRead, buf: &mut Vec<u8>) -> std::io::Result<Option<Option<()>>> {
    buf.clear();
    let n = reader
        .by_ref()
        .take(MAX_LINE as u64 + 1)
        .read_until(b'\n', buf)?;
    if n == 0 {
        return Ok(None); // EOF
    }
    if buf.len() > MAX_LINE && buf.last() != Some(&b'\n') {
        let mut sink = Vec::new();
        loop {
            sink.clear();
            let m = reader
                .by_ref()
                .take(64 * 1024)
                .read_until(b'\n', &mut sink)?;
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
    let slot = || {
        id.and_then(Value::as_u64).and_then(|n| {
            pending
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .get(&n)
                .cloned()
        })
    };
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
        (Some(Value::Object(e)), None) => Err(short(
            e.get("message").and_then(Value::as_str).unwrap_or("error"),
        )),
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
    detached_readers: usize,
}

impl StdioTransport {
    /// Spawn the configured server. `lookup` reads the host environment (injectable for tests).
    pub fn spawn(
        cfg: &ServerConfig,
        lookup: impl Fn(&str) -> Option<String>,
    ) -> Result<Self, McpError> {
        if cfg.command.is_empty() {
            return fail("this server is not a stdio server");
        }
        let env = child_env(&cfg.env, &lookup)?;
        let path = env
            .iter()
            .find(|(k, _)| k == "PATH")
            .map(|(_, v)| v.as_str())
            .unwrap_or("");
        let pathext = env
            .iter()
            .find(|(k, _)| k == "PATHEXT")
            .map(|(_, v)| v.as_str())
            .unwrap_or("");
        let exe = resolve_command(&cfg.command, path, pathext);
        let mut cmd = Command::new(&exe);
        cmd.args(&cfg.args)
            .env_clear()
            .envs(env.iter().map(|(k, v)| (k, v)))
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        if !cfg.cwd.is_empty() {
            if !Path::new(&cfg.cwd).is_dir() {
                return fail("cwd does not exist");
            }
            cmd.current_dir(&cfg.cwd);
        }
        #[cfg(unix)]
        {
            use std::os::unix::process::CommandExt;
            cmd.process_group(0); // descendants share a group that close() can terminate
        }
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
        }
        let mut child = cmd.spawn().map_err(|e| {
            McpError(format!(
                "cannot start '{}': {}",
                cfg.command,
                short(&e.kind().to_string())
            ))
        })?;
        let stdin: Stdin = Arc::new(Mutex::new(child.stdin.take()));
        let pending: Pending = Arc::new(Mutex::new(HashMap::new()));
        let stderr = Arc::new(Mutex::new(String::new()));
        let ended = Arc::new(AtomicBool::new(false));
        let mut readers = Vec::new();
        if let Some(out) = child.stdout.take() {
            let (pending, stdin, ended) =
                (Arc::clone(&pending), Arc::clone(&stdin), Arc::clone(&ended));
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
                    kill_tree(&mut child);
                    return fail("cannot start the stdout reader thread");
                }
            }
        }
        if let Some(err) = child.stderr.take() {
            let keep = Arc::clone(&stderr);
            let spawned = thread::Builder::new()
                .name(format!("mcp-err-{}", cfg.name))
                .spawn(move || {
                    let mut reader = BufReader::new(err);
                    let mut buf = Vec::new();
                    while reader
                        .by_ref()
                        .take(64 * 1024)
                        .read_until(b'\n', &mut buf)
                        .map(|n| n > 0)
                        .unwrap_or(false)
                    {
                        let mut s = keep.lock().unwrap_or_else(|p| p.into_inner());
                        s.push_str(&String::from_utf8_lossy(&buf));
                        if s.len() > STDERR_KEEP {
                            let cut = s.len() - STDERR_KEEP;
                            let cut = (cut..s.len())
                                .find(|i| s.is_char_boundary(*i))
                                .unwrap_or(s.len());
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
        Ok(Self {
            child: Some(child),
            stdin,
            pending,
            next_id: 0,
            stderr,
            ended,
            name: cfg.name.clone(),
            readers,
            detached_readers: 0,
        })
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
        self.pending
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .insert(id, tx);
        let outcome = (|| {
            if self.ended.load(Ordering::SeqCst) {
                return fail("server process ended");
            }
            send(
                &self.stdin,
                &json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params}),
            )?;
            let deadline = Instant::now() + timeout;
            loop {
                if cancel.is_some_and(|flag| flag.load(Ordering::SeqCst)) {
                    let _ = send(
                        &self.stdin,
                        &json!({"jsonrpc": "2.0", "method": "notifications/cancelled", "params": {"requestId": id, "reason": "cancelled"}}),
                    );
                    return fail("request cancelled");
                }
                let remaining = deadline.saturating_duration_since(Instant::now());
                if remaining.is_zero() {
                    let _ = send(
                        &self.stdin,
                        &json!({"jsonrpc": "2.0", "method": "notifications/cancelled", "params": {"requestId": id, "reason": "timeout"}}),
                    );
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
        self.pending
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .remove(&id);
        outcome
    }

    pub fn server_name(&self) -> &str {
        &self.name
    }
}

impl Transport for StdioTransport {
    fn request(
        &mut self,
        method: &str,
        params: Value,
        timeout: Duration,
    ) -> Result<Value, McpError> {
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
        match send(
            &self.stdin,
            &json!({"jsonrpc": "2.0", "method": method, "params": params}),
        ) {
            Err(e) if required => Err(e),
            _ => Ok(()),
        }
    }

    fn alive(&mut self) -> bool {
        self.child
            .as_mut()
            .is_some_and(|c| matches!(c.try_wait(), Ok(None)))
    }

    fn stderr_tail(&self) -> String {
        let s = self.stderr.lock().unwrap_or_else(|p| p.into_inner());
        let start = s.len().saturating_sub(600);
        let start = (start..s.len())
            .find(|i| s.is_char_boundary(*i))
            .unwrap_or(s.len());
        s[start..].to_owned()
    }

    fn close(&mut self) {
        self.stdin.lock().unwrap_or_else(|p| p.into_inner()).take(); // EOF asks the server to stop.
        if let Some(mut child) = self.child.take() {
            let deadline = Instant::now() + Duration::from_secs(3);
            while Instant::now() < deadline {
                match child.try_wait() {
                    Ok(Some(_)) => break,
                    Ok(None) => thread::sleep(Duration::from_millis(20)),
                    Err(_) => break,
                }
            }
            // The direct child may exit while descendants keep inherited pipes open. Always
            // terminate its process tree, then reap the direct child as a fallback.
            kill_tree(&mut child);
        }

        // A surviving descendant must never make Host shutdown wait forever on an inherited pipe.
        let deadline = Instant::now() + READER_GRACE;
        for reader in self.readers.drain(..) {
            while !reader.is_finished() && Instant::now() < deadline {
                thread::sleep(Duration::from_millis(5));
            }
            if reader.is_finished() {
                let _ = reader.join();
            } else {
                self.detached_readers = self.detached_readers.saturating_add(1);
            }
        }
    }
}

/// Terminates the configured server and any descendants while keeping shutdown bounded.
///
/// Unix children are isolated in a process group at spawn; Windows uses taskkill's tree mode.
/// Reader joins are separately bounded so inherited pipe handles cannot hang Host shutdown.
fn kill_tree(child: &mut Child) {
    #[cfg(unix)]
    {
        // SAFETY: spawn() places this child in a new process group with the same id as the child.
        unsafe {
            libc::killpg(child.id() as i32, libc::SIGKILL);
        }
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        if let Ok(mut killer) = Command::new("taskkill")
            .args(["/T", "/F", "/PID", &child.id().to_string()])
            .creation_flags(0x0800_0000)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
        {
            let deadline = Instant::now() + TREE_KILL_GRACE;
            loop {
                match killer.try_wait() {
                    Ok(Some(_)) => break,
                    Ok(None) if Instant::now() < deadline => {
                        thread::sleep(Duration::from_millis(10));
                    }
                    _ => {
                        let _ = killer.kill();
                        let _ = killer.wait();
                        break;
                    }
                }
            }
        }
    }
    let _ = child.kill();
    let _ = child.wait();
}

impl Drop for StdioTransport {
    fn drop(&mut self) {
        self.close();
    }
}

#[cfg(test)]
mod tests {
    use super::{child_env, StdioTransport, Transport};
    use kira_app::mcp_config::ServerConfig;
    use std::collections::BTreeMap;
    use std::thread;
    use std::time::{Duration, Instant};

    fn server_config(command: &str, args: Vec<String>) -> ServerConfig {
        ServerConfig {
            name: "process-tree-test".to_owned(),
            command: command.to_owned(),
            url: String::new(),
            args,
            env: BTreeMap::new(),
            cwd: String::new(),
            headers_env: BTreeMap::new(),
            allow: Vec::new(),
            deny: Vec::new(),
            levels: BTreeMap::new(),
            default_level: 1,
            timeout_secs: 5,
            max_tools: 10,
            keywords: Vec::new(),
        }
    }

    fn start(command: &str, args: Vec<String>) -> StdioTransport {
        let cfg = server_config(command, args);
        StdioTransport::spawn(&cfg, |key| std::env::var(key).ok()).expect("spawn MCP child")
    }

    #[test]
    fn child_environment_resolves_only_explicit_variable_references() {
        let config = BTreeMap::from([
            (
                "OPENAI_API_KEY".to_owned(),
                "KIRA_MCP_OPENAI_KEY".to_owned(),
            ),
            (
                "CUSTOM_MCP_TOKEN".to_owned(),
                "KIRA_MCP_CUSTOM_TOKEN".to_owned(),
            ),
        ]);
        let environment = child_env(&config, |key| match key {
            "PATH" => Some("C:/Windows/System32".to_owned()),
            "GEMINI_API_KEY" => Some("host-secret".to_owned()),
            "OPENAI_API_KEY" => Some("host-openai-secret".to_owned()),
            "KIRA_MCP_OPENAI_KEY" => Some("server-scoped-key".to_owned()),
            "KIRA_MCP_CUSTOM_TOKEN" => Some("explicit-token".to_owned()),
            _ => None,
        })
        .unwrap();
        let value = |key: &str| {
            environment
                .iter()
                .find(|(name, _)| name.as_str() == key)
                .map(|(_, value)| value.as_str())
        };
        assert_eq!(value("PATH"), Some("C:/Windows/System32"));
        assert_eq!(value("OPENAI_API_KEY"), Some("server-scoped-key"));
        assert_eq!(value("CUSTOM_MCP_TOKEN"), Some("explicit-token"));
        assert_eq!(value("GEMINI_API_KEY"), None);
    }

    #[test]
    fn child_environment_fails_closed_when_a_configured_secret_reference_is_missing() {
        let config = BTreeMap::from([("API_KEY".to_owned(), "KIRA_MCP_MISSING_KEY".to_owned())]);
        assert!(child_env(&config, |_| None).is_err());
    }

    #[cfg(unix)]
    #[test]
    fn close_kills_a_grandchild_holding_inherited_pipes_and_joins_readers() {
        let dir = std::env::temp_dir().join(format!("kira-mcp-gc-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("create test directory");
        let pidfile = dir.join("gc.pid");
        let script = format!(
            "sleep 300 & echo $! > '{}'; read line; sleep 300",
            pidfile.display()
        );
        let mut transport = start("sh", vec!["-c".to_owned(), script]);
        let deadline = Instant::now() + Duration::from_secs(5);
        let pid = loop {
            if let Ok(value) = std::fs::read_to_string(&pidfile) {
                if let Ok(pid) = value.trim().parse::<i32>() {
                    break pid;
                }
            }
            assert!(Instant::now() < deadline, "grandchild did not start");
            thread::sleep(Duration::from_millis(10));
        };

        let started = Instant::now();
        transport.close();
        assert!(
            started.elapsed() < Duration::from_secs(5),
            "tree shutdown was unbounded"
        );
        assert_eq!(
            transport.detached_readers, 0,
            "readers should reach EOF after tree termination"
        );

        let mut gone = false;
        for _ in 0..100 {
            // SAFETY: signal 0 only probes process existence.
            if unsafe { libc::kill(pid, 0) } != 0 {
                gone = true;
                break;
            }
            thread::sleep(Duration::from_millis(20));
        }
        let _ = std::fs::remove_dir_all(&dir);
        assert!(
            gone,
            "the grandchild must be terminated with the process group"
        );
    }

    #[cfg(windows)]
    #[test]
    fn close_kills_a_grandchild_holding_inherited_pipes_and_joins_readers() {
        use std::os::windows::process::CommandExt;
        use std::process::Command;

        fn process_exists(pid: u32) -> bool {
            let filter = format!("PID eq {pid}");
            Command::new("tasklist")
                .args(["/FI", &filter, "/FO", "CSV", "/NH"])
                .creation_flags(0x0800_0000)
                .output()
                .map(|output| {
                    String::from_utf8_lossy(&output.stdout).contains(&format!(",\"{pid}\","))
                })
                .unwrap_or(true)
        }

        let dir = std::env::temp_dir().join(format!("kira-mcp-win-gc-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("create test directory");
        let script = dir.join("child.cmd");
        std::fs::write(
            &script,
            "@echo off\r\nstart \"\" /B \"%SystemRoot%\\System32\\ping.exe\" -t 127.0.0.1\r\n%SystemRoot%\\System32\\ping.exe -n 300 127.0.0.1 >NUL\r\n",
        ).expect("write child fixture");
        let args = vec![
            "/D".to_owned(),
            "/C".to_owned(),
            script.to_string_lossy().into_owned(),
        ];
        let mut transport = start("cmd.exe", args);
        let deadline = Instant::now() + Duration::from_secs(10);
        let mut grandchild: Option<u32> = None;
        while Instant::now() < deadline && grandchild.is_none() {
            if let Ok(output) = Command::new("tasklist")
                .args(["/FI", "IMAGENAME eq ping.exe", "/FO", "CSV", "/NH"])
                .creation_flags(0x0800_0000)
                .output()
            {
                let text = String::from_utf8_lossy(&output.stdout).into_owned();
                for line in text.lines() {
                    let fields: Vec<&str> = line.split(',').collect();
                    if fields.len() >= 2
                        && fields[0].trim_matches('"').eq_ignore_ascii_case("ping.exe")
                    {
                        if let Ok(pid) = fields[1].trim_matches('"').parse::<u32>() {
                            grandchild = Some(pid);
                            break;
                        }
                    }
                }
            }
            if grandchild.is_none() {
                thread::sleep(Duration::from_millis(25));
            }
        }
        let grandchild = grandchild.expect("grandchild ping.exe did not start");
        let started = Instant::now();
        transport.close();
        assert!(
            started.elapsed() < Duration::from_secs(7),
            "tree shutdown was unbounded"
        );
        assert_eq!(
            transport.detached_readers, 0,
            "readers should reach EOF after tree termination"
        );
        assert!(
            !process_exists(grandchild),
            "taskkill /T must terminate the descendant"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[cfg(unix)]
    #[test]
    fn close_is_bounded_and_idempotent_after_abnormal_child_exit() {
        let mut transport = start("sh", vec!["-c".to_owned(), "exit 17".to_owned()]);
        thread::sleep(Duration::from_millis(100));
        let started = Instant::now();
        transport.close();
        transport.close();
        assert!(started.elapsed() < Duration::from_secs(5));
        assert_eq!(transport.detached_readers, 0);
    }

    #[cfg(windows)]
    #[test]
    fn close_is_bounded_and_idempotent_after_abnormal_child_exit() {
        let mut transport = start(
            "cmd.exe",
            vec!["/D".to_owned(), "/C".to_owned(), "exit 17".to_owned()],
        );
        thread::sleep(Duration::from_millis(100));
        let started = Instant::now();
        transport.close();
        transport.close();
        assert!(started.elapsed() < Duration::from_secs(5));
        assert_eq!(transport.detached_readers, 0);
    }
}
