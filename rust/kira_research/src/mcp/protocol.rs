//! JSON-RPC 2.0 / MCP message rules (port of the protocol half of `kira/mcp/client.py`).
//!
//! Security rules kept here:
//! * every request the SERVER sends to us (sampling, roots, elicitation, ...) is refused with
//!   `-32601`, so a server can never reach a model or the disk through us; only `ping` is answered;
//! * the child process gets ONLY the variables written in `kira_mcp.json` plus a short list of
//!   system variables (`child_env`), never Kira's own environment (API keys);
//! * a header value is read from the environment variable the user named, and a value that could
//!   inject another header is dropped;
//! * a server's text is data: bounds on line size, tool count and pagination are enforced here.
use crate::mcp::config::is_env_name;
use serde_json::{json, Value};
use std::collections::{BTreeMap, HashSet};
use std::fmt;

pub const PROTOCOL: &str = "2025-03-26";
pub const MAX_LINE: usize = 4_000_000;
pub const MAX_TOOLS: usize = 200;
pub const MAX_PAGES: usize = 10;
const MAX_ERROR_CHARS: usize = 300;
pub const SYSTEM_ENV: [&str; 18] = [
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
    "USERNAME",
];

/// A failure whose message is safe to show to the user.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct McpError(pub String);

impl fmt::Display for McpError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for McpError {}

fn err<T>(message: &str) -> Result<T, McpError> {
    Err(McpError(message.to_owned()))
}

// ---------------------------------------------------------------- outgoing messages
pub fn request(id: u64, method: &str, params: Value) -> Value {
    json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params})
}

pub fn notification(method: &str, params: Value) -> Value {
    json!({"jsonrpc": "2.0", "method": method, "params": params})
}

pub fn cancelled(request_id: u64, reason: &str) -> Value {
    notification(
        "notifications/cancelled",
        json!({"requestId": request_id, "reason": reason}),
    )
}

pub fn initialize_params() -> Value {
    json!({
        "protocolVersion": PROTOCOL,
        "capabilities": {},
        "clientInfo": {"name": "kira", "version": "1"},
    })
}

/// One line for a stdio transport: compact JSON and a newline.
pub fn to_line(message: &Value) -> Result<Vec<u8>, McpError> {
    let mut bytes =
        serde_json::to_vec(message).map_err(|_| McpError("message cannot be encoded".into()))?;
    if bytes.len() >= MAX_LINE {
        return err("message exceeds the size limit");
    }
    bytes.push(b'\n');
    Ok(bytes)
}

// ---------------------------------------------------------------- incoming messages
/// What to do with one message that arrived from the server.
#[derive(Clone, Debug, PartialEq)]
pub enum Incoming {
    /// Answer for a pending request of ours.
    Response {
        id: u64,
        outcome: Result<Value, String>,
    },
    /// The server asked something of us: send `reply` back (it refuses, or answers `ping`).
    Reply(Value),
    /// A notification, a log line, or something unusable.
    Ignore,
}

/// One stdout line of a stdio server. Anything that is not a JSON object (a server may log on
/// stdout) or exceeds the line limit is ignored.
pub fn parse_line(line: &[u8]) -> Option<Value> {
    if line.len() > MAX_LINE {
        return None;
    }
    let value: Value = serde_json::from_str(&String::from_utf8_lossy(line)).ok()?;
    value.is_object().then_some(value)
}

fn error_text(error: &Value) -> String {
    let text = match error {
        Value::Object(map) => match map.get("message") {
            Some(Value::String(s)) => s.clone(),
            Some(_) | None => "error".to_owned(),
        },
        Value::String(s) => s.clone(),
        other => other.to_string(),
    };
    text.chars().take(MAX_ERROR_CHARS).collect()
}

fn reply_id(msg: &Value) -> Option<Value> {
    match msg.get("id") {
        Some(id @ (Value::Number(_) | Value::String(_))) => Some(id.clone()),
        _ => None,
    }
}

