//! Streamable-HTTP MCP client over a port (no sockets here).
//!
//! The adapter behind [`McpPost`] must send exactly one POST, follow no redirects, send no
//! cookies, connect only to an address validated by the safe network policy, and cap the body at
//! `sse::MAX_STREAM`. This module decides what the answer means.
use crate::mcp::protocol::{
    self, http_headers, initialize_params, response_result, validate_call_result,
    validate_initialize, McpError, PageStep, ToolsPager,
};
use crate::mcp::sse::SseDecoder;
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

/// Reads a configured environment variable (injectable for tests).
pub type EnvLookup = Arc<dyn Fn(&str) -> Option<String> + Send + Sync>;

/// One HTTP answer, already read completely and bounded by the adapter.
pub struct PostReply {
    pub status: u16,
    pub content_type: String,
    pub session_id: Option<String>,
    pub body: Vec<u8>,
}

pub trait McpPost: Send + Sync {
    fn post(
        &self,
        url: &str,
        headers: &[(String, String)],
        body: &[u8],
        timeout: Duration,
        cancel: &AtomicBool,
    ) -> Result<PostReply, McpError>;
}

fn fail<T>(m: &str) -> Result<T, McpError> {
    Err(McpError(m.to_owned()))
}

pub struct HttpClient {
    port: Arc<dyn McpPost>,
    url: String,
    headers_env: BTreeMap<String, String>,
    lookup: EnvLookup,
    session: Mutex<Option<String>>,
    initialized: AtomicBool,
    next_id: AtomicU64,
    pub server_info: Value,
}

impl HttpClient {
    pub fn new(
        port: Arc<dyn McpPost>,
        url: &str,
        headers_env: BTreeMap<String, String>,
        lookup: EnvLookup,
    ) -> Self {
        Self {
            port,
            url: url.to_owned(),
            headers_env,
            lookup,
            session: Mutex::new(None),
            initialized: AtomicBool::new(false),
            next_id: AtomicU64::new(1),
            server_info: Value::Null,
        }
    }

    fn session(&self) -> Option<String> {
        self.session
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .clone()
    }

    fn send(
        &self,
        message: &Value,
        timeout: Duration,
        cancel: &AtomicBool,
    ) -> Result<PostReply, McpError> {
        if cancel.load(Ordering::SeqCst) {
            return fail("cancelled");
        }
        let headers = http_headers(
            &self.headers_env,
            self.lookup.as_ref(),
            self.session().as_deref(),
            self.initialized.load(Ordering::SeqCst),
        );
        let body = protocol::to_line(message)?;
        let reply = self
            .port
            .post(&self.url, &headers, &body, timeout, cancel)?;
        if cancel.load(Ordering::SeqCst) {
            return fail("cancelled");
        }
        if let Some(sid) = reply.session_id.as_ref().filter(|s| !s.is_empty()) {
            *self.session.lock().unwrap_or_else(|p| p.into_inner()) = Some(sid.clone());
        }
        Ok(reply)
    }

    pub fn request(
        &self,
        method: &str,
        params: Value,
        timeout: Duration,
        cancel: &AtomicBool,
    ) -> Result<Value, McpError> {
        let id = self.next_id.fetch_add(1, Ordering::SeqCst);
        let reply = self.send(&protocol::request(id, method, params), timeout, cancel)?;
        match reply.status {
            200 => {}
            404 if self.session().is_some() => return fail("server session expired"),
            401 | 403 => return fail("server refused the credentials"),
            _ => return fail("server answered with an error status"),
        }
        let ctype = reply.content_type.to_ascii_lowercase();
        if ctype.starts_with("application/json") {
            let msg: Value = serde_json::from_slice(&reply.body)
                .map_err(|_| McpError("server answer is not JSON".into()))?;
            return response_result(&msg, id);
        }
        if ctype.starts_with("text/event-stream") {
            let mut decoder = SseDecoder::new();
            for msg in decoder.feed(&reply.body)? {
                // Requests the server puts into the stream are never answered or executed.
                if msg.get("method").is_none() && msg.get("id").and_then(Value::as_u64) == Some(id)
                {
                    return response_result(&msg, id);
                }
            }
            return fail("event stream ended without an answer");
        }
        fail("unsupported answer content type")
    }

    pub fn notify(
        &self,
        method: &str,
        params: Value,
        timeout: Duration,
        cancel: &AtomicBool,
    ) -> Result<(), McpError> {
        let reply = self.send(&protocol::notification(method, params), timeout, cancel)?;
        if matches!(reply.status, 200 | 202 | 204) {
            Ok(())
        } else {
            fail("server rejected the notification")
        }
    }

    pub fn initialize(&mut self, timeout: Duration, cancel: &AtomicBool) -> Result<(), McpError> {
        let result = self.request("initialize", initialize_params(), timeout, cancel)?;
        self.server_info = validate_initialize(&result)?;
        self.initialized.store(true, Ordering::SeqCst);
        self.notify("notifications/initialized", json!({}), timeout, cancel)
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
}

#[cfg(test)]
mod tests {
    use super::*;
    type Seen = Vec<(Vec<(String, String)>, Value)>;
    struct Fake {
        replies: Mutex<Vec<PostReply>>,
        seen: Mutex<Seen>,
    }
    impl McpPost for Fake {
        fn post(
            &self,
            _url: &str,
            headers: &[(String, String)],
            body: &[u8],
            _t: Duration,
            _c: &AtomicBool,
        ) -> Result<PostReply, McpError> {
            let msg: Value = serde_json::from_slice(body).expect("json");
            self.seen
                .lock()
                .expect("lock")
                .push((headers.to_vec(), msg));
            let mut r = self.replies.lock().expect("lock");
            if r.is_empty() {
                return fail("no reply");
            }
            Ok(r.remove(0))
        }
    }

