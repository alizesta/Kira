//! Stdio MCP client adapter (process half of `kira/mcp/client.py`): one child process, no shell,
//! a scrubbed environment, bounded lines, deadlines, cancellation, and every request the server
//! sends to us refused (`protocol::classify`).
//!
//! The only code in this crate that starts a process; it is used by the MCP hub, never by tools.
use crate::mcp::protocol::{
    self, child_env, classify, initialize_params, parse_line, to_line, validate_call_result,
    validate_initialize, Incoming, McpError, PageStep, ToolsPager, MAX_LINE,
};
use serde_json::{json, Value};
use std::collections::{BTreeMap, HashMap};
use std::io::{BufRead, BufReader, Read, Write};
use std::path::Path;
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{self, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex, MutexGuard};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

const STDERR_TAIL: usize = 2000;
const READER_GRACE: Duration = Duration::from_secs(2);
#[cfg(windows)]
const TREE_KILL_GRACE: Duration = Duration::from_secs(2);
const CANCEL_POLL: Duration = Duration::from_millis(50);

type Pending = Arc<Mutex<HashMap<u64, Sender<Result<Value, String>>>>>;

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

fn fail<T>(message: &str) -> Result<T, McpError> {
    Err(McpError(message.to_owned()))
}

pub struct StdioClient {
    child: Child,
    stdin: Arc<Mutex<Option<ChildStdin>>>,
    pending: Pending,
    stderr: Arc<Mutex<Vec<u8>>>,
    next_id: AtomicU64,
    threads: Vec<JoinHandle<()>>,
    // Number of reader workers detached because their pipes did not reach EOF within the grace.
    detached_readers: usize,
    pub server_info: Value,
}

fn write_line(stdin: &Mutex<Option<ChildStdin>>, message: &Value) -> Result<(), McpError> {
    let line = to_line(message)?;
    let mut guard = lock(stdin);
    let Some(pipe) = guard.as_mut() else {
        return fail("server process is not reachable");
    };
    pipe.write_all(&line)
        .and_then(|()| pipe.flush())
        .map_err(|_| McpError("server process is not reachable".into()))
}

impl StdioClient {
    /// Starts `command` without a shell. The child sees only `protocol::SYSTEM_ENV` variables
    /// that exist and the variables in `extra_env`.
    pub fn start(
        command: &str,
        args: &[String],
        extra_env: &BTreeMap<String, String>,
        cwd: Option<&str>,
    ) -> Result<Self, McpError> {
        if let Some(dir) = cwd {
            if !Path::new(dir).is_dir() {
                return fail("cwd does not exist");
            }
        }
        let lookup = |name: &str| std::env::var(name).ok();
        let env = child_env(&lookup, extra_env);
        let mut cmd = Command::new(command);
        cmd.args(args)
            .env_clear()
            .envs(&env)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        if let Some(dir) = cwd {
            cmd.current_dir(dir);
        }
        #[cfg(unix)]
        {
            use std::os::unix::process::CommandExt;
            cmd.process_group(0); // own group: close() kills every descendant (BUG-086)
        }
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
        }
        let mut child = cmd
            .spawn()
            .map_err(|_| McpError("cannot start the server process".into()))?;
        let (Some(stdin), Some(stdout), Some(stderr)) =
            (child.stdin.take(), child.stdout.take(), child.stderr.take())
        else {
            let _ = child.kill();
            let _ = child.wait();
            return fail("cannot attach to the server process");
        };
        let stdin = Arc::new(Mutex::new(Some(stdin)));
        let pending: Pending = Arc::new(Mutex::new(HashMap::new()));
        let tail = Arc::new(Mutex::new(Vec::new()));

