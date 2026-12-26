use aone_host::mcp_stdio::*;
use aone_app::mcp_client::*;
use aone_app::mcp_config::{parse, ServerConfig};
use serde_json::{json, Value};
use std::collections::{BTreeMap, VecDeque};
use std::io::{BufRead, Write};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;

const SEC: Duration = Duration::from_secs(5);

// ------------------------------------------------------------ the fake MCP server (this very test binary)

/// When `KIRA_FAKE_MCP` is set, this "test" is really the server: it speaks MCP on stdin/stdout until EOF.
#[test]
fn fake_mcp_server_entry() {
    let Ok(mode) = std::env::var("KIRA_FAKE_MCP") else {
        return;
    };
    let stdin = std::io::stdin();
    let mut out = std::io::stdout();
    let mut say = |v: Value| {
        let _ = writeln!(out, "{v}");
        let _ = out.flush();
    };
    let (mut sampling, mut ping) = (String::from("none"), String::from("none"));
    for line in stdin.lock().lines().map_while(Result::ok) {
        let Ok(msg) = serde_json::from_str::<Value>(&line) else {
            continue;
        };
        let (method, id) = (msg["method"].as_str().unwrap_or(""), msg.get("id").cloned());
        if method.is_empty() {
            // a response to one of OUR server-initiated requests
            let verdict = msg.get("error").map_or_else(|| "ok".to_owned(), |e| e["code"].to_string());
            match msg["id"].as_u64() {
                Some(900) => sampling = verdict,
                Some(901) => ping = verdict,
                _ => {}
            }
            continue;
        }
        match (method, mode.as_str()) {
            ("initialize", "die") => {
                eprintln!("boom on stderr");
                std::process::exit(3);
            }
            ("initialize", m) => {
                println!("this is a log line, not JSON");
                if m == "bigline" {
                    let big = "x".repeat(5_000_000);
                    println!("{big}");
                }
                say(json!({"jsonrpc":"2.0","id":900,"method":"sampling/createMessage","params":{}}));
                say(json!({"jsonrpc":"2.0","id":901,"method":"ping"}));
                let version = if m == "badversion" { "1999-01-01" } else { "2025-03-26" };
                say(json!({"jsonrpc":"2.0","id":id,"result":{"protocolVersion":version,"capabilities":{"tools":{}},"serverInfo":{"name":"fake","version":"1"}}}));
            }
            ("notifications/cancelled", _) => eprintln!("cancel seen"),
            (m, _) if m.starts_with("notifications/") => {}
            ("tools/list", _) => {
                let cursor = msg["params"]["cursor"].as_str().unwrap_or("");
                let (tools, next) = if cursor.is_empty() {
                    (json!([{"name":"alpha","description":"A"},{"name":"beta"}]), json!("p2"))
                } else {
                    (json!([{"name":"gamma"}]), Value::Null)
                };
                say(json!({"jsonrpc":"2.0","id":id,"result":{"tools":tools,"nextCursor":next}}));
            }
            ("tools/call", "silent") => {} // never answers; keeps reading so it can see the cancellation
            ("tools/call", "env") => {
                let keys: Vec<String> = std::env::vars().map(|(k, _)| k).collect();
                say(json!({"jsonrpc":"2.0","id":id,"result":{"content":[{"type":"text","text":keys.join(",")}]}}));
            }
            ("tools/call", "twice") => {
                say(json!({"jsonrpc":"2.0","id":id,"result":{"content":[]},"error":{"code":1,"message":"both"}}));
            }
            ("tools/call", "rpcerror") => {
                say(json!({"jsonrpc":"2.0","id":id,"error":{"code":-32000,"message":"tool exploded"}}));
            }
            ("tools/call", _) => {
                let text = format!("called {} with {} sampling={sampling} ping={ping}", msg["params"]["name"], msg["params"]["arguments"]);
                say(json!({"jsonrpc":"2.0","id":id,"result":{"content":[{"type":"text","text":text}]}}));
            }
            _ => say(json!({"jsonrpc":"2.0","id":id,"error":{"code":-32601,"message":"unknown"}})),
        }
    }
    std::process::exit(0);
}

