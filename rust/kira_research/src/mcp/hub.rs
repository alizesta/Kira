//! The MCP hub: connects the servers of a `kira_mcp.json`, keeps one session per server and
//! answers tool calls. Policy stays elsewhere (`registry` filters tools, the KRP-019 broker
//! authorizes calls); the hub only owns connections.
//!
//! A server that fails to start is reported and skipped; the others keep working. A stdio server
//! that dies is not restarted silently: its calls fail until the hub is rebuilt.
use crate::mcp::config::{McpConfig, Transport};
use crate::mcp::http::{EnvLookup, HttpClient, McpPost};
use crate::mcp::protocol::McpError;
use crate::mcp::registry::{build_catalog, McpTool};
use crate::mcp::stdio::StdioClient;
use serde_json::Value;
use std::collections::BTreeMap;
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};
use std::time::Duration;

enum Conn {
    Stdio(StdioClient),
    Http(HttpClient),
}

pub struct McpHub {
    conns: BTreeMap<String, Mutex<Conn>>,
    tools: Vec<McpTool>,
    /// `(server, problem)` for every server that could not be started.
    pub failures: Vec<(String, String)>,
}

fn err_text(e: McpError) -> String {
    e.0
}

impl McpHub {
    /// Starts every configured server (initialize + tools/list, bounded by its own timeout).
    pub fn connect(
        config: &McpConfig,
        post: &Arc<dyn McpPost>,
        lookup: &EnvLookup,
        cancel: &AtomicBool,
    ) -> Self {
        let mut hub = Self {
            conns: BTreeMap::new(),
            tools: Vec::new(),
            failures: Vec::new(),
        };
        for (name, server) in &config.servers {
            let timeout = Duration::from_secs(server.timeout_secs);
            let started: Result<(Conn, Vec<Value>), McpError> = match &server.transport {
                Transport::Stdio {
                    command,
                    args,
                    env,
                    cwd,
                } => StdioClient::start(command, args, env, cwd.as_deref()).and_then(|mut c| {
                    c.initialize(timeout, cancel)?;
                    let listed = c.list_tools(timeout, cancel)?;
                    Ok((Conn::Stdio(c), listed))
                }),
                Transport::Http { url, headers_env } => {
                    let mut c =
                        HttpClient::new(post.clone(), url, headers_env.clone(), lookup.clone());
                    c.initialize(timeout, cancel).and_then(|()| {
                        let listed = c.list_tools(timeout, cancel)?;
                        Ok((Conn::Http(c), listed))
                    })
                }
            };
            match started {
                Ok((conn, listed)) => {
                    hub.tools.extend(build_catalog(server, &listed));
                    hub.conns.insert(name.clone(), Mutex::new(conn));
                }
                Err(e) => hub.failures.push((name.clone(), err_text(e))),
            }
        }
        hub
    }

    pub fn tools(&self) -> &[McpTool] {
        &self.tools
    }

    pub fn server_names(&self) -> Vec<String> {
        self.conns.keys().cloned().collect()
    }

    /// Calls one tool by the SERVER'S own tool name. `server` is the safe name used in `McpTool`.
    pub fn call_tool(
        &self,
        server: &str,
        tool: &str,
        arguments: Value,
        timeout: Duration,
        cancel: &AtomicBool,
    ) -> Result<Value, McpError> {
        let Some(slot) = self.conns.get(server) else {
            return Err(McpError("unknown server".into()));
        };
        if !self
            .tools
            .iter()
            .any(|t| t.server == server && t.name == tool)
        {
            return Err(McpError("tool is not exposed".into()));
        }
        let mut conn = slot.lock().unwrap_or_else(|p| p.into_inner());
        match &mut *conn {
            Conn::Stdio(c) => {
                if !c.alive() {
                    return Err(McpError("server process ended".into()));
                }
                c.call_tool(tool, arguments, timeout, cancel)
            }
            Conn::Http(c) => c.call_tool(tool, arguments, timeout, cancel),
        }
    }

    pub fn close(&self) {
        for slot in self.conns.values() {
            if let Conn::Stdio(c) = &mut *slot.lock().unwrap_or_else(|p| p.into_inner()) {
                c.close();
            }
        }
    }
}

impl Drop for McpHub {
    fn drop(&mut self) {
        self.close();
    }
}

