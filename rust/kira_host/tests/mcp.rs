use kira_host::bootstrap::{Host, HostConfig};
use serde_json::{json, Value};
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
    assert_eq!(server(&list, "remote")["status"], "unsupported", "{list}");
    assert_eq!(server(&list, "broken")["status"], "failed", "{list}");
    assert_eq!(list["payload"]["runtime_state"], "running", "{list}");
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
    assert_eq!(list["payload"]["runtime_state"], "not_connected", "{list}");
    assert_eq!(list["payload"]["servers"], json!([]), "{list}");
    h.close();
    rt.shutdown();
}