fn fake_cfg() -> ServerConfig {
    let exe = std::env::current_exe().unwrap().to_string_lossy().into_owned();
    let doc = json!({"servers": {"fake": {
        "command": exe,
        "args": ["--exact", "fake_mcp_server_entry", "--nocapture", "--test-threads=1"],
        "env": {"KIRA_FAKE_MCP": "KIRA_FAKE_MCP_SOURCE"},
    }}});
    parse(&doc.to_string()).servers.remove("fake").expect("fake server config")
}

fn connect(mode: &str) -> McpClient<StdioTransport> {
    let mode = mode.to_owned();
    let lookup = move |k: &str| if k == "KIRA_FAKE_MCP_SOURCE" { Some(mode.clone()) } else { std::env::var(k).ok() };
    McpClient::new(StdioTransport::spawn(&fake_cfg(), lookup).expect("spawn"))
}

// ------------------------------------------------------------ stdio transport against the fake server

#[test]
fn a_full_session_over_stdio_with_noise_pagination_and_refused_server_requests() {
    let mut c = connect("good");
    c.initialize(SEC).unwrap();
    assert!(c.initialized());
    assert_eq!(c.server_info.as_ref().unwrap()["name"], "fake");
    let tools = c.list_tools(SEC).unwrap();
    assert_eq!(tools.iter().map(|t| t["name"].as_str().unwrap()).collect::<Vec<_>>(), ["alpha", "beta", "gamma"]);
    let r = c.call_tool("alpha", json!({"q": "héllo ✓"}), SEC).unwrap();
    let text = r["content"][0]["text"].as_str().unwrap();
    assert!(text.contains(r#"called "alpha" with {"q":"héllo ✓"}"#), "{text}");
    // the client answered the server's sampling request with "method not found" and its ping with a result
    assert!(text.contains("sampling=-32601") && text.contains("ping=ok"), "{text}");
    assert!(c.transport.alive());
    c.close();
    assert!(!c.transport.alive());
}

#[test]
fn an_oversized_stdout_line_is_ignored_and_the_session_continues() {
    let mut c = connect("bigline");
    c.initialize(SEC).unwrap();
    assert_eq!(c.list_tools(SEC).unwrap().len(), 3);
    c.close();
}

#[test]
fn a_server_error_a_malformed_response_and_a_dead_process_are_reported_safely() {
    let mut c = connect("rpcerror");
    c.initialize(SEC).unwrap();
    assert_eq!(c.call_tool("x", Value::Null, SEC).unwrap_err().0, "tool exploded");
    c.close();

    let mut c = connect("twice");
    c.initialize(SEC).unwrap();
    assert_eq!(c.call_tool("x", json!({}), SEC).unwrap_err().0, "malformed JSON-RPC response");
    c.close();

    let mut c = connect("die");
    assert_eq!(c.initialize(SEC).unwrap_err().0, "server process ended");
    // The child's stderr reader thread and exit status settle asynchronously after stdout closes.
    assert!(c.transport.stderr_tail().contains("boom on stderr") || { std::thread::sleep(Duration::from_millis(300)); c.transport.stderr_tail().contains("boom on stderr") });
    let gone = std::time::Instant::now();
    while c.transport.alive() && gone.elapsed() < Duration::from_secs(3) {
        std::thread::sleep(Duration::from_millis(20)); // stdout closes slightly before the exit status is available
    }
    assert!(!c.transport.alive());
    // after the process is gone every further request fails fast instead of hanging
    let started = std::time::Instant::now();
    assert!(c.call_tool("x", json!({}), SEC).is_err());
    assert!(started.elapsed() < Duration::from_secs(3));
}

#[test]
fn a_wrong_protocol_version_is_refused() {
    let mut c = connect("badversion");
    assert_eq!(c.initialize(SEC).unwrap_err().0, "server selected an unsupported MCP protocol version");
    assert!(!c.initialized());
    c.close();
}

#[test]
fn a_silent_server_times_out_and_is_told_to_cancel() {
    let mut c = connect("silent");
    c.initialize(SEC).unwrap();
    let started = std::time::Instant::now();
    let e = c.call_tool("slow", json!({}), Duration::from_secs(1)).unwrap_err();
    assert_eq!(e.0, "no answer within 1 s");
    assert!(started.elapsed() < Duration::from_secs(5));
    // Let the child process write its stderr fixture line (external process, no channel).
    std::thread::sleep(Duration::from_millis(400));
    assert!(c.transport.stderr_tail().contains("cancel seen"), "{}", c.transport.stderr_tail());
    c.close();
}

#[test]
fn a_tool_call_can_be_cancelled_before_its_server_replies() {
    let mut client = connect("silent");
    client.initialize(SEC).unwrap();
    let cancel = Arc::new(AtomicBool::new(false));
    let signal = Arc::clone(&cancel);
    let worker = std::thread::spawn(move || {
        // Deliberate delay so the call is in flight before cancellation is raised.
        std::thread::sleep(Duration::from_millis(200));
        signal.store(true, Ordering::SeqCst);
    });
    let started = std::time::Instant::now();
    let error = client
        .call_tool_cancellable("slow", json!({}), Duration::from_secs(5), &cancel)
        .unwrap_err();
    worker.join().unwrap();
    assert_eq!(error.0, "request cancelled");
    assert!(started.elapsed() < Duration::from_secs(2));
    let observed = std::time::Instant::now();
    while !client.transport.stderr_tail().contains("cancel seen")
        && observed.elapsed() < Duration::from_secs(1)
    {
        // Bounded poll while the child's stderr reader drains the cancellation notification.
        std::thread::sleep(Duration::from_millis(20));
    }
    assert!(client.transport.stderr_tail().contains("cancel seen"));
    client.close();
}

#[test]
fn the_child_never_sees_the_hosts_secrets() {
    std::env::set_var("KIRA_HOST_SECRET_FOR_TEST", "must-not-leak");
    let mut c = connect("env");
    c.initialize(SEC).unwrap();
    let r = c.call_tool("env", json!({}), SEC).unwrap();
    let keys = r["content"][0]["text"].as_str().unwrap().to_owned();
    assert!(!keys.contains("KIRA_HOST_SECRET_FOR_TEST"), "{keys}");
    assert!(keys.contains("KIRA_FAKE_MCP"), "{keys}"); // what the user configured is passed
    c.close();
}

#[test]
fn spawn_failures_are_clean_errors() {
    let missing = parse(&json!({"servers": {"s": {"command": "definitely-not-a-real-binary-xyz"}}}).to_string()).servers.remove("s").unwrap();
    let e = StdioTransport::spawn(&missing, |k| std::env::var(k).ok()).err().unwrap();
    assert!(e.0.starts_with("cannot start 'definitely-not-a-real-binary-xyz'"), "{e}");
    let bad_cwd = parse(&json!({"servers": {"s": {"command": "x", "cwd": "/no/such/dir/anywhere"}}}).to_string()).servers.remove("s").unwrap();
    assert_eq!(StdioTransport::spawn(&bad_cwd, |_| None).err().unwrap().0, "cwd does not exist");
    let http = parse(&json!({"servers": {"s": {"url": "https://example.com/mcp"}}}).to_string()).servers.remove("s").unwrap();
    assert_eq!(StdioTransport::spawn(&http, |_| None).err().unwrap().0, "this server is not a stdio server");
}

// ------------------------------------------------------------ protocol rules over a scripted transport

#[derive(Default)]
struct Mock {
    replies: VecDeque<Result<Value, McpError>>,
    sent: Vec<(String, Value)>,
    notified: Vec<String>,
    notify_fails: bool,
}

impl Mock {
    fn with(replies: Vec<Value>) -> Self {
        Self { replies: replies.into_iter().map(Ok).collect(), ..Default::default() }
    }
}

impl Transport for Mock {
    fn request(&mut self, method: &str, params: Value, _: Duration) -> Result<Value, McpError> {
        self.sent.push((method.into(), params));
        self.replies.pop_front().unwrap_or_else(|| Err(McpError("script exhausted".into())))
    }
    fn notify(&mut self, method: &str, _: Value, required: bool) -> Result<(), McpError> {
        self.notified.push(method.into());
        if self.notify_fails && required {
            Err(McpError("server process is not reachable".into()))
        } else {
            Ok(())
        }
    }
    fn alive(&mut self) -> bool {
        true
    }
}

fn init_ok() -> Value {
    json!({"protocolVersion": PROTOCOL, "capabilities": {}, "serverInfo": {"name": "m"}})
}

#[test]
fn initialize_sends_our_identity_and_then_the_initialized_notification() {
    let mut c = McpClient::new(Mock::with(vec![init_ok()]));
    c.initialize(SEC).unwrap();
    let (method, params) = &c.transport.sent[0];
    assert_eq!(method, "initialize");
    assert_eq!(params["protocolVersion"], PROTOCOL);
    assert_eq!(params["capabilities"], json!({})); // we offer no sampling/roots/elicitation
    assert_eq!(params["clientInfo"]["name"], "kira");
    assert_eq!(c.transport.notified, ["notifications/initialized"]);
}

#[test]
fn malformed_initialize_results_are_refused() {
    for bad in [
        json!("x"), json!(null), json!([1]),
        json!({"protocolVersion": "2024-11-05", "capabilities": {}, "serverInfo": {}}),
        json!({"protocolVersion": PROTOCOL, "serverInfo": {}}),
        json!({"protocolVersion": PROTOCOL, "capabilities": [], "serverInfo": {}}),
        json!({"protocolVersion": PROTOCOL, "capabilities": {}}),
        json!({"protocolVersion": PROTOCOL, "capabilities": {}, "serverInfo": "x"}),
    ] {
        let mut c = McpClient::new(Mock::with(vec![bad.clone()]));
        assert!(c.initialize(SEC).is_err(), "{bad}");
        assert!(!c.initialized(), "{bad}");
    }
    let mut c = McpClient::new(Mock { replies: VecDeque::from([Ok(init_ok())]), notify_fails: true, ..Default::default() });
    assert!(c.initialize(SEC).is_err()); // the initialized notification is required
}

#[test]
fn tool_lists_are_paginated_and_validated() {
    let page = |names: &[&str], next: Value| json!({"tools": names.iter().map(|n| json!({"name": n})).collect::<Vec<_>>(), "nextCursor": next});
    let mut c = McpClient::new(Mock::with(vec![page(&["a", "b"], json!("c2")), page(&["c"], Value::Null)]));
    let tools = c.list_tools(SEC).unwrap();
    assert_eq!(tools.len(), 3);
    assert_eq!(c.transport.sent[0].1, json!({}));
    assert_eq!(c.transport.sent[1].1, json!({"cursor": "c2"}));

    for (bad, why) in [
        (json!({"tools": "x"}), "collection"),
        (json!({}), "collection"),
        (json!({"tools": [1]}), "definition"),
        (json!({"tools": [{"name": ""}]}), "definition"),
        (json!({"tools": [{"name": "  "}]}), "definition"),
        (json!({"tools": [{"name": 5}]}), "definition"),
        (json!({"tools": [], "nextCursor": 7}), "cursor"),
        (json!({"tools": [], "nextCursor": "  "}), "cursor"),
    ] {
        let e = McpClient::new(Mock::with(vec![bad.clone()])).list_tools(SEC).unwrap_err();
        assert!(e.0.contains(why), "{bad}: {e}");
    }
    // a repeated cursor would loop forever
    let e = McpClient::new(Mock::with(vec![page(&["a"], json!("x")), page(&["b"], json!("x"))])).list_tools(SEC).unwrap_err();
    assert!(e.0.contains("repeated"), "{e}");
    // endless distinct cursors stop at the page limit
    let pages: Vec<Value> = (0..20).map(|i| page(&["t"], json!(format!("c{i}")))).collect();
    let e = McpClient::new(Mock::with(pages)).list_tools(SEC).unwrap_err();
    assert!(e.0.contains("pagination limit"), "{e}");
    // a huge first page is cut at MAX_TOOLS and no more pages are fetched
    let names: Vec<String> = (0..250).map(|i| format!("t{i}")).collect();
    let refs: Vec<&str> = names.iter().map(String::as_str).collect();
    let mut c = McpClient::new(Mock::with(vec![page(&refs, json!("more"))]));
    assert_eq!(c.list_tools(SEC).unwrap().len(), MAX_TOOLS);
    assert_eq!(c.transport.sent.len(), 1);
}

#[test]
fn tool_results_must_be_well_formed() {
    let mut c = McpClient::new(Mock::with(vec![json!({"content": [{"type": "text", "text": "hi"}], "isError": false})]));
    assert!(c.call_tool("t", json!({"a": 1}), SEC).unwrap().contains_key("content"));
    assert_eq!(c.transport.sent[0].1, json!({"name": "t", "arguments": {"a": 1}}));
    let mut c = McpClient::new(Mock::with(vec![json!({})]));
    assert!(c.call_tool("t", Value::Null, SEC).is_ok()); // content is optional
    assert_eq!(c.transport.sent[0].1, json!({"name": "t", "arguments": {}}));
    for bad in [json!("x"), json!(null), json!([]), json!({"content": "x"}), json!({"content": [1]}), json!({"content": [{}, "x"]})] {
        assert!(McpClient::new(Mock::with(vec![bad.clone()])).call_tool("t", json!({}), SEC).is_err(), "{bad}");
    }
}

// ------------------------------------------------------------ environment and command resolution

#[test]
fn the_child_environment_is_an_allow_list_plus_the_configured_values() {
    let host: BTreeMap<&str, &str> = [("PATH", "/bin"), ("HOME", "/h"), ("HOME_OVERRIDE_SRC", "/override"), ("MY_TOKEN_SRC", "t"), ("GEMINI_API_KEY", "secret"), ("OPENAI_API_KEY", "secret2"), ("LANG", "C")].into();
    let mut cfg = BTreeMap::new();
    cfg.insert("HOME".to_owned(), "HOME_OVERRIDE_SRC".to_owned());
    cfg.insert("MY_TOKEN".to_owned(), "MY_TOKEN_SRC".to_owned());
    let env: BTreeMap<String, String> = child_env(&cfg, |k| host.get(k).map(|v| (*v).to_owned())).unwrap_or_default().into_iter().collect();
    assert_eq!(env.get("PATH").map(String::as_str), Some("/bin"));
    assert_eq!(env.get("HOME").map(String::as_str), Some("/override")); // configured value wins
    assert_eq!(env.get("MY_TOKEN").map(String::as_str), Some("t"));
    assert!(!env.contains_key("GEMINI_API_KEY") && !env.contains_key("OPENAI_API_KEY"));
    assert_eq!(env.len(), 4);
}

#[cfg(unix)]
#[test]
fn commands_are_resolved_without_a_shell() {
    let dir = std::env::temp_dir().join(format!("aone-mcp-resolve-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("mytool"), "#!/bin/sh\n").unwrap();
    let path = format!("/nonexistent:{}", dir.display());
    assert_eq!(resolve_command("mytool", &path, ""), dir.join("mytool"));
    assert_eq!(resolve_command("nothere", &path, ""), std::path::PathBuf::from("nothere"));
    assert_eq!(resolve_command("./rel/tool", &path, ""), std::path::PathBuf::from("./rel/tool"));
    assert_eq!(resolve_command("/abs/tool", &path, ""), std::path::PathBuf::from("/abs/tool"));
    // a hostile name is just a file name: no shell metacharacters are ever interpreted
    assert_eq!(resolve_command("tool; rm -rf /", &path, ""), std::path::PathBuf::from("tool; rm -rf /"));
    let _ = std::fs::remove_dir_all(&dir);
}