pub fn classify(msg: &Value) -> Incoming {
    let Some(map) = msg.as_object() else {
        return Incoming::Ignore;
    };
    let numeric_id = map.get("id").and_then(Value::as_u64);
    if map.get("jsonrpc").and_then(Value::as_str) != Some("2.0") {
        return match numeric_id {
            Some(id) => Incoming::Response {
                id,
                outcome: Err("invalid JSON-RPC version".into()),
            },
            None => Incoming::Ignore,
        };
    }
    if let Some(method) = map.get("method") {
        let Some(id) = reply_id(msg) else {
            return Incoming::Ignore; // a notification needs no answer
        };
        return Incoming::Reply(if method.as_str() == Some("ping") {
            json!({"jsonrpc": "2.0", "id": id, "result": {}})
        } else {
            json!({"jsonrpc": "2.0", "id": id,
                   "error": {"code": -32601, "message": "not supported by this client"}})
        });
    }
    let Some(id) = numeric_id else {
        return Incoming::Ignore;
    };
    let (has_error, has_result) = (map.contains_key("error"), map.contains_key("result"));
    let outcome = match (has_error, has_result) {
        (true, false) => Err(error_text(&map["error"])),
        (false, true) => Ok(map["result"].clone()),
        _ => Err("malformed JSON-RPC response".into()),
    };
    Incoming::Response { id, outcome }
}

/// Envelope check for a transport that returns the answer directly (HTTP): the answer must carry
/// our id and exactly one of `result` / `error`.
pub fn response_result(msg: &Value, expected_id: u64) -> Result<Value, McpError> {
    let valid = msg.get("jsonrpc").and_then(Value::as_str) == Some("2.0")
        && msg.get("id").and_then(Value::as_u64) == Some(expected_id);
    if !valid {
        return err("invalid JSON-RPC response envelope");
    }
    match (msg.get("error"), msg.get("result")) {
        (Some(e), _) => Err(McpError(error_text(e))),
        (None, Some(result)) => Ok(result.clone()),
        (None, None) => err("JSON-RPC response has neither result nor error"),
    }
}

// ---------------------------------------------------------------- initialize / tools
/// Checks the `initialize` answer and returns `serverInfo`.
pub fn validate_initialize(result: &Value) -> Result<Value, McpError> {
    let Some(map) = result.as_object() else {
        return err("initialize returned a malformed result");
    };
    if map.get("protocolVersion").and_then(Value::as_str) != Some(PROTOCOL) {
        return err("server selected an unsupported MCP protocol version");
    }
    match (map.get("capabilities"), map.get("serverInfo")) {
        (Some(Value::Object(_)), Some(info @ Value::Object(_))) => Ok(info.clone()),
        _ => err("initialize returned malformed capabilities or serverInfo"),
    }
}

/// Collects `tools/list` pages: bounded pages, bounded tool count, strict cursors.
#[derive(Debug, Default)]
pub struct ToolsPager {
    tools: Vec<Value>,
    cursor: Option<String>,
    seen: HashSet<String>,
    pages: usize,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PageStep {
    More,
    Done,
}

impl ToolsPager {
    pub fn new() -> Self {
        Self::default()
    }

    /// Parameters of the next `tools/list` request.
    pub fn params(&self) -> Value {
        match &self.cursor {
            Some(c) => json!({"cursor": c}),
            None => json!({}),
        }
    }

    pub fn accept(&mut self, result: &Value) -> Result<PageStep, McpError> {
        let Some(Value::Array(page)) = result.get("tools") else {
            return err("tools/list returned a malformed tools collection");
        };
        let well_formed = page.iter().all(|t| {
            t.get("name")
                .and_then(Value::as_str)
                .is_some_and(|n| !n.trim().is_empty())
        });
        if !well_formed {
            return err("tools/list returned a malformed tool definition");
        }
        self.tools.extend(page.iter().cloned());
        self.pages += 1;
        let next = match result.get("nextCursor") {
            None | Some(Value::Null) => None,
            Some(Value::String(s)) if !s.trim().is_empty() => Some(s.clone()),
            Some(_) => return err("tools/list returned an invalid pagination cursor"),
        };
        let Some(next) = next else {
            return Ok(PageStep::Done);
        };
        if self.tools.len() >= MAX_TOOLS {
            return Ok(PageStep::Done);
        }
        if !self.seen.insert(next.clone()) {
            return err("tools/list repeated a pagination cursor");
        }
        if self.pages >= MAX_PAGES {
            return err("tools/list exceeded the pagination limit");
        }
        self.cursor = Some(next);
        Ok(PageStep::More)
    }

