//! Host-owned HTTP transport for MCP Streamable HTTP (JSON and SSE responses).
//!
//! The endpoint is validated through the shared outbound SSRF policy and ureq is given only the
//! pinned validated addresses. Redirects, environment proxies, local/private destinations,
//! credential-like URL parameters, oversized responses and unapproved headers are rejected.

use aone_app::mcp_client::{McpError, Transport, PROTOCOL};
use aone_app::mcp_config::ServerConfig;
use aone_app::netguard::{self, HostVerdict};
use std::net::{IpAddr, SocketAddr, ToSocketAddrs};
use serde_json::{json, Value};
use std::collections::BTreeSet;
use std::io::{self, Read};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

const MAX_RESPONSE_BYTES: usize = 3_000_000;
const MAX_HEADERS: usize = 16;
const MAX_HEADER_BYTES: usize = 8 * 1024;
const MAX_SESSION_ID: usize = 256;
const MAX_TIMEOUT: Duration = Duration::from_secs(40);

fn fail(message: &'static str) -> McpError {
    McpError(message.to_owned())
}

/// A network-policy result whose exact DNS answers are passed to ureq's resolver.
/// This keeps HTTP MCP from performing a second, unvalidated DNS lookup.
struct ValidatedTarget {
    url: String,
    host: String,
    port: u16,
    addresses: Vec<SocketAddr>,
}

fn prepare_target_with_resolver(
    endpoint: &str,
    resolver: impl FnOnce(&str, u16) -> io::Result<Vec<SocketAddr>>,
) -> Result<ValidatedTarget, McpError> {
    // MCP endpoints must be explicit HTTP(S) URLs; do not silently turn a typo into HTTPS.
    let supplied = url::Url::parse(endpoint.trim())
        .map_err(|_| fail("HTTP MCP server destination is not a valid URL"))?;
    if !matches!(supplied.scheme(), "http" | "https") {
        return Err(fail("HTTP MCP server destination must use HTTP or HTTPS"));
    }

    let cleaned = netguard::safe_url(endpoint, &[])
        .map_err(|_| fail("HTTP MCP server destination was rejected by network policy"))?;
    let verdict = netguard::check_static(&cleaned)
        .map_err(|_| fail("HTTP MCP server destination was rejected by network policy"))?;
    let host = cleaned.host.clone();
    let port = cleaned.effective_port();

    let addresses = match verdict {
        HostVerdict::LiteralAllowed => {
            let ip = host
                .parse::<IpAddr>()
                .map_err(|_| fail("HTTP MCP server destination contains an invalid IP address"))?;
            vec![SocketAddr::new(ip, port)]
        }
        HostVerdict::NeedsDns => resolver(&host, port)
            .map_err(|_| fail("HTTP MCP server destination could not be resolved"))?,
    };
    if addresses.is_empty() {
        return Err(fail("HTTP MCP server destination resolved to no addresses"));
    }

    let resolved_ips: Vec<IpAddr> = addresses.iter().map(SocketAddr::ip).collect();
    netguard::check_resolved(&resolved_ips, false)
        .map_err(|_| fail("HTTP MCP server destination resolved to a private or blocked address"))?;

    Ok(ValidatedTarget {
        url: cleaned.text,
        host,
        port,
        addresses,
    })
}

fn prepare_target(endpoint: &str) -> Result<ValidatedTarget, McpError> {
    prepare_target_with_resolver(endpoint, |host, port| {
        (host, port).to_socket_addrs().map(|addresses| addresses.collect())
    })
}

fn valid_header_name(value: &str) -> bool {
    !value.is_empty()
        && value.bytes().all(|byte| {
            byte.is_ascii_alphanumeric()
                || b"!#$%&'*+-.^_`|~".contains(&byte)
        })
}

fn valid_header_value(value: &str) -> bool {
    value.len() <= 4096
        && !value.bytes().any(|byte| byte == b'\r' || byte == b'\n' || (byte < 0x20 && byte != b'\t'))
}