        let reader = {
            let (stdin, pending) = (Arc::clone(&stdin), Arc::clone(&pending));
            std::thread::spawn(move || read_loop(stdout, &stdin, &pending))
        };
        let err_reader = {
            let tail = Arc::clone(&tail);
            std::thread::spawn(move || stderr_loop(stderr, &tail))
        };
        Ok(Self {
            child,
            stdin,
            pending,
            stderr: tail,
            next_id: AtomicU64::new(1),
            threads: vec![reader, err_reader],
            detached_readers: 0,
            server_info: Value::Null,
        })
    }

    pub fn alive(&mut self) -> bool {
        matches!(self.child.try_wait(), Ok(None))
    }

    /// Last bytes the server wrote to stderr (lossy UTF-8), for diagnostics only.
    pub fn stderr_tail(&self) -> String {
        String::from_utf8_lossy(&lock(&self.stderr)).into_owned()
    }

    pub fn request(
        &self,
        method: &str,
        params: Value,
        timeout: Duration,
        cancel: &AtomicBool,
    ) -> Result<Value, McpError> {
        let id = self.next_id.fetch_add(1, Ordering::SeqCst);
        let (tx, rx) = mpsc::channel();
        lock(&self.pending).insert(id, tx);
        let outcome = self.wait_for(id, method, params, timeout, cancel, &rx);
        lock(&self.pending).remove(&id);
        outcome
    }

    fn wait_for(
        &self,
        id: u64,
        method: &str,
        params: Value,
        timeout: Duration,
        cancel: &AtomicBool,
        rx: &mpsc::Receiver<Result<Value, String>>,
    ) -> Result<Value, McpError> {
        write_line(&self.stdin, &protocol::request(id, method, params))?;
        let deadline = Instant::now() + timeout;
        loop {
            if cancel.load(Ordering::SeqCst) {
                let _ = write_line(&self.stdin, &protocol::cancelled(id, "cancelled"));
                return fail("cancelled");
            }
            let left = deadline.saturating_duration_since(Instant::now());
            if left.is_zero() {
                let _ = write_line(&self.stdin, &protocol::cancelled(id, "timeout"));
                return Err(McpError(format!(
                    "no answer within {} s",
                    timeout.as_secs()
                )));
            }
            match rx.recv_timeout(left.min(CANCEL_POLL)) {
                Ok(Ok(value)) => return Ok(value),
                Ok(Err(message)) => return Err(McpError(message)),
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => return fail("server process ended"),
            }
        }
    }

    pub fn notify(&self, method: &str, params: Value) -> Result<(), McpError> {
        write_line(&self.stdin, &protocol::notification(method, params))
    }

    pub fn initialize(&mut self, timeout: Duration, cancel: &AtomicBool) -> Result<(), McpError> {
        let result = self.request("initialize", initialize_params(), timeout, cancel)?;
        self.server_info = validate_initialize(&result)?;
        self.notify("notifications/initialized", json!({}))
    }

    pub fn list_tools(
        &self,
        timeout: Duration,
        cancel: &AtomicBool,
    ) -> Result<Vec<Value>, McpError> {
        let mut pager = ToolsPager::new();
        loop {
            let result = self.request("tools/list", pager.params(), timeout, cancel)?;
            if pager.accept(&result)? == PageStep::Done {
                return Ok(pager.finish());
            }
        }
    }

    pub fn call_tool(
        &self,
        name: &str,
        arguments: Value,
        timeout: Duration,
        cancel: &AtomicBool,
    ) -> Result<Value, McpError> {
        let arguments = if arguments.is_null() {
            json!({})
        } else {
            arguments
        };
        let result = self.request(
            "tools/call",
            json!({"name": name, "arguments": arguments}),
            timeout,
            cancel,
        )?;
        validate_call_result(&result).cloned()
    }

    /// Closes stdin, then terminates the process; never blocks for long.
    pub fn close(&mut self) {
        lock(&self.stdin).take();
        kill_tree(&mut self.child);
        lock(&self.pending).clear();
        // With the whole tree dead the pipes reach EOF and the readers end; join them within a
        // grace period. A straggler that still holds a pipe is detached rather than blocking.
        let deadline = Instant::now() + READER_GRACE;
        for handle in self.threads.drain(..) {
            while !handle.is_finished() && Instant::now() < deadline {
                std::thread::sleep(Duration::from_millis(5));
            }
            if handle.is_finished() {
                let _ = handle.join();
            } else {
                self.detached_readers = self.detached_readers.saturating_add(1);
            }
        }
    }
}

