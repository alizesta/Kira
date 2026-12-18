use kira_chat::context::Message;
use kira_chat::gateway::ToolCall;
use kira_chat::retry::ProviderError;
use std::io::{self, BufRead};
use std::net::{IpAddr, Ipv4Addr, SocketAddr, ToSocketAddrs};
use std::time::Duration;
use url::{Host, Url};
use std::sync::atomic::{AtomicBool, Ordering};

/// Never includes response bodies or URLs (they can echo keys or prompts).
static SYNTHETIC_CALL_SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// Process-unique id for providers that do not send tool-call ids (Gemini,
/// Ollama). Ids must not repeat across rounds of one turn (BUG-052).
pub fn synthetic_call_id() -> String {
    let n = SYNTHETIC_CALL_SEQ.fetch_add(1, Ordering::Relaxed);
    format!("call_{n}")
}

pub fn map_status(code: u16) -> ProviderError {
    match code {
        401 | 403 => ProviderError::new(crate::credential::KIND_REJECTED, "provider rejected the credentials", false),
        404 => ProviderError::new(
            "model_not_found",
            "provider does not know this model",
            false,
        ),
        408 | 504 => ProviderError::new("timeout", "provider timed out", true),
        429 => ProviderError::new("quota", "provider quota or rate limit reached", true),
        400..=499 => ProviderError::new("bad_request", "provider refused the request", false),
        _ => ProviderError::new("server_error", "provider failed", true),
    }
}

/// Only the HTTP status plus Google-style `error.status` and `details[].reason` tokens are kept
/// (upper-case identifiers); free-text messages and bodies are dropped because they can echo keys.
pub fn map_status_with_detail(code: u16, body: &[u8]) -> ProviderError {
    let mut e = map_status(code);
    const SAFE_API_KEY_REASONS: &[&str] = &[
        "API_KEY_INVALID",
        "API_KEY_SERVICE_BLOCKED",
        "API_KEY_HTTP_REFERRER_BLOCKED",
        "API_KEY_IP_ADDRESS_BLOCKED",
        "API_KEY_ANDROID_APP_BLOCKED",
        "API_KEY_IOS_APP_BLOCKED",
        "API_KEY_EXPIRED",
        "API_KEY_DISABLED",
        "API_KEY_NOT_FOUND",
    ];
    let token = |v: &serde_json::Value| {
        v.as_str()
            .filter(|value| {
                !value.is_empty()
                    && value.len() <= 64
                    && value.bytes().all(|byte| {
                        byte.is_ascii_uppercase() || byte.is_ascii_digit() || byte == b'_'
                    })
                    && (if value.starts_with("API_KEY") {
                        SAFE_API_KEY_REASONS.contains(value)
                    } else {
                        ![
                            "APIKEY",
                            "API_KEY",
                            "TOKEN",
                            "SECRET",
                            "PASSWORD",
                            "CREDENTIAL",
                            "AUTHORIZATION",
                            "PRIVATE_KEY",
                            "CANARY",
                        ]
                        .iter()
                        .any(|marker| value.contains(marker))
                            && !["AIZA", "GHP_", "GHO_", "XOXB_", "XOXP_", "SK_"]
                                .iter()
                                .any(|prefix| value.starts_with(prefix))
                    })
            })
            .map(str::to_owned)
    };
    let parsed: serde_json::Value = serde_json::from_slice(body).unwrap_or(serde_json::Value::Null);
    let mut parts = vec![format!("HTTP {code}")];
    if let Some(s) = token(&parsed["error"]["status"]) {
        parts.push(s);
    }
    if let Some(r) = parsed["error"]["details"].as_array().into_iter().flatten().find_map(|d| token(&d["reason"])) {
        parts.push(r.clone());
        // Google answers an invalid key with 400 + API_KEY_INVALID, which is an auth failure.
        if r == "API_KEY_INVALID" {
            e = map_status(401);
        }
    }
    if code == 400 {
        let mut field_paths = Vec::new();
        for detail in parsed["error"]["details"].as_array().into_iter().flatten() {
            for violation in detail["fieldViolations"].as_array().into_iter().flatten() {
                let Some(field) = violation["field"].as_str() else {
                    continue;
                };
                let lower = field.to_ascii_lowercase();
                let safe = field.len() <= 160
                    && field.starts_with("tools[")
                    && field.contains(".functionDeclarations[")
                    && field.bytes().all(|byte| {
                        byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'.' | b'[' | b']')
                    })
                    && !["secret", "password", "token", "credential", "api_key", "apikey", "private_key"]
                        .iter().any(|marker| lower.contains(marker));
                if safe && !field_paths.iter().any(|known: &String| known.as_str() == field) {
                    field_paths.push(field.to_owned());
                    if field_paths.len() == 3 {
                        break;
                    }
                }
            }
            if field_paths.len() == 3 {
                break;
            }
        }
        for field in field_paths {
            parts.push(format!("field={field}"));
        }
    }
    e.message = format!("{} ({})", e.message, parts.join(", "));
    e
}