    fn json_reply(status: u16, sid: Option<&str>, v: Value) -> PostReply {
        PostReply {
            status,
            content_type: "application/json; charset=utf-8".into(),
            session_id: sid.map(str::to_owned),
            body: serde_json::to_vec(&v).expect("ser"),
        }
    }
    fn empty(status: u16) -> PostReply {
        PostReply {
            status,
            content_type: String::new(),
            session_id: None,
            body: vec![],
        }
    }
    fn fake(replies: Vec<PostReply>) -> Arc<Fake> {
        Arc::new(Fake {
            replies: Mutex::new(replies),
            seen: Mutex::new(vec![]),
        })
    }
    const T: Duration = Duration::from_secs(5);
    fn no_env(_: &str) -> Option<String> {
        None
    }
    fn token_env(k: &str) -> Option<String> {
        (k == "TOK").then(|| "secret".to_owned())
    }
    fn init_reply() -> PostReply {
        json_reply(
            200,
            Some("sess-1"),
            json!({"jsonrpc":"2.0","id":1,"result":{"protocolVersion":"2025-03-26",
                "capabilities":{},"serverInfo":{"name":"h"}}}),
        )
    }

    #[test]
    fn session_and_version_headers_follow_the_handshake() {
        let port = fake(vec![
            init_reply(),
            empty(202),
            json_reply(
                200,
                None,
                json!({"jsonrpc":"2.0","id":2,"result":{"tools":[{"name":"t"}]}}),
            ),
        ]);
        let mut envs = BTreeMap::new();
        envs.insert("Authorization".to_owned(), "TOK".to_owned());
        let mut c = HttpClient::new(
            port.clone(),
            "https://m.example/mcp",
            envs,
            Arc::new(token_env),
        );
        let cancel = AtomicBool::new(false);
        c.initialize(T, &cancel).expect("init");
        assert_eq!(c.list_tools(T, &cancel).expect("tools").len(), 1);
        let seen = port.seen.lock().expect("lock");
        let has = |i: usize, name: &str| seen[i].0.iter().any(|(k, _)| k == name);
        assert!(!has(0, "Mcp-Session-Id") && !has(0, "MCP-Protocol-Version"));
        assert!(has(0, "Authorization"));
        assert!(has(1, "Mcp-Session-Id") && has(1, "MCP-Protocol-Version"));
        assert!(has(2, "Mcp-Session-Id"));
    }

    #[test]
    fn event_stream_answer_is_matched_by_id_and_server_requests_are_ignored() {
        let body =
            b"data: {\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"sampling/createMessage\"}\n\n\
data: {\"jsonrpc\":\"2.0\",\"id\":9,\"result\":{}}\n\n\
data: {\"jsonrpc\":\"2.0\",\"id\":1,\"result\":{\"ok\":true}}\n\n"
                .to_vec();
        let port = fake(vec![PostReply {
            status: 200,
            content_type: "text/event-stream".into(),
            session_id: None,
            body,
        }]);
        let c = HttpClient::new(
            port.clone(),
            "https://m.example/mcp",
            BTreeMap::new(),
            Arc::new(no_env),
        );
        let r = c
            .request("x", json!({}), T, &AtomicBool::new(false))
            .expect("answer");
        assert_eq!(r["ok"], true);
    }

    #[test]
    fn bad_answers_are_refused() {
        let cancel = AtomicBool::new(false);
        let run = |reply: PostReply| {
            let port = fake(vec![reply]);
            let c = HttpClient::new(
                port.clone(),
                "https://m.example/mcp",
                BTreeMap::new(),
                Arc::new(no_env),
            );
            c.request("x", json!({}), T, &cancel).unwrap_err().0
        };
        assert!(run(empty(500)).contains("error status"));
        assert!(run(empty(401)).contains("credentials"));
        assert!(run(PostReply {
            status: 200,
            content_type: "text/html".into(),
            session_id: None,
            body: b"<html>".to_vec()
        })
        .contains("content type"));
        assert!(run(json_reply(
            200,
            None,
            json!({"jsonrpc":"2.0","id":77,"result":{}})
        ))
        .contains("envelope"));
        assert!(run(PostReply {
            status: 200,
            content_type: "text/event-stream".into(),
            session_id: None,
            body: b"data: {\"jsonrpc\":\"2.0\",\"id\":5,\"result\":{}}\n\n".to_vec()
        })
        .contains("without an answer"));
    }

    #[test]
    fn cancel_stops_before_any_request_and_expired_session_is_reported() {
        let port = fake(vec![init_reply(), empty(202), empty(404)]);
        let mut c = HttpClient::new(
            port.clone(),
            "https://m.example/mcp",
            BTreeMap::new(),
            Arc::new(no_env),
        );
        let cancel = AtomicBool::new(false);
        c.initialize(T, &cancel).expect("init");
        let err = c.request("ping", json!({}), T, &cancel).unwrap_err();
        assert_eq!(err.0, "server session expired");
        cancel.store(true, Ordering::SeqCst);
        let before = port.seen.lock().expect("lock").len();
        assert_eq!(
            c.request("ping", json!({}), T, &cancel).unwrap_err().0,
            "cancelled"
        );
        assert_eq!(port.seen.lock().expect("lock").len(), before);
    }
}