fn reserved_header(name: &str) -> bool {
    matches!(
        name.to_ascii_lowercase().as_str(),
        "host"
            | "content-length"
            | "connection"
            | "content-type"
            | "accept"
            | "mcp-session-id"
            | "mcp-protocol-version"
            | "transfer-encoding"
            | "upgrade"
            | "proxy-authorization"
            | "proxy-connection"
            | "te"
            | "trailer"
            | "expect"
    )
}

fn configured_headers(server: &ServerConfig) -> Result<Vec<(String, String)>, McpError> {
    if server.headers_env.len() > MAX_HEADERS {
        return Err(fail("HTTP MCP server has too many configured headers"));
    }
    let mut total = 0usize;
    let mut seen = BTreeSet::new();
    let mut headers = Vec::with_capacity(server.headers_env.len());
    for (name, env_name) in &server.headers_env {
        if !valid_header_name(name) || reserved_header(name) || !seen.insert(name.to_ascii_lowercase()) {
            return Err(fail("HTTP MCP server has an invalid, duplicate or reserved header name"));
        }
        if env_name.is_empty() || env_name.len() > 128 {
            return Err(fail("HTTP MCP server has an invalid header environment key"));
        }
        let value = std::env::var(env_name)
            .map_err(|_| fail("HTTP MCP server header environment value is unavailable"))?;
        if !valid_header_value(&value) {
            return Err(fail("HTTP MCP server header value is invalid"));
        }
        total = total.saturating_add(name.len()).saturating_add(value.len());
        if total > MAX_HEADER_BYTES {
            return Err(fail("HTTP MCP server headers exceed the size limit"));
        }
        headers.push((name.clone(), value));
    }
    Ok(headers)
}

/// Read an HTTP response body in bounded chunks so cancellation is observed while the
/// server is still streaming (BUG-067) instead of blocking in `read_to_end`.
fn read_bounded_body<R: Read>(
    mut reader: R,
    cancel: Option<&AtomicBool>,
) -> Result<Vec<u8>, McpError> {
    let mut bytes = Vec::new();
    let mut chunk = [0u8; 8192];
    loop {
        if cancel.is_some_and(|flag| flag.load(Ordering::SeqCst)) {
            return Err(fail("request cancelled"));
        }
        match reader.read(&mut chunk) {
            Ok(0) => break,
            Ok(read) => {
                if bytes.len().saturating_add(read) > MAX_RESPONSE_BYTES {
                    return Err(fail("HTTP MCP response exceeds the size limit"));
                }
                bytes.extend_from_slice(&chunk[..read]);
            }
            Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
            Err(_) => return Err(fail("HTTP MCP response could not be read")),
        }
    }
    if cancel.is_some_and(|flag| flag.load(Ordering::SeqCst)) {
        return Err(fail("request cancelled"));
    }
    Ok(bytes)
}

fn response_value(body: &str, content_type: &str, expected_id: u64) -> Result<Value, McpError> {
    let normalized = content_type
        .split(';')
        .next()
        .unwrap_or_default()
        .trim()
        .to_ascii_lowercase();
    let value = if normalized == "application/json" {
        serde_json::from_str::<Value>(body)
            .map_err(|_| fail("HTTP MCP server returned invalid JSON"))?
    } else if normalized == "text/event-stream" {
        let mut pending = String::new();
        let mut matched = None;
        for line in body.lines().chain(std::iter::once("")) {
            if line.is_empty() {
                if !pending.is_empty() {
                    if let Ok(value) = serde_json::from_str::<Value>(&pending) {
                        if value.get("id").and_then(Value::as_u64) == Some(expected_id) {
                            matched = Some(value);
                        }
                    }
                    pending.clear();
                }
            } else if let Some(data) = line.strip_prefix("data:") {
                if !pending.is_empty() {
                    pending.push('\n');
                }
                pending.push_str(data.trim_start());
                if pending.len() > MAX_RESPONSE_BYTES {
                    return Err(fail("HTTP MCP event exceeds the size limit"));
                }
            }
        }
        matched.ok_or_else(|| fail("HTTP MCP event stream contained no matching response"))?
    } else {
        return Err(fail("HTTP MCP server returned an unsupported content type"));
    };

    if value.get("jsonrpc").and_then(Value::as_str) != Some("2.0")
        || value.get("id").and_then(Value::as_u64) != Some(expected_id)
    {
        return Err(fail("HTTP MCP server returned a mismatched JSON-RPC response"));
    }
    if value.get("error").is_some() {
        return Err(fail("HTTP MCP server returned a JSON-RPC error"));
    }
    value
        .get("result")
        .cloned()
        .ok_or_else(|| fail("HTTP MCP server response omitted its result"))
}