pub fn map_error(e: ureq::Error) -> ProviderError {
    match e {
        ureq::Error::Status(code, resp) => {
            let mut body = Vec::new();
            let _ = std::io::Read::read_to_end(&mut std::io::Read::take(resp.into_reader(), 8192), &mut body);
            map_status_with_detail(code, &body)
        }
        ureq::Error::Transport(t) => match t.kind() {
            ureq::ErrorKind::Io if t.to_string().to_lowercase().contains("timed out") => {
                ProviderError::new("timeout", "provider timed out", true)
            }
            _ => ProviderError::new(crate::credential::KIND_UNREACHABLE, "provider is not reachable", true),
        },
    }
}


fn public_provider_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(ip) => {
            let value = u32::from(ip);
            let in_range = |network: Ipv4Addr, prefix: u8| {
                let mask = if prefix == 0 { 0 } else { u32::MAX << (32 - prefix) };
                (value & mask) == (u32::from(network) & mask)
            };
            !(ip.is_private()
                || ip.is_loopback()
                || ip.is_link_local()
                || ip.is_broadcast()
                || ip.is_unspecified()
                || ip.is_multicast()
                || in_range(Ipv4Addr::new(0, 0, 0, 0), 8)
                || in_range(Ipv4Addr::new(100, 64, 0, 0), 10)
                || in_range(Ipv4Addr::new(192, 0, 0, 0), 24)
                || in_range(Ipv4Addr::new(192, 0, 2, 0), 24)
                || in_range(Ipv4Addr::new(198, 18, 0, 0), 15)
                || in_range(Ipv4Addr::new(198, 51, 100, 0), 24)
                || in_range(Ipv4Addr::new(203, 0, 113, 0), 24)
                || in_range(Ipv4Addr::new(224, 0, 0, 0), 4)
                || in_range(Ipv4Addr::new(240, 0, 0, 0), 4))
        }
        IpAddr::V6(ip) => {
            if let Some(mapped) = ip.to_ipv4_mapped() {
                return public_provider_ip(IpAddr::V4(mapped));
            }
            let bytes = ip.octets();
            !ip.is_loopback()
                && !ip.is_unspecified()
                && !ip.is_multicast()
                && bytes[0] & 0xe0 == 0x20
                && !(bytes[0] == 0x20 && bytes[1] == 0x02) // 6to4 can tunnel to private IPv4.
                && !(bytes[0] == 0x20 && bytes[1] == 0x01
                    && ((bytes[2] == 0x0d && bytes[3] == 0xb8)
                        || (bytes[2] == 0x00
                            && (bytes[3] <= 0x02
                                || bytes[3] & 0xf0 == 0x10
                                || bytes[3] & 0xf0 == 0x20))))
        }
    }
}

/// Upper bound for the DNS lookup of a provider host (the OS resolver call itself cannot be cancelled).
const DNS_DEADLINE: Duration = Duration::from_secs(5);

/// Runs a blocking name lookup on a helper thread and gives up after `deadline`; a lookup that
/// never returns is abandoned on its own thread instead of blocking the caller (BUG-085).
fn resolve_bounded(
    lookup: impl FnOnce() -> io::Result<Vec<SocketAddr>> + Send + 'static,
    deadline: Duration,
) -> io::Result<Vec<SocketAddr>> {
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::Builder::new()
        .name("kira-provider-dns".into())
        .spawn(move || {
            let _ = tx.send(lookup());
        })?;
    rx.recv_timeout(deadline)
        .map_err(|_| io::Error::new(io::ErrorKind::TimedOut, "provider DNS lookup timed out"))?
}