    pub fn finish(mut self) -> Vec<Value> {
        self.tools.truncate(MAX_TOOLS);
        self.tools
    }
}

/// `tools/call` answer: an object whose `content` (when present) is a list of objects.
pub fn validate_call_result(result: &Value) -> Result<&Value, McpError> {
    if !result.is_object() {
        return err("tools/call returned a malformed result");
    }
    match result.get("content") {
        None => Ok(result),
        Some(Value::Array(items)) if items.iter().all(Value::is_object) => Ok(result),
        Some(_) => err("tools/call returned malformed content"),
    }
}

// ---------------------------------------------------------------- environment and headers
/// Environment of a stdio child: the system variables listed in `SYSTEM_ENV` that exist, plus the
/// variables the user wrote in `kira_mcp.json`. Nothing else of Kira's environment is passed on.
pub fn child_env(
    lookup: &dyn Fn(&str) -> Option<String>,
    extra: &BTreeMap<String, String>,
) -> BTreeMap<String, String> {
    let mut env: BTreeMap<String, String> = SYSTEM_ENV
        .iter()
        .filter_map(|k| lookup(k).map(|v| ((*k).to_owned(), v)))
        .collect();
    for (k, v) in extra {
        if is_env_name(k) {
            env.insert(k.clone(), v.clone());
        }
    }
    env
}

fn header_safe(name: &str, value: &str) -> bool {
    !name.is_empty()
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"!#$%&'*+-.^_`|~".contains(&b))
        && !value.bytes().any(|b| b == b'\r' || b == b'\n' || b == 0)
}