/// Kills the server and every descendant: the process group on Unix, bounded `taskkill /T` on Windows,
/// then the direct child as a fallback.
fn kill_tree(child: &mut Child) {
    #[cfg(unix)]
    {
        // SAFETY: killpg on the group this child leads (spawned with `process_group(0)`).
        unsafe {
            libc::killpg(child.id() as i32, libc::SIGKILL);
        }
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        // Do not use Command::output(): a stuck taskkill must not make Host shutdown unbounded.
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
                        std::thread::sleep(Duration::from_millis(10));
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

impl Drop for StdioClient {
    fn drop(&mut self) {
        self.close();
    }
}

fn read_loop(stdout: impl Read, stdin: &Mutex<Option<ChildStdin>>, pending: &Pending) {
    let mut reader = BufReader::new(stdout);
    loop {
        let mut line = Vec::new();
        let read = reader
            .by_ref()
            .take(MAX_LINE as u64 + 1)
            .read_until(b'\n', &mut line);
        match read {
            Ok(0) | Err(_) => break,
            Ok(_) if line.len() > MAX_LINE => break, // a line that never ends is a broken server
            Ok(_) => {}
        }
        let Some(message) = parse_line(&line) else {
            continue; // a server may log on stdout
        };
        match classify(&message) {
            Incoming::Response { id, outcome } => {
                if let Some(tx) = lock(pending).get(&id) {
                    let _ = tx.send(outcome);
                }
            }
            Incoming::Reply(reply) => {
                let _ = write_line(stdin, &reply);
            }
            Incoming::Ignore => {}
        }
    }
    lock(pending).clear(); // wakes every waiter: their channel is disconnected
}

fn stderr_loop(stderr: impl Read, tail: &Mutex<Vec<u8>>) {
    let mut reader = BufReader::new(stderr);
    let mut chunk = [0u8; 1024];
    while let Ok(n) = reader.read(&mut chunk) {
        if n == 0 {
            break;
        }
        let mut buf = lock(tail);
        buf.extend_from_slice(&chunk[..n]);
        let excess = buf.len().saturating_sub(STDERR_TAIL);
        buf.drain(..excess);
    }
}

#[cfg(all(test, windows))]
mod windows_tests {
    use super::*;

    fn process_exists(pid: u32) -> bool {
        let filter = format!("PID eq {pid}");
        let Ok(output) = Command::new("tasklist")
            .args(["/FI", &filter, "/FO", "CSV", "/NH"])
            .output()
        else {
            return true;
        };
        String::from_utf8_lossy(&output.stdout).contains(&format!(",\"{pid}\","))
    }

    fn wait_for_ping_pid(client: &mut StdioClient) -> u32 {
        let deadline = Instant::now() + Duration::from_secs(10);
        let mut last_process_list = String::new();
        loop {
            if let Ok(output) = Command::new("tasklist")
                .args(["/FI", "IMAGENAME eq ping.exe", "/FO", "CSV", "/NH"])
                .output()
            {
                last_process_list = String::from_utf8_lossy(&output.stdout).into_owned();
                for line in last_process_list.lines() {
                    let fields: Vec<&str> = line.split(',').collect();
                    if fields.len() >= 2
                        && fields[0].trim_matches('"').eq_ignore_ascii_case("ping.exe")
                    {
                        if let Ok(pid) = fields[1].trim_matches('"').parse::<u32>() {
                            return pid;
                        }
                    }
                }
            }
            assert!(
                Instant::now() < deadline,
                "grandchild ping.exe did not start; parent_alive={} stderr={} tasklist={}",
                client.child.try_wait().ok().flatten().is_none(),
                client.stderr_tail(),
                last_process_list
            );
            std::thread::sleep(Duration::from_millis(25));
        }
    }

    #[test]
    fn close_kills_a_grandchild_holding_inherited_pipes_and_joins_readers() {
        // A batch file avoids cmd /C quoting ambiguities while start /B inherits both pipes.
        let dir = std::env::temp_dir().join(format!("kira-mcp-win-gc-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("create test directory");
        let script = dir.join("child.cmd");
        std::fs::write(
            &script,
            "@echo off\r\nstart \"\" /B \"%SystemRoot%\\System32\\ping.exe\" -t 127.0.0.1\r\n%SystemRoot%\\System32\\ping.exe -n 300 127.0.0.1 >NUL\r\n",
        )
        .expect("write child fixture");
        let args = [
            "/D".to_owned(),
            "/C".to_owned(),
            script.to_string_lossy().into_owned(),
        ];
        let mut client =
            StdioClient::start("cmd.exe", &args, &BTreeMap::new(), None).expect("start cmd parent");
        let parent_pid = client.child.id();
        let grandchild_pid = wait_for_ping_pid(&mut client);
        assert!(
            process_exists(parent_pid),
            "parent must be alive before close"
        );
        assert!(
            process_exists(grandchild_pid),
            "grandchild must be alive before close"
        );

        let started = Instant::now();
        client.close();
        assert!(
            started.elapsed() < Duration::from_secs(5),
            "process-tree shutdown must remain bounded"
        );
        assert_eq!(
            client.detached_readers, 0,
            "both inherited stdout/stderr readers must be joined"
        );
        assert!(
            !process_exists(grandchild_pid),
            "taskkill /T must terminate the descendant, not only the direct child"
        );
        assert!(
            client
                .child
                .try_wait()
                .expect("query parent exit")
                .is_some()
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn close_is_bounded_and_idempotent_after_abnormal_child_exit() {
        let args = ["/D".to_owned(), "/C".to_owned(), "exit 17".to_owned()];
        let mut client = StdioClient::start("cmd.exe", &args, &BTreeMap::new(), None)
            .expect("start short-lived child");
        let deadline = Instant::now() + Duration::from_secs(5);
        while client.alive() && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(10));
        }
        assert!(!client.alive(), "child should exit independently");
        let started = Instant::now();
        client.close();
        client.close();
        assert!(started.elapsed() < Duration::from_secs(5));
        assert_eq!(client.detached_readers, 0);
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    fn sh(script: &str) -> Result<StdioClient, McpError> {
        StdioClient::start(
            "sh",
            &["-c".to_owned(), script.to_owned()],
            &BTreeMap::new(),
            None,
        )
    }

    const INIT: &str = r#"read l; printf '%s\n' '{"jsonrpc":"2.0","id":1,"result":{"protocolVersion":"2025-03-26","capabilities":{},"serverInfo":{"name":"t"}}}'; read l;"#;
    const T: Duration = Duration::from_secs(5);

    #[test]
    fn handshake_tools_and_call_work_over_a_real_pipe() {
        let script = format!(
            r#"{INIT}
echo 'starting up, not json'
read l; printf '%s\n' '{{"jsonrpc":"2.0","id":2,"result":{{"tools":[{{"name":"echo"}}]}}}}'
read l; printf '%s\n' '{{"jsonrpc":"2.0","id":3,"result":{{"content":[{{"type":"text","text":"hi"}}]}}}}'
"#
        );
        let cancel = AtomicBool::new(false);
        let mut client = sh(&script).expect("starts");
        client.initialize(T, &cancel).expect("initialize");
        assert_eq!(client.server_info["name"], "t");
        let tools = client.list_tools(T, &cancel).expect("tools");
        assert_eq!(tools.len(), 1);
        let out = client
            .call_tool("echo", json!({"a": 1}), T, &cancel)
            .expect("call");
        assert_eq!(out["content"][0]["text"], "hi");
        client.close();
        assert!(!client.alive());
    }

    #[test]
    fn requests_from_the_server_are_refused_and_not_executed() {
        let script = format!(
            r#"{INIT}
printf '%s\n' '{{"jsonrpc":"2.0","id":99,"method":"sampling/createMessage","params":{{}}}}'
read r1; read r2; echo "$r1 $r2" >&2
printf '%s\n' '{{"jsonrpc":"2.0","id":2,"result":{{"tools":[]}}}}'
"#
        );
        let cancel = AtomicBool::new(false);
        let mut client = sh(&script).expect("starts");
        client.initialize(T, &cancel).expect("initialize");
        client.list_tools(T, &cancel).expect("tools");
        let tail = client.stderr_tail();
        assert!(
            tail.contains("-32601") && tail.contains("\"id\":99"),
            "{tail}"
        );
    }

    #[test]
    fn the_child_never_inherits_kira_environment() {
        let mut client = sh("env >&2; sleep 1").expect("starts");
        std::thread::sleep(Duration::from_millis(300));
        let tail = client.stderr_tail();
        client.close();
        assert!(!tail.contains("CARGO"), "{tail}");
        assert!(!tail.contains("RUST"), "{tail}");
    }

    #[test]
    fn a_silent_server_times_out_and_can_be_cancelled() {
        let mut client = sh("sleep 5").expect("starts");
        let never = AtomicBool::new(false);
        let err = client
            .request("ping", json!({}), Duration::from_millis(200), &never)
            .unwrap_err();
        assert!(err.0.starts_with("no answer within"), "{err}");
        let cancel = AtomicBool::new(true);
        let err = client.request("ping", json!({}), T, &cancel).unwrap_err();
        assert_eq!(err.0, "cancelled");
        client.close();
    }

    #[test]
    fn a_dying_server_wakes_the_waiter() {
        let mut client = sh("read l; exit 0").expect("starts");
        let cancel = AtomicBool::new(false);
        let started = Instant::now();
        let err = client.request("ping", json!({}), T, &cancel).unwrap_err();
        assert_eq!(err.0, "server process ended");
        assert!(started.elapsed() < Duration::from_secs(3));
        client.close();
    }

    #[test]
    fn bad_launches_fail_cleanly() {
        assert!(
            StdioClient::start("/definitely/not/a/binary", &[], &BTreeMap::new(), None).is_err()
        );
        let err = StdioClient::start("sh", &[], &BTreeMap::new(), Some("/definitely/not/a/dir"));
        assert_eq!(
            err.err().map(|e| e.0),
            Some("cwd does not exist".to_owned())
        );
    }

    #[test]
    fn close_kills_a_grandchild_holding_the_pipes_and_joins_the_readers() {
        let dir = std::env::temp_dir().join(format!("kira-mcp-gc-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let pidfile = dir.join("gc.pid");
        let script = format!(
            "sleep 300 & echo $! > '{}'; read l; sleep 300",
            pidfile.display()
        );
        let mut client = sh(&script).unwrap();
        let mut pid = String::new();
        for _ in 0..200 {
            pid = std::fs::read_to_string(&pidfile).unwrap_or_default();
            if pid.trim().len() > 0 && pid.ends_with('\n') {
                break;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        let pid: i32 = pid.trim().parse().expect("grandchild pid");
        let started = Instant::now();
        client.close();
        assert!(
            started.elapsed() < Duration::from_millis(1500),
            "close must not wait for the grace"
        );
        assert!(client.threads.is_empty());
        let mut gone = false;
        for _ in 0..100 {
            // SAFETY: signal 0 only probes for existence.
            if unsafe { libc::kill(pid, 0) } != 0 {
                gone = true;
                break;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        let _ = std::fs::remove_dir_all(&dir);
        assert!(gone, "grandchild must be killed with the group");
    }
}