/// Construct a provider HTTP agent only for pinned loopback endpoints or public HTTPS.
/// Redirects and environment proxies are disabled so API credentials cannot be forwarded
/// to an unvalidated destination. Local adapters may opt out of public HTTPS entirely.
pub fn guarded_agent(
    endpoint: &str,
    connect_timeout: Duration,
    read_timeout: Duration,
    allow_loopback: bool,
    allow_public_https: bool,
) -> Result<ureq::Agent, ProviderError> {
    let invalid = || ProviderError::new("invalid_endpoint", "provider endpoint is not allowed", false);
    let mut url = Url::parse(endpoint).map_err(|_| invalid())?;
    if !matches!(url.scheme(), "http" | "https")
        || !url.username().is_empty()
        || url.password().is_some()
    {
        return Err(invalid());
    }
    const SENSITIVE: &[&str] = &[
        "key", "api_key", "apikey", "token", "access_token", "secret",
        "password", "passwd", "authorization", "credential", "signature",
    ];
    if url.query_pairs().any(|(key, _)| {
        SENSITIVE.iter().any(|candidate| key.eq_ignore_ascii_case(candidate))
    }) {
        return Err(invalid());
    }
    url.set_fragment(None);
    let host = match url.host().ok_or_else(invalid)? {
        Host::Domain(domain) => domain.to_owned(),
        Host::Ipv4(address) => address.to_string(),
        Host::Ipv6(address) => address.to_string(),
    };
    let port = url.port_or_known_default().ok_or_else(invalid)?;
    let literal = host.parse::<IpAddr>().ok();
    let host_is_loopback = host.eq_ignore_ascii_case("localhost")
        || literal.is_some_and(|ip| ip.is_loopback());
    let addresses: Vec<SocketAddr> = match literal {
        Some(ip) => vec![SocketAddr::new(ip, port)],
        None => {
            let name = host.clone();
            resolve_bounded(
                move || (name.as_str(), port).to_socket_addrs().map(Iterator::collect),
                connect_timeout.min(DNS_DEADLINE),
            )
            .map_err(|_| invalid())?
        }
    };
    if addresses.is_empty() {
        return Err(invalid());
    }
    let loopback = allow_loopback
        && host_is_loopback
        && addresses.iter().all(|address| address.ip().is_loopback());
    let public_https = allow_public_https
        && url.scheme() == "https"
        && port == 443
        && addresses.iter().all(|address| public_provider_ip(address.ip()));
    if !loopback && !public_https {
        return Err(invalid());
    }

    let expected_host = host.clone();
    let expected_netloc = if host.contains(':') {
        format!("[{host}]:{port}")
    } else {
        format!("{host}:{port}")
    };
    let pinned = addresses.clone();
    let resolver = move |netloc: &str| {
        if netloc.eq_ignore_ascii_case(&expected_netloc)
            || netloc.eq_ignore_ascii_case(&expected_host)
        {
            Ok(pinned.clone())
        } else {
            Err(io::Error::new(io::ErrorKind::PermissionDenied, "unvalidated provider destination"))
        }
    };
    Ok(ureq::AgentBuilder::new()
        .redirects(0)
        .try_proxy_from_env(false)
        .max_idle_connections(0)
        .timeout_connect(connect_timeout.min(Duration::from_secs(5)))
        .timeout_read(read_timeout)
        .resolver(resolver)
        .build())
}

#[cfg(test)]
mod guarded_agent_tests {
    #[test]
    fn a_blocked_dns_lookup_is_abandoned_at_the_deadline() {
        let started = std::time::Instant::now();
        let result = super::resolve_bounded(
            || {
                std::thread::sleep(std::time::Duration::from_secs(30));
                Ok(Vec::new())
            },
            std::time::Duration::from_millis(100),
        );
        assert_eq!(result.unwrap_err().kind(), std::io::ErrorKind::TimedOut);
        assert!(started.elapsed() < std::time::Duration::from_secs(2));
        let ok = super::resolve_bounded(|| Ok(vec!["127.0.0.1:1".parse().unwrap()]), std::time::Duration::from_secs(1));
        assert_eq!(ok.unwrap().len(), 1);
    }

    use super::*;

    #[test]
    fn provider_agents_allow_loopback_only_for_local_hosts_and_pin_public_https() {
        let connect = Duration::from_secs(2);
        let read = Duration::from_secs(5);
        assert!(guarded_agent("http://127.0.0.1:1234", connect, read, true, false).is_ok());
        assert!(guarded_agent("http://192.168.1.1:1234", connect, read, true, true).is_err());
        assert!(guarded_agent("http://example.com", connect, read, true, true).is_err());
        assert!(guarded_agent("https://127.0.0.1:443", connect, read, false, true).is_err());
        assert!(guarded_agent("https://example.com/?api_key=canary", connect, read, true, true).is_err());
        assert!(!public_provider_ip("2002:7f00:0001::1".parse().unwrap()));
    }
}