/// Headers for an HTTP request: the fixed protocol headers, then every configured header whose
/// environment variable exists and is non-empty (read now, never stored).
pub fn http_headers(
    headers_env: &BTreeMap<String, String>,
    lookup: &dyn Fn(&str) -> Option<String>,
    session_id: Option<&str>,
    initialized: bool,
) -> Vec<(String, String)> {
    let mut out = vec![
        ("Content-Type".to_owned(), "application/json".to_owned()),
        (
            "Accept".to_owned(),
            "application/json, text/event-stream".to_owned(),
        ),
    ];
    for (header, env_name) in headers_env {
        if !is_env_name(env_name) {
            continue;
        }
        if let Some(value) = lookup(env_name).filter(|v| !v.is_empty()) {
            if header_safe(header, &value) {
                out.push((header.clone(), value));
            }
        }
    }
    if let Some(sid) = session_id.filter(|s| header_safe("Mcp-Session-Id", s) && !s.is_empty()) {
        out.push(("Mcp-Session-Id".to_owned(), sid.to_owned()));
    }
    if initialized {
        out.push(("MCP-Protocol-Version".to_owned(), PROTOCOL.to_owned()));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lookup_from(
        pairs: &'static [(&'static str, &'static str)],
    ) -> impl Fn(&str) -> Option<String> {
        move |k| {
            pairs
                .iter()
                .find(|(n, _)| *n == k)
                .map(|(_, v)| (*v).to_owned())
        }
    }

    #[test]
    fn outgoing_messages_have_the_expected_shape() {
        let r = request(7, "tools/list", json!({}));
        assert_eq!(r["jsonrpc"], "2.0");
        assert_eq!(r["id"], 7);
        assert!(notification("x", json!({})).get("id").is_none());
        assert_eq!(cancelled(3, "timeout")["params"]["requestId"], 3);
        let line = to_line(&r).expect("encodes");
        assert_eq!(line.last(), Some(&b'\n'));
        assert_eq!(line.iter().filter(|b| **b == b'\n').count(), 1);
        let huge = json!({"x": "a".repeat(MAX_LINE)});
        assert!(to_line(&huge).is_err());
    }

    #[test]
    fn server_requests_are_refused_except_ping() {
        for method in [
            "sampling/createMessage",
            "roots/list",
            "elicitation/create",
            "anything",
        ] {
            let msg = json!({"jsonrpc": "2.0", "id": 5, "method": method, "params": {}});
            match classify(&msg) {
                Incoming::Reply(reply) => {
                    assert_eq!(reply["id"], 5);
                    assert_eq!(reply["error"]["code"], -32601, "{method}");
                    assert!(reply.get("result").is_none());
                }
                other => panic!("{method}: {other:?}"),
            }
        }
        let ping = json!({"jsonrpc": "2.0", "id": "p1", "method": "ping"});
        assert_eq!(
            classify(&ping),
            Incoming::Reply(json!({"jsonrpc": "2.0", "id": "p1", "result": {}}))
        );
        // Notifications and requests without a usable id get no answer.
        for msg in [
            json!({"jsonrpc": "2.0", "method": "notifications/message"}),
            json!({"jsonrpc": "2.0", "id": null, "method": "roots/list"}),
            json!({"jsonrpc": "2.0", "id": {"a": 1}, "method": "roots/list"}),
        ] {
            assert_eq!(classify(&msg), Incoming::Ignore);
        }
    }

    #[test]
    fn responses_are_matched_and_validated() {
        let ok = json!({"jsonrpc": "2.0", "id": 2, "result": {"a": 1}});
        assert_eq!(
            classify(&ok),
            Incoming::Response {
                id: 2,
                outcome: Ok(json!({"a": 1}))
            }
        );
        let failed =
            json!({"jsonrpc": "2.0", "id": 2, "error": {"code": 1, "message": "x".repeat(900)}});
        match classify(&failed) {
            Incoming::Response {
                outcome: Err(text), ..
            } => assert_eq!(text.chars().count(), MAX_ERROR_CHARS),
            other => panic!("{other:?}"),
        }
        for bad in [
            json!({"jsonrpc": "2.0", "id": 2}),
            json!({"jsonrpc": "2.0", "id": 2, "result": 1, "error": {}}),
        ] {
            assert_eq!(
                classify(&bad),
                Incoming::Response {
                    id: 2,
                    outcome: Err("malformed JSON-RPC response".into())
                }
            );
        }
        let wrong_version = json!({"jsonrpc": "1.0", "id": 4, "result": {}});
        assert_eq!(
            classify(&wrong_version),
            Incoming::Response {
                id: 4,
                outcome: Err("invalid JSON-RPC version".into())
            }
        );
        assert_eq!(
            classify(&json!({"jsonrpc": "2.0", "id": "s", "result": {}})),
            Incoming::Ignore
        );
        assert_eq!(classify(&json!([1, 2])), Incoming::Ignore);
    }

    #[test]
    fn stdout_noise_is_ignored() {
        assert!(parse_line(b"starting server on port 9\n").is_none());
        assert!(parse_line(b"[1,2]").is_none());
        assert!(parse_line(b"\xff\xfe{").is_none());
        assert!(parse_line(&vec![b' '; MAX_LINE + 1]).is_none());
        assert!(parse_line(br#"{"jsonrpc":"2.0","id":1,"result":{}}"#).is_some());
    }

    #[test]
    fn direct_answers_need_our_id_and_exactly_one_outcome() {
        let good = json!({"jsonrpc": "2.0", "id": 9, "result": {"ok": true}});
        assert_eq!(response_result(&good, 9).expect("ok"), json!({"ok": true}));
        assert!(response_result(&good, 10).is_err());
        assert!(response_result(&json!({"jsonrpc": "2.0", "id": 9}), 9).is_err());
        let failed = json!({"jsonrpc": "2.0", "id": 9, "error": {"message": "denied"}});
        assert_eq!(response_result(&failed, 9).unwrap_err().0, "denied");
        assert!(response_result(&json!({"id": 9, "result": {}}), 9).is_err());
    }

    #[test]
    fn initialize_is_validated() {
        let good =
            json!({"protocolVersion": PROTOCOL, "capabilities": {}, "serverInfo": {"name": "s"}});
        assert_eq!(
            validate_initialize(&good).expect("ok"),
            json!({"name": "s"})
        );
        for bad in [
            json!("x"),
            json!({"protocolVersion": "1999-01-01", "capabilities": {}, "serverInfo": {}}),
            json!({"protocolVersion": PROTOCOL, "capabilities": [], "serverInfo": {}}),
            json!({"protocolVersion": PROTOCOL, "capabilities": {}}),
        ] {
            assert!(validate_initialize(&bad).is_err(), "{bad}");
        }
        assert_eq!(initialize_params()["capabilities"], json!({}));
    }

    fn page(names: &[&str], next: Option<&str>) -> Value {
        let tools: Vec<Value> = names.iter().map(|n| json!({"name": n})).collect();
        match next {
            Some(c) => json!({"tools": tools, "nextCursor": c}),
            None => json!({"tools": tools}),
        }
    }

    #[test]
    fn tool_pages_are_collected_in_order() {
        let mut pager = ToolsPager::new();
        assert_eq!(pager.params(), json!({}));
        assert_eq!(
            pager.accept(&page(&["a", "b"], Some("c1"))).expect("page"),
            PageStep::More
        );
        assert_eq!(pager.params(), json!({"cursor": "c1"}));
        assert_eq!(
            pager.accept(&page(&["c"], None)).expect("page"),
            PageStep::Done
        );
        let names: Vec<String> = pager
            .finish()
            .iter()
            .map(|t| t["name"].as_str().unwrap_or_default().to_owned())
            .collect();
        assert_eq!(names, vec!["a", "b", "c"]);
    }

    #[test]
    fn tool_paging_is_strict() {
        let mut p = ToolsPager::new();
        assert!(p.accept(&json!({"tools": "nope"})).is_err());
        assert!(p.accept(&json!({"tools": [{"name": " "}]})).is_err());
        assert!(p.accept(&json!({"tools": [{"nm": "x"}]})).is_err());
        assert!(p.accept(&json!({"tools": [], "nextCursor": 5})).is_err());
        assert!(p.accept(&json!({"tools": [], "nextCursor": "  "})).is_err());

        let mut p = ToolsPager::new();
        assert_eq!(
            p.accept(&page(&["a"], Some("same"))).expect("page"),
            PageStep::More
        );
        assert_eq!(
            p.accept(&page(&["b"], Some("same"))).unwrap_err().0,
            "tools/list repeated a pagination cursor"
        );

        // Ten pages that all promise another one exceed the limit.
        let mut p = ToolsPager::new();
        let mut last = Ok(PageStep::More);
        for i in 0..MAX_PAGES {
            last = p.accept(&page(&["t"], Some(&format!("c{i}"))));
        }
        assert_eq!(
            last.unwrap_err().0,
            "tools/list exceeded the pagination limit"
        );
    }

    #[test]
    fn tool_count_is_bounded() {
        let names: Vec<String> = (0..150).map(|i| format!("t{i}")).collect();
        let refs: Vec<&str> = names.iter().map(String::as_str).collect();
        let mut p = ToolsPager::new();
        assert_eq!(
            p.accept(&page(&refs, Some("n1"))).expect("page"),
            PageStep::More
        );
        assert_eq!(
            p.accept(&page(&refs, Some("n2"))).expect("page"),
            PageStep::Done
        );
        assert_eq!(p.finish().len(), MAX_TOOLS);
    }

    #[test]
    fn call_results_are_validated() {
        assert!(validate_call_result(&json!({"content": [{"type": "text"}]})).is_ok());
        assert!(validate_call_result(&json!({"isError": true})).is_ok());
        assert!(validate_call_result(&json!([1])).is_err());
        assert!(validate_call_result(&json!({"content": "text"})).is_err());
        assert!(validate_call_result(&json!({"content": [1]})).is_err());
    }

    #[test]
    fn child_environment_never_inherits_kira_secrets() {
        let lookup = lookup_from(&[
            ("PATH", "/bin"),
            ("HOME", "/h"),
            ("OPENAI_API_KEY", "sk-secret"),
            ("KIRA_TOKEN", "t"),
        ]);
        let mut extra = BTreeMap::new();
        extra.insert("NOTES_DIR".to_owned(), "/n".to_owned());
        extra.insert("bad name".to_owned(), "x".to_owned());
        let env = child_env(&lookup, &extra);
        let keys: Vec<&str> = env.keys().map(String::as_str).collect();
        assert_eq!(keys, vec!["HOME", "NOTES_DIR", "PATH"]);
    }

    #[test]
    fn http_headers_read_named_variables_and_refuse_injection() {
        let lookup = lookup_from(&[
            ("MCP_TOKEN", "Bearer abc"),
            ("EVIL", "x\r\nX-Admin: 1"),
            ("EMPTY", ""),
        ]);
        let mut map = BTreeMap::new();
        map.insert("Authorization".to_owned(), "MCP_TOKEN".to_owned());
        map.insert("X-Evil".to_owned(), "EVIL".to_owned());
        map.insert("X-Empty".to_owned(), "EMPTY".to_owned());
        map.insert("X-Missing".to_owned(), "NOT_SET".to_owned());
        map.insert("Bad Header".to_owned(), "MCP_TOKEN".to_owned());
        map.insert("X-Bad-Env".to_owned(), "has space".to_owned());
        let headers = http_headers(&map, &lookup, Some("sess-1"), true);
        let names: Vec<&str> = headers.iter().map(|(n, _)| n.as_str()).collect();
        assert_eq!(
            names,
            vec![
                "Content-Type",
                "Accept",
                "Authorization",
                "Mcp-Session-Id",
                "MCP-Protocol-Version"
            ]
        );
        let bare = http_headers(&BTreeMap::new(), &lookup, Some("a\nb"), false);
        assert_eq!(bare.len(), 2);
    }
}