pub struct HttpTransport {
    url: String,
    host: String,
    port: u16,
    addresses: Vec<std::net::SocketAddr>,
    headers: Vec<(String, String)>,
    session_id: Option<String>,
    next_id: u64,
    timeout: Duration,
    closed: bool,
}

impl HttpTransport {
    pub fn connect(server: &ServerConfig) -> Result<Self, McpError> {
        if server.url.trim().is_empty() || !server.command.is_empty() {
            return Err(fail("invalid HTTP MCP server configuration"));
        }
        let timeout = Duration::from_secs(u64::from(server.timeout_secs.clamp(1, 40)))
            .min(MAX_TIMEOUT);
        let target = prepare_target(&server.url)?;
        let url = target.url;
        let host = target.host;
        let port = target.port;
        let addresses = target.addresses;
        let headers = configured_headers(server)?;
        Ok(Self {
            url,
            host,
            port,
            addresses,
            headers,
            session_id: None,
            next_id: 0,
            timeout,
            closed: false,
        })
    }

    fn agent_for(&self, timeout: Duration) -> ureq::Agent {
        let host = self.host.clone();
        let port = self.port;
        let addresses = self.addresses.clone();
        let timeout = timeout.min(self.timeout).max(Duration::from_millis(100));
        let resolver = move |netloc: &str| {
            let plain = host.eq_ignore_ascii_case(netloc);
            let host_port = format!("{host}:{port}");
            let bracketed = format!("[{host}]:{port}");
            if plain || host_port.eq_ignore_ascii_case(netloc) || bracketed.eq_ignore_ascii_case(netloc) {
                Ok(addresses.clone())
            } else {
                Err(io::Error::new(io::ErrorKind::PermissionDenied, "unvalidated MCP destination"))
            }
        };
        ureq::AgentBuilder::new()
            .redirects(0)
            .try_proxy_from_env(false)
            .timeout_connect(Duration::from_secs(8).min(timeout))
            .timeout(timeout)
            .max_idle_connections(0)
            .resolver(resolver)
            .build()
    }

    fn apply_headers<'a>(&'a self, mut request: ureq::Request) -> ureq::Request {
        request = request
            .set("Content-Type", "application/json")
            .set("Accept", "application/json, text/event-stream")
            .set("MCP-Protocol-Version", PROTOCOL);
        if let Some(session) = &self.session_id {
            request = request.set("MCP-Session-Id", session);
        }
        for (name, value) in &self.headers {
            request = request.set(name, value);
        }
        request
    }

    fn take_response(
        &mut self,
        response: ureq::Response,
        expected_id: u64,
        cancel: Option<&AtomicBool>,
    ) -> Result<Value, McpError> {
        let status = response.status();
        if status == 301 || status == 302 || status == 303 || status == 307 || status == 308 {
            return Err(fail("HTTP MCP redirects are disabled"));
        }
        if status != 200 {
            return Err(fail("HTTP MCP server returned an unexpected status"));
        }
        if let Some(session) = response.header("MCP-Session-Id") {
            if session.is_empty()
                || session.len() > MAX_SESSION_ID
                || !session.bytes().all(|byte| byte.is_ascii_graphic())
            {
                return Err(fail("HTTP MCP server returned an invalid session identifier"));
            }
            self.session_id = Some(session.to_owned());
        }
        let content_type = response.header("Content-Type").unwrap_or_default().to_owned();
        let bytes = read_bounded_body(response.into_reader(), cancel)?;
        let body = std::str::from_utf8(&bytes)
            .map_err(|_| fail("HTTP MCP response is not valid UTF-8"))?;
        response_value(body, &content_type, expected_id)
    }

    fn request_inner(
        &mut self,
        method: &str,
        params: Value,
        timeout: Duration,
        cancel: Option<&AtomicBool>,
    ) -> Result<Value, McpError> {
        if self.closed {
            return Err(fail("HTTP MCP transport is closed"));
        }
        if cancel.is_some_and(|flag| flag.load(Ordering::SeqCst)) {
            return Err(fail("request cancelled"));
        }
        self.next_id = self.next_id.saturating_add(1);
        let id = self.next_id;
        let body = serde_json::to_string(&json!({
            "jsonrpc": "2.0",
            "id": id,
            "method": method,
            "params": params
        }))
        .map_err(|_| fail("HTTP MCP request could not be encoded"))?;
        let agent = self.agent_for(timeout);
        let request = self.apply_headers(agent.post(&self.url));
        let response = match request.send_string(&body) {
            Ok(response) => response,
            Err(ureq::Error::Status(_, response)) => response,
            Err(_) => return Err(fail("HTTP MCP request failed")),
        };
        let result = self.take_response(response, id, cancel)?;
        if cancel.is_some_and(|flag| flag.load(Ordering::SeqCst)) {
            return Err(fail("request cancelled"));
        }
        Ok(result)
    }
}