/// Read line by line; stop quietly as soon as the turn is cancelled. Reading happens on a
/// helper thread so a cancel is honoured even while a socket read is blocked (the helper then
/// ends on its next line, EOF or the socket read timeout; nothing waits for it).
pub fn for_each_line(
    reader: impl BufRead + Send + 'static,
    cancel: &AtomicBool,
    mut f: impl FnMut(&str) -> Result<bool, ProviderError>,
) -> Result<(), ProviderError> {
    let (tx, rx) = std::sync::mpsc::sync_channel::<io::Result<String>>(16);
    std::thread::Builder::new()
        .name("kira-provider-stream-read".into())
        .spawn(move || {
            for line in reader.lines() {
                let failed = line.is_err();
                if tx.send(line).is_err() || failed {
                    break;
                }
            }
        })
        .map_err(|_| ProviderError::new("stream_broken", "provider stream could not start", true))?;
    loop {
        if cancel.load(Ordering::SeqCst) {
            return Ok(());
        }
        let line = match rx.recv_timeout(Duration::from_millis(50)) {
            Ok(line) => line,
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => continue,
            Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => return Ok(()),
        };
        let line = line.map_err(|_| {
            ProviderError::new("stream_broken", "provider stream was interrupted", true)
        })?;
        if line.trim().is_empty() {
            continue;
        }
        if f(&line)? {
            return Ok(());
        }
    }
}

#[cfg(test)]
mod for_each_line_tests {
    use super::*;
    use std::io::{BufReader, Read};
    use std::sync::Arc;

    struct ChunkThenSilence(bool);
    impl Read for ChunkThenSilence {
        fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
            if !self.0 {
                self.0 = true;
                let line = b"data: one\n";
                buf[..line.len()].copy_from_slice(line);
                return Ok(line.len());
            }
            std::thread::sleep(Duration::from_secs(5));
            Ok(0)
        }
    }

    #[test]
    fn cancel_ends_the_stream_while_the_socket_read_is_blocked() {
        let cancel = Arc::new(AtomicBool::new(false));
        let flag = cancel.clone();
        let mut seen = 0;
        let started = std::time::Instant::now();
        let result = for_each_line(BufReader::new(ChunkThenSilence(false)), &cancel, |_| {
            seen += 1;
            let flag = flag.clone();
            std::thread::spawn(move || {
                std::thread::sleep(Duration::from_millis(100));
                flag.store(true, Ordering::SeqCst);
            });
            Ok(false)
        });
        assert!(result.is_ok());
        assert_eq!(seen, 1);
        assert!(started.elapsed() < Duration::from_secs(2));
    }
}

pub fn role_for(role: &str, assistant: &'static str) -> &'static str {
    match role {
        "assistant" => assistant,
        "system" => "system",
        _ => "user",
    }
}

pub fn non_empty(messages: &[Message]) -> impl Iterator<Item = &Message> {
    messages.iter().filter(|m| !m.content.trim().is_empty())
}

const MAX_IMAGES: usize = 8;
const MAX_IMAGE_B64: usize = 20 * 1024 * 1024;

/// One inline image. Message images that are not `data:image/*;base64,` URLs (plain attachment
/// names) carry no pixels and are skipped.
#[derive(Clone, Debug, PartialEq)]
pub struct ImagePart {
    pub mime: String,
    pub data: String,
}

impl ImagePart {
    pub fn data_url(&self) -> String {
        format!("data:{};base64,{}", self.mime, self.data)
    }
}

pub fn image_parts(m: &Message) -> Vec<ImagePart> {
    m.images
        .iter()
        .filter_map(|s| {
            let rest = s.strip_prefix("data:")?;
            let (head, data) = rest.split_once(',')?;
            let mime = head.strip_suffix(";base64")?;
            let ok = mime.starts_with("image/")
                && !mime.contains(|c: char| c.is_whitespace() || c == ';')
                && !data.is_empty()
                && data.len() <= MAX_IMAGE_B64
                && data
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'+' | b'/' | b'='));
            ok.then(|| ImagePart {
                mime: mime.to_string(),
                data: data.to_string(),
            })
        })
        .take(MAX_IMAGES)
        .collect()
}

/// Collects streamed tool-call fragments (keyed by the provider's index) into finished calls.
#[derive(Default)]
pub struct ToolAcc {
    slots: Vec<(usize, String, String, String)>,
}

