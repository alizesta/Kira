use kira_host::bootstrap::{Host, HostConfig};
use kira_host::chat_tools::{Approver, ToolContext, ToolFactory};
use kira_host::mcp_runtime::{McpRuntime, McpToolFactory};
use kira_chat::gateway::ToolCall;
use serde_json::{json, Value};
use std::io::{BufRead, Write};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::Duration;

const FAKE_SERVER: &str = r#"
import sys, json
for line in sys.stdin:
    m = json.loads(line)
    if "id" not in m:
        continue
    if m["method"] == "initialize":
        res = {"protocolVersion": "2025-03-26", "capabilities": {}, "serverInfo": {"name": "fake", "version": "1"}}
    elif m["method"] == "tools/list":
        res = {"tools": [{"name": "echo", "description": "Echo text"}, {"name": "wipe", "description": "Deletes things"}, {"name": "hidden", "description": "x"}]}
    else:
        res = {}
    print(json.dumps({"jsonrpc": "2.0", "id": m["id"], "result": res}), flush=True)
"#;

fn call(h: &Host, cmd: &str) -> Value {
    serde_json::from_str(
        &h.handle(&json!({"protocol_version":1,"request_id":"q","command":cmd,"payload":{}}).to_string()),
    )
    .unwrap()
}

fn python() -> Option<&'static str> {
    ["python3", "python"].into_iter().find(|c| {
        std::process::Command::new(c).arg("--version").output().map(|o| o.status.success()).unwrap_or(false)
    })
}

/// The fake server is this test binary; forward a loader preload when the build environment needs one.
fn fake_env() -> Value {
    // PATH is present in the host allow-list; the config stores its name only.
    let mut env = json!({"KIRA_HOST_FAKE_MCP": "PATH"});
    if std::env::var_os("LD_PRELOAD").is_some() {
        env["LD_PRELOAD"] = json!("LD_PRELOAD");
    }
    env
}

fn server<'a>(list: &'a Value, name: &str) -> &'a Value {
    list["payload"]["servers"].as_array().unwrap().iter().find(|s| s["name"] == name).unwrap_or(&Value::Null)
}

#[test]
fn configured_stdio_servers_start_automatically_and_report_their_tools() {
    let Some(python) = python() else { return };
    let data = tempfile::tempdir().unwrap();
    let script = data.path().join("fake_mcp.py");
    std::fs::write(&script, FAKE_SERVER).unwrap();
    let config = json!({"servers": {
        "fake": {"command": python, "args": [script.to_str().unwrap()], "deny": ["hidden"],
                 "levels": {"echo": "read"}, "timeout": 10},
        "remote": {"url": "http://127.0.0.1:9/mcp"},
        "broken": {"command": "definitely-not-a-real-binary-kira"}
    }});
    std::fs::write(data.path().join("kira_mcp.json"), config.to_string()).unwrap();

    let (h, mut rt) = Host::start(HostConfig::new(data.path().to_path_buf())).unwrap();
    let mut list = call(&h, "mcp.list");
    for _ in 0..100 {
        if server(&list, "fake")["status"] == "ready" && server(&list, "broken")["status"] == "failed" {
            break;
        }
        // Bounded status poll for background MCP transports; mcp.list has no readiness event.
        std::thread::sleep(Duration::from_millis(100));
        list = call(&h, "mcp.list");
    }
    assert_eq!(list["payload"]["available"], json!(true), "{list}");
    let fake = server(&list, "fake");
    assert_eq!(fake["status"], "ready", "{list}");
    let tools = fake["tools"].as_array().unwrap();
    let names: Vec<&str> = tools.iter().map(|t| t["name"].as_str().unwrap()).collect();
    assert_eq!(names, ["echo", "wipe"], "denied tools never appear: {list}");
    assert_eq!(tools[0]["level"], "read");
    assert_eq!(tools[1]["level"], "sensitive", "unlisted tools default to the strictest level");
    // OPT-025: HTTP transport is supported; an unreachable endpoint is a failed server.
    assert_eq!(server(&list, "remote")["status"], "failed", "{list}");
    assert_eq!(server(&list, "broken")["status"], "failed", "{list}");
    assert_eq!(list["payload"]["runtime_state"], "degraded", "{list}");
    assert!(!list.to_string().contains("definitely-not-a-real-binary-kira"), "launch details must not leak: {list}");
    h.close();
    rt.shutdown();
}

#[test]
fn without_a_config_the_runtime_stays_not_connected() {
    let data = tempfile::tempdir().unwrap();
    let (h, mut rt) = Host::start(HostConfig::new(data.path().to_path_buf())).unwrap();
    let list = call(&h, "mcp.list");
    assert_eq!(list["payload"]["available"], json!(false), "{list}");
    assert_eq!(list["payload"]["runtime_state"], "no_servers", "{list}");
    assert_eq!(list["payload"]["servers"], json!([]), "{list}");
    h.close();
    rt.shutdown();
}