impl Transport for HttpTransport {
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
        if self.closed {
            return if required { Err(fail("HTTP MCP transport is closed")) } else { Ok(()) };
        }
        let body = serde_json::to_string(&json!({
            "jsonrpc": "2.0",
            "method": method,
            "params": params
        }))
        .map_err(|_| fail("HTTP MCP notification could not be encoded"))?;
        let agent = self.agent_for(self.timeout);
        let request = self.apply_headers(agent.post(&self.url));
        let response = match request.send_string(&body) {
            Ok(response) => response,
            Err(ureq::Error::Status(_, response)) => response,
            Err(_) => return if required { Err(fail("HTTP MCP notification failed")) } else { Ok(()) },
        };
        match response.status() {
            200 | 202 | 204 => Ok(()),
            301 | 302 | 303 | 307 | 308 => Err(fail("HTTP MCP redirects are disabled")),
            _ if required => Err(fail("HTTP MCP notification was rejected")),
            _ => Ok(()),
        }
    }

    fn alive(&mut self) -> bool {
        !self.closed
    }

    fn close(&mut self) {
        if self.closed {
            return;
        }
        if self.session_id.is_some() {
            let agent = self.agent_for(self.timeout);
            let request = self.apply_headers(agent.delete(&self.url));
            let _ = request.call();
        }
        self.closed = true;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn server(url: &str) -> ServerConfig {
        ServerConfig {
            name: "remote".into(),
            command: String::new(),
            url: url.into(),
            args: Vec::new(),
            env: Default::default(),
            cwd: String::new(),
            headers_env: Default::default(),
            allow: Vec::new(),
            deny: Vec::new(),
            levels: Default::default(),
            default_level: aone_app::mcp_config::LEVEL_READ,
            timeout_secs: 5,
            max_tools: 8,
            keywords: Vec::new(),
        }
    }

    #[test]
    fn validates_and_pins_every_dns_answer_before_connecting() {
        let target = prepare_target_with_resolver("https://example.com/mcp", |host, port| {
            assert_eq!(host, "example.com");
            Ok(vec![SocketAddr::new("93.184.216.34".parse().unwrap(), port)])
        })
        .expect("a public DNS answer should be accepted");
        assert_eq!(target.host, "example.com");
        assert_eq!(target.port, 443);
        assert_eq!(target.addresses, vec![SocketAddr::new("93.184.216.34".parse().unwrap(), 443)]);

        let mixed = prepare_target_with_resolver("https://example.com/mcp", |_, port| {
            Ok(vec![
                SocketAddr::new("93.184.216.34".parse().unwrap(), port),
                SocketAddr::new("127.0.0.1".parse().unwrap(), port),
            ])
        });
        assert!(mixed.is_err(), "one private DNS answer must reject the entire destination");
    }

    #[test]
    fn rejects_sensitive_urls_unsupported_ports_and_non_http_schemes() {
        let unused_resolver = |_: &str, _: u16| -> io::Result<Vec<SocketAddr>> {
            panic!("static URL violations must be rejected before DNS resolution");
        };
        assert!(prepare_target_with_resolver(
            "https://example.com/mcp?access_token=secret-value",
            unused_resolver,
        )
        .is_err());
        assert!(prepare_target_with_resolver("https://example.com:22/mcp", unused_resolver).is_err());
        assert!(prepare_target_with_resolver("file:///etc/passwd", unused_resolver).is_err());
    }

    #[test]
    fn rejects_private_and_local_http_destinations_before_connecting() {
        assert!(HttpTransport::connect(&server("http://127.0.0.1:8080/mcp")).is_err());
        assert!(HttpTransport::connect(&server("http://localhost:8080/mcp")).is_err());
        assert!(HttpTransport::connect(&server("http://192.168.1.5:8080/mcp")).is_err());
    }

    #[test]
    fn rejects_header_injection_and_reserved_headers() {
        assert!(!valid_header_name("Bad Header"));
        assert!(!valid_header_name("X-Test\r\nInjected"));
        assert!(!valid_header_value("secret\r\nInjected: yes"));
        assert!(reserved_header("MCP-Session-Id"));
        assert!(!reserved_header("Authorization"));
    }

    #[test]
    fn parses_json_and_sse_json_rpc_responses() {
        let json_body = r#"{"jsonrpc":"2.0","id":7,"result":{"ok":true}}"#;
        let parsed = response_value(json_body, "application/json", 7)
            .expect("valid JSON-RPC response must parse");
        assert_eq!(parsed["ok"], true);
        let sse_body = "event: message\ndata: {\"jsonrpc\":\"2.0\",\"id\":7,\"result\":{\"ok\":true}}\n\n";
        let parsed = response_value(sse_body, "text/event-stream", 7)
            .expect("valid SSE JSON-RPC response must parse");
        assert_eq!(parsed["ok"], true);
    }

    #[test]
    fn rejects_mismatched_and_oversized_protocol_responses() {
        assert!(response_value(
            r#"{"jsonrpc":"2.0","id":8,"result":{}}"#,
            "application/json",
            7
        ).is_err());
        assert!(response_value(
            r#"{"jsonrpc":"1.0","id":7,"result":{}}"#,
            "application/json",
            7
        ).is_err());
    }

    struct CancelAfterFirstChunk {
        cancel: std::sync::Arc<AtomicBool>,
    }

    impl Read for CancelAfterFirstChunk {
        fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
            if self.cancel.load(Ordering::SeqCst) {
                return Ok(0);
            }
            let payload = b"partial-response-";
            let count = payload.len().min(buf.len());
            buf[..count].copy_from_slice(&payload[..count]);
            self.cancel.store(true, Ordering::SeqCst);
            Ok(count)
        }
    }

    #[test]
    fn bounded_body_reader_observes_cancellation_between_chunks() {
        let cancel = std::sync::Arc::new(AtomicBool::new(false));
        let error = read_bounded_body(
            CancelAfterFirstChunk {
                cancel: cancel.clone(),
            },
            Some(&cancel),
        )
        .unwrap_err();
        assert_eq!(error.0, "request cancelled");

        let bytes = read_bounded_body(&b"{\"ok\":true}"[..], None)
            .expect("bounded body reader must read an in-memory source");
        assert_eq!(bytes, b"{\"ok\":true}");
    }

    #[test]
    fn bounded_body_reader_rejects_oversized_streams() {
        struct Endless;
        impl Read for Endless {
            fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
                buf.fill(b'x');
                Ok(buf.len())
            }
        }
        let error = read_bounded_body(Endless, None).unwrap_err();
        assert_eq!(error.0, "HTTP MCP response exceeds the size limit");
    }
}