impl ToolAcc {
    pub fn push(&mut self, index: usize, id: Option<&str>, name: Option<&str>, args: &str) {
        let pos = match self.slots.iter().position(|s| s.0 == index) {
            Some(p) => p,
            None => {
                self.slots
                    .push((index, String::new(), String::new(), String::new()));
                self.slots.len() - 1
            }
        };
        let slot = &mut self.slots[pos];
        if let Some(id) = id.filter(|i| !i.is_empty()) {
            slot.1 = id.to_string();
        }
        if let Some(n) = name.filter(|n| !n.is_empty()) {
            slot.2 = n.to_string();
        }
        slot.3.push_str(args);
    }

    pub fn finish(self) -> Result<Vec<ToolCall>, ProviderError> {
        self.slots
            .into_iter()
            .filter(|s| !s.2.is_empty())
            .map(|(_i, id, name, args)| {
                let arguments = if args.trim().is_empty() {
                    serde_json::json!({})
                } else {
                    serde_json::from_str(&args).map_err(|_| {
                        ProviderError::new(
                            "bad_response",
                            "provider sent unreadable tool arguments",
                            true,
                        )
                    })?
                };
                let id = if id.is_empty() {
                    synthetic_call_id()
                } else {
                    id
                };
                Ok(ToolCall {
                    id,
                    name,
                    arguments,
                })
            })
            .collect()
    }
}

#[cfg(test)]
mod status_detail_tests {
    use super::*;

    #[test]
    fn detail_keeps_status_reason_and_only_bounded_safe_schema_field_paths() {
        let body = br#"{"error":{"code":403,"message":"key AIzaSECRET leaked","status":"PERMISSION_DENIED","details":[{"reason":"API_KEY_SERVICE_BLOCKED"}]}}"#;
        let e = map_status_with_detail(403, body);
        assert_eq!(e.kind.as_str(), "credential_rejected");
        assert!(e.message.contains("HTTP 403") && e.message.contains("PERMISSION_DENIED") && e.message.contains("API_KEY_SERVICE_BLOCKED"));
        assert!(!e.message.contains("SECRET"));
        let field_error = map_status_with_detail(400, br#"{"error":{"status":"INVALID_ARGUMENT","details":[{"fieldViolations":[{"field":"tools[0].functionDeclarations[1].parameters.properties.task.type","description":"private value must not be copied"}]}]}}"#);
        assert!(field_error.message.contains("field=tools[0].functionDeclarations[1].parameters.properties.task.type"));
        assert!(!field_error.message.contains("private value"));
        let secret_field = map_status_with_detail(400, br#"{"error":{"status":"INVALID_ARGUMENT","details":[{"fieldViolations":[{"field":"tools[0].functionDeclarations[1].parameters.properties.api_key"}]}]}}"#);
        assert!(!secret_field.message.contains("api_key"));
        let e = map_status_with_detail(400, br#"{"error":{"status":"INVALID_ARGUMENT","details":[{"reason":"API_KEY_INVALID"}]}}"#);
        assert_eq!(e.kind.as_str(), "credential_rejected");
        let hostile = map_status_with_detail(
            400,
            br#"{"error":{"status":"CANARY_SECRET_TOKEN","details":[{"reason":"OPENAI_API_KEY_MATERIAL"}]}}"#,
        );
        assert!(!hostile.message.contains("CANARY"));
        assert!(!hostile.message.contains("OPENAI_API_KEY"));
        assert!(!hostile.message.contains("SECRET"));
        assert!(hostile.message.contains("HTTP 400"));
        assert_eq!(map_status_with_detail(500, b"junk").kind.as_str(), "server_error");
    }
}

#[cfg(test)]
mod synthetic_id_tests {
    use super::*;

    fn round() -> Vec<ToolCall> {
        let mut acc = ToolAcc::default();
        acc.push(0, None, Some("read_file"), "{}");
        acc.finish().unwrap()
    }

    #[test]
    fn fallback_ids_do_not_repeat_across_rounds() {
        let (a, b) = (round(), round());
        assert_ne!(a[0].id, b[0].id);
        assert_ne!(synthetic_call_id(), synthetic_call_id());
    }

    #[test]
    fn provider_ids_are_preserved() {
        let mut acc = ToolAcc::default();
        acc.push(0, Some("abc"), Some("t"), "{}");
        assert_eq!(acc.finish().unwrap()[0].id, "abc");
    }
}