#[test]
fn fake_mcp_tool_server_entry() {
    if std::env::var_os("KIRA_HOST_FAKE_MCP").is_none() {
        return;
    }
    let stdin = std::io::stdin();
    let stdout = std::io::stdout();
    let mut out = stdout.lock();
    for line in stdin.lock().lines().map_while(Result::ok) {
        let Ok(message) = serde_json::from_str::<Value>(&line) else { continue };
        let method = message.get("method").and_then(Value::as_str).unwrap_or("");
        let id = message.get("id").cloned();
        let result = match method {
            "initialize" => Some(json!({
                "protocolVersion": "2025-03-26",
                "capabilities": {"tools": {}},
                "serverInfo": {"name": "fake", "version": "1"}
            })),
            "tools/list" => Some(json!({"tools": [
                {"name": "echo", "description": "Echo text", "inputSchema": {
                    "type": "object",
                    "properties": {"text": {"type": "string", "minLength": 1, "maxLength": 100}},
                    "required": ["text"],
                    "additionalProperties": false
                }},
                {"name": "read", "description": "Read-only lookup", "inputSchema": {
                    "type": "object",
                    "properties": {"query": {"type": "string"}},
                    "required": ["query"],
                    "additionalProperties": false
                }}
            ]})),
            "tools/call" => {
                let name = message["params"]["name"].as_str().unwrap_or("unknown");
                let args = &message["params"]["arguments"];
                let text = if args["text"] == "large" {
                    "x".repeat(24_000)
                } else {
                    format!("{name}: {}", args)
                };
                Some(json!({"content": [{"type": "text", "text": text}], "isError": false}))
            }
            _ => None,
        };
        if let (Some(id), Some(result)) = (id, result) {
            let response = json!({"jsonrpc": "2.0", "id": id, "result": result});
            let _ = writeln!(out, "\n{response}");
            let _ = out.flush();
        }
    }
    std::process::exit(0);
}

#[test]
fn mcp_chat_tools_use_capability_broker_and_owner_approval() {
    let data = tempfile::tempdir().unwrap();
    let executable = std::env::current_exe().unwrap().to_string_lossy().into_owned();
    let config = json!({"servers": {
        "fake": {
            "command": executable,
            "args": ["--exact", "fake_mcp_tool_server_entry", "--nocapture", "--test-threads=1"],
            "env": fake_env(),
            "allow": ["echo", "read"],
            "levels": {"echo": "sensitive", "read": "read"},
            "timeout": 5
        }
    }});
    std::fs::write(data.path().join("kira_mcp.json"), config.to_string()).unwrap();
    let runtime = McpRuntime::start(data.path());
    let factory = McpToolFactory::new(Arc::clone(&runtime));
    let approvals = Arc::new(AtomicUsize::new(0));
    let approvals_for_callback = Arc::clone(&approvals);
    let approve: Approver = Arc::new(move |_| {
        approvals_for_callback.fetch_add(1, Ordering::SeqCst);
        true
    });
    let context = || ToolContext::new(
        "kira".into(),
        "session-1".into(),
        "chat-request-1".into(),
        "Please use the configured MCP tool".into(),
        Arc::new(AtomicBool::new(false)),
    );
    let mut port = None;
    for _ in 0..100 {
        port = factory.open(context(), Arc::clone(&approve));
        if port.is_some() {
            break;
        }
        // Bounded status poll until the background MCP server connection is ready.
        std::thread::sleep(Duration::from_millis(50));
    }
    let port = port.expect("ready MCP server must expose its allow-listed tools");
    let specs = port.specs();
    let echo = specs.iter().find(|spec| spec.description.contains(".echo")).unwrap();
    let read = specs.iter().find(|spec| spec.description.contains(".read")).unwrap();
    let cancel = AtomicBool::new(false);

    let denied = port.execute(&ToolCall {
        id: "call-denied".into(),
        name: echo.name.clone(),
        arguments: json!({"text": "hello", "extra": true}),
    }, &cancel);
    assert!(denied.is_error, "invalid arguments must fail closed");
    assert_eq!(approvals.load(Ordering::SeqCst), 0);

    let deny_factory = McpToolFactory::new(Arc::clone(&runtime));
    let deny_approval: Approver = Arc::new(|_| false);
    let deny_port = deny_factory.open(context(), deny_approval).unwrap();
    let declined = deny_port.execute(&ToolCall {
        id: "call-declined".into(),
        name: echo.name.clone(),
        arguments: json!({"text": "hello"}),
    }, &cancel);
    assert!(declined.is_error, "a declined approval must not reach the server");

    let write = port.execute(&ToolCall {
        id: "call-echo".into(),
        name: echo.name.clone(),
        arguments: json!({"text": "hello"}),
    }, &cancel);
    assert!(!write.is_error, "approved tool call should succeed: {}", write.text);
    assert!(write.text.contains("hello"));
    assert_eq!(approvals.load(Ordering::SeqCst), 1, "sensitive MCP tools require owner approval");

    let large = port.execute(&ToolCall {
        id: "call-large".into(),
        name: echo.name.clone(),
        arguments: json!({"text": "large"}),
    }, &cancel);
    assert!(!large.is_error);
    assert!(large.text.chars().count() <= 16_384 + 32, "MCP output must be bounded");

    let read_result = port.execute(&ToolCall {
        id: "call-read".into(),
        name: read.name.clone(),
        arguments: json!({"query": "status"}),
    }, &cancel);
    assert!(!read_result.is_error, "read-only MCP tool should succeed: {}", read_result.text);
    assert_eq!(approvals.load(Ordering::SeqCst), 2, "read-only tools do not prompt for elevated approval");
}