#[cfg(feature = "capability")]
impl crate::mcp::capability::McpCaller for McpHub {
    fn call(
        &self,
        server: &str,
        tool: &str,
        arguments: Value,
        timeout: Duration,
        cancel: &AtomicBool,
    ) -> Result<Value, String> {
        self.call_tool(server, tool, arguments, timeout, cancel)
            .map_err(err_text)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mcp::config::parse;
    use crate::mcp::http::{McpPost, PostReply};
    use serde_json::json;
    use std::sync::atomic::Ordering;

    struct Scripted(Mutex<Vec<PostReply>>);
    impl McpPost for Scripted {
        fn post(
            &self,
            _u: &str,
            _h: &[(String, String)],
            _b: &[u8],
            _t: Duration,
            _c: &AtomicBool,
        ) -> Result<PostReply, McpError> {
            let mut r = self.0.lock().expect("lock");
            if r.is_empty() {
                return Err(McpError("no reply".into()));
            }
            Ok(r.remove(0))
        }
    }
    fn jr(id: u64, result: Value, sid: Option<&str>) -> PostReply {
        PostReply {
            status: 200,
            content_type: "application/json".into(),
            session_id: sid.map(str::to_owned),
            body: serde_json::to_vec(&json!({"jsonrpc":"2.0","id":id,"result":result}))
                .expect("ser"),
        }
    }
    fn accepted() -> PostReply {
        PostReply {
            status: 202,
            content_type: String::new(),
            session_id: None,
            body: vec![],
        }
    }
    fn env() -> EnvLookup {
        Arc::new(|_: &str| None)
    }

    #[test]
    fn http_server_connects_lists_filters_and_calls() {
        let cfg = parse(r#"{"servers":{"Notes":{"url":"https://m.example/mcp","deny":["wipe"]}}}"#);
        assert_eq!(cfg.error, "");
        let post: Arc<dyn McpPost> = Arc::new(Scripted(Mutex::new(vec![
            jr(
                1,
                json!({"protocolVersion":"2025-03-26","capabilities":{},"serverInfo":{"name":"n"}}),
                Some("sid"),
            ),
            accepted(),
            jr(
                2,
                json!({"tools":[{"name":"search"},{"name":"wipe"}]}),
                None,
            ),
            jr(3, json!({"content":[{"type":"text","text":"ok"}]}), None),
        ])));
        let cancel = AtomicBool::new(false);
        let hub = McpHub::connect(&cfg, &post, &env(), &cancel);
        assert!(hub.failures.is_empty(), "{:?}", hub.failures);
        let names: Vec<_> = hub.tools().iter().map(|t| t.name.as_str()).collect();
        assert_eq!(names, ["search"]);
        let t = Duration::from_secs(5);
        let out = hub
            .call_tool("notes", "search", json!({}), t, &cancel)
            .expect("call");
        assert_eq!(out["content"][0]["text"], "ok");
        // A denied tool and an unknown server never reach a connection.
        let denied = hub
            .call_tool("notes", "wipe", json!({}), t, &cancel)
            .unwrap_err();
        assert_eq!(denied.0, "tool is not exposed");
        let unknown = hub
            .call_tool("other", "search", json!({}), t, &cancel)
            .unwrap_err();
        assert_eq!(unknown.0, "unknown server");
    }

    #[test]
    fn a_failing_server_is_reported_and_does_not_block_the_others() {
        let cfg = parse(
            r#"{"servers":{"bad":{"url":"https://bad.example/mcp"},
                           "good":{"url":"https://good.example/mcp"}}}"#,
        );
        // BTreeMap order: "bad" first; it gets a 500 on initialize, "good" then succeeds.
        let post: Arc<dyn McpPost> = Arc::new(Scripted(Mutex::new(vec![
            PostReply {
                status: 500,
                content_type: String::new(),
                session_id: None,
                body: vec![],
            },
            jr(
                1,
                json!({"protocolVersion":"2025-03-26","capabilities":{},"serverInfo":{"name":"g"}}),
                None,
            ),
            accepted(),
            jr(2, json!({"tools":[{"name":"t"}]}), None),
        ])));
        let hub = McpHub::connect(&cfg, &post, &env(), &AtomicBool::new(false));
        assert_eq!(hub.failures.len(), 1);
        assert_eq!(hub.failures[0].0, "bad");
        assert_eq!(hub.server_names(), ["good"]);
        assert_eq!(hub.tools().len(), 1);
    }

    #[cfg(unix)]
    #[test]
    fn stdio_server_works_and_a_dead_one_fails_clearly() {
        let script = r#"read l; printf '%s\n' '{"jsonrpc":"2.0","id":1,"result":{"protocolVersion":"2025-03-26","capabilities":{},"serverInfo":{"name":"s"}}}'; read l; read l; printf '%s\n' '{"jsonrpc":"2.0","id":2,"result":{"tools":[{"name":"echo"}]}}'; read l; printf '%s\n' '{"jsonrpc":"2.0","id":3,"result":{"content":[{"type":"text","text":"pong"}]}}'; exit 0"#;
        let text = json!({"servers":{"local":{"command":"sh","args":["-c", script]}}}).to_string();
        let cfg = parse(&text);
        assert_eq!(cfg.error, "");
        let post: Arc<dyn McpPost> = Arc::new(Scripted(Mutex::new(vec![])));
        let cancel = AtomicBool::new(false);
        let hub = McpHub::connect(&cfg, &post, &env(), &cancel);
        assert!(hub.failures.is_empty(), "{:?}", hub.failures);
        let t = Duration::from_secs(5);
        let out = hub
            .call_tool("local", "echo", json!({}), t, &cancel)
            .expect("call");
        assert_eq!(out["content"][0]["text"], "pong");
        std::thread::sleep(Duration::from_millis(300));
        let err = hub
            .call_tool("local", "echo", json!({}), t, &cancel)
            .unwrap_err();
        assert_eq!(err.0, "server process ended");
        cancel.store(true, Ordering::SeqCst);
        hub.close();
    }
}
