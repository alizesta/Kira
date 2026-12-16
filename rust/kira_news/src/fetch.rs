//! Guarded feed download: only http(s) on the standard ports, names resolved through a filter
//! that refuses private/loopback/link-local addresses (so a feed cannot reach the local network,
//! including through redirects or DNS rebinding), bounded size and bounded redirects.
use std::io::{self, Read};
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr, ToSocketAddrs};
use std::time::Duration;

pub const MAX_FEED_FETCH_BYTES: usize = 1_000_000;

#[derive(Clone, Copy, Debug)]
pub struct Guard {
    allow_private: bool,
    offline: bool,
}

impl Guard {
    pub fn strict() -> Self {
        Self {
            allow_private: false,
            offline: false,
        }
    }

    /// Never touches the network (every download fails with `offline`).
    pub fn offline() -> Self {
        Self {
            allow_private: false,
            offline: true,
        }
    }

    /// Lets tests talk to a local fake server; never use outside tests.
    pub fn permissive_for_tests() -> Self {
        Self {
            allow_private: true,
            offline: false,
        }
    }
}

pub fn is_public(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v) => public_v4(v),
        IpAddr::V6(v) => match v.to_ipv4_mapped() {
            Some(m) => public_v4(m),
            None => public_v6(v),
        },
    }
}

fn public_v4(v: Ipv4Addr) -> bool {
    let o = v.octets();
    !(v.is_private()
        || v.is_loopback()
        || v.is_link_local()
        || v.is_unspecified()
        || v.is_broadcast()
        || v.is_multicast()
        || v.is_documentation()
        || (o[0] == 100 && (64..=127).contains(&o[1]))
        || o[0] == 0
        || o[0] >= 240
        || (o[0] == 192 && o[1] == 0 && o[2] == 0)
        || (o[0] == 198 && (o[1] == 18 || o[1] == 19)))
}

fn public_v6(v: Ipv6Addr) -> bool {
    let s = v.segments();
    !(v.is_loopback()
        || v.is_unspecified()
        || v.is_multicast()
        || (s[0] & 0xfe00) == 0xfc00
        || (s[0] & 0xffc0) == 0xfe80
        || (s[0] & 0xe000) != 0x2000
        || s[0] == 0x2002 // 6to4 embeds IPv4 destinations and can tunnel into private ranges.
        || (s[0] == 0x2001 && s[1] == 0x0db8))
}

struct FilteredResolver(Guard);

impl ureq::Resolver for FilteredResolver {
    fn resolve(&self, netloc: &str) -> io::Result<Vec<SocketAddr>> {
        let addrs: Vec<SocketAddr> = netloc
            .to_socket_addrs()?
            .filter(|a| self.0.allow_private || is_public(a.ip()))
            .collect();
        if addrs.is_empty() {
            return Err(io::Error::new(
                io::ErrorKind::PermissionDenied,
                "address is not allowed",
            ));
        }
        Ok(addrs)
    }
}

fn port_ok(value: &str) -> bool {
    let Ok(url) = url::Url::parse(value) else { return false };
    matches!(
        (url.scheme(), url.port_or_known_default()),
        ("http", Some(80)) | ("https", Some(443))
    )
}

/// Resolve a `Location` header against the current URL with the standard URL algorithm
/// (absolute, protocol-relative, root-relative, `next.xml`, `../feed`, `?page=2`). The caller
/// re-validates scheme, port and resolver on the result, so a hostile target is still refused.
fn resolve_location(base: &str, loc: &str) -> String {
    let loc = loc.trim();
    if loc.is_empty() {
        return String::new();
    }
    url::Url::parse(base)
        .and_then(|base| base.join(loc))
        .map(String::from)
        .unwrap_or_default()
}

#[derive(Clone, Debug, Default)]
pub struct FetchValidators {
    pub etag: Option<String>,
    pub last_modified: Option<String>,
}

#[derive(Debug)]
pub enum FetchOutcome {
    Modified { body: Vec<u8>, validators: FetchValidators },
    NotModified,
}

/// Downloads at most `max_bytes`; errors are short, typed strings (never URL or body text).
pub fn fetch(
    url: &str,
    guard: Guard,
    max_bytes: usize,
    timeout: Duration,
) -> Result<Vec<u8>, String> {
    match fetch_conditional(url, guard, max_bytes, timeout, None)? {
        FetchOutcome::Modified { body, .. } => Ok(body),
        FetchOutcome::NotModified => Err("unexpected_not_modified".into()),
    }
}

/// Conditional retrieval. A 304 is returned only to callers that can supply the cached body.
pub fn fetch_conditional(
    url: &str,
    guard: Guard,
    max_bytes: usize,
    timeout: Duration,
    validators: Option<&FetchValidators>,
) -> Result<FetchOutcome, String> {
    if guard.offline {
        return Err("offline".into());
    }
    // One deadline covers the initial request and every redirect; redirects cannot
    // multiply the caller's timeout into several full-length network waits.
    let deadline = std::time::Instant::now() + timeout;
    let mut current = url.to_owned();
    let mut redirected = false;
    for _ in 0..=2 {
        let remaining = deadline.saturating_duration_since(std::time::Instant::now());
        if remaining.is_zero() {
            return Err("timeout".into());
        }
        let agent = ureq::AgentBuilder::new()
            .resolver(FilteredResolver(guard))
            .try_proxy_from_env(false)
            .redirects(0)
            .timeout_connect(remaining.min(Duration::from_secs(5)))
            .timeout_read(remaining)
            .user_agent("Mozilla/5.0 (compatible; KiraNews/1.0)")
            .build();
        let lower = current.to_lowercase();
        if !(lower.starts_with("https://") || lower.starts_with("http://")) {
            return Err("unsupported_scheme".into());
        }
        if !guard.allow_private && !port_ok(&current) {
            return Err("port_not_allowed".into());
        }
        let mut request = agent.get(&current);
        if let Some(headers) = validators.filter(|_| current == url) {
            if let Some(etag) = headers.etag.as_deref() {
                request = request.set("If-None-Match", etag);
            }
            if let Some(modified) = headers.last_modified.as_deref() {
                request = request.set("If-Modified-Since", modified);
            }
        }
        let request_started = std::time::Instant::now();
        let resp = match request.call() {
            Ok(r) => r,
            Err(ureq::Error::Status(304, _)) => return Ok(FetchOutcome::NotModified),
            Err(ureq::Error::Status(code, r)) => {
                if !(300..400).contains(&code) {
                    return Err(format!("http_{code}"));
                }
                r
            }
            Err(ureq::Error::Transport(error)) => {
                let message = error.to_string().to_ascii_lowercase();
                let deadline_reached = std::time::Instant::now() >= deadline
                    || request_started.elapsed() >= remaining.saturating_sub(Duration::from_millis(10));
                if deadline_reached || message.contains("timed out") || message.contains("timeout") {
                    return Err("timeout".into());
                }
                return Err("unreachable".into());
            }
        };
        if resp.status() == 304 {
            return Ok(FetchOutcome::NotModified);
        }
        if (300..400).contains(&resp.status()) {
            redirected = true;
            current = resolve_location(&current, resp.header("location").unwrap_or(""));
            if current.is_empty() {
                return Err("bad_redirect".into());
            }
            continue;
        }
        if resp.status() >= 400 {
            return Err(format!("http_{}", resp.status()));
        }
        let response_validators = if redirected {
            FetchValidators::default()
        } else {
            FetchValidators {
            etag: resp.header("etag")
                .filter(|value| value.len() <= 256 && !value.contains('\r') && !value.contains('\n'))
                .map(str::to_owned),
            last_modified: resp.header("last-modified")
                .filter(|value| value.len() <= 256 && !value.contains('\r') && !value.contains('\n'))
                .map(str::to_owned),
            }
        };
        // `timeout_read` bounds each read, not the transfer: read in chunks and enforce
        // the total deadline between them so a slow-drip body cannot stall the refresh.
        let mut body = Vec::new();
        let mut reader = resp.into_reader().take(max_bytes as u64 + 1);
        let mut chunk = [0_u8; 8192];
        loop {
            if std::time::Instant::now() >= deadline {
                return Err("timeout".into());
            }
            let read = match reader.read(&mut chunk) {
                Ok(0) => break,
                Ok(read) => read,
                Err(error) if error.kind() == std::io::ErrorKind::TimedOut
                    || error.kind() == std::io::ErrorKind::WouldBlock => return Err("timeout".into()),
                Err(_) => return Err("read_failed".into()),
            };
            body.extend_from_slice(&chunk[..read]);
        }
        if body.len() > max_bytes {
            return Err("too_large".into());
        }
        return Ok(FetchOutcome::Modified { body, validators: response_validators });
    }
    Err("too_many_redirects".into())
}

#[cfg(test)]
mod redirect_resolution_tests {
    use super::resolve_location;

    #[test]
    fn standard_relative_redirects_resolve_and_empty_is_rejected() {
        let base = "https://example.com/feeds/a/index.xml";
        assert_eq!(resolve_location(base, "https://other.org/x"), "https://other.org/x");
        assert_eq!(resolve_location(base, "/root.xml"), "https://example.com/root.xml");
        assert_eq!(resolve_location(base, "next.xml"), "https://example.com/feeds/a/next.xml");
        assert_eq!(resolve_location(base, "../feed"), "https://example.com/feeds/feed");
        assert_eq!(resolve_location(base, "?page=2"), "https://example.com/feeds/a/index.xml?page=2");
        assert_eq!(resolve_location(base, "//cdn.example.com/f.xml"), "https://cdn.example.com/f.xml");
        assert_eq!(resolve_location(base, ""), "");
    }
}


#[cfg(test)]
mod conditional_fetch_tests {
    use super::{fetch_conditional, FetchOutcome, FetchValidators, Guard, MAX_FEED_FETCH_BYTES};
    use std::io::{Read, Write};
    use std::net::TcpListener;
    use std::time::Duration;


    #[test]
    fn redirect_chain_uses_one_total_fetch_deadline() {
        let listener = TcpListener::bind("127.0.0.1:0").expect("local test listener");
        let address = listener.local_addr().expect("listener address");
        let server = std::thread::spawn(move || {
            let (mut first, _) = listener.accept().expect("first request");
            let mut request = [0_u8; 2048];
            let _ = first.read(&mut request).expect("read first request");
            std::thread::sleep(Duration::from_millis(100));
            first.write_all(
                b"HTTP/1.1 302 Found\r\nLocation: /slow\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
            ).expect("write redirect");
            drop(first);

            let (mut second, _) = listener.accept().expect("redirected request");
            let _ = second.read(&mut request).expect("read redirected request");
            std::thread::sleep(Duration::from_millis(300));
            let _ = second.write_all(
                b"HTTP/1.1 200 OK\r\nContent-Length: 4\r\nConnection: close\r\n\r\ntest",
            );
        });

        let started = std::time::Instant::now();
        let result = fetch_conditional(
            &format!("http://{address}/start"),
            Guard::permissive_for_tests(),
            MAX_FEED_FETCH_BYTES,
            Duration::from_millis(250),
            None,
        );
        assert_eq!(result.err().as_deref(), Some("timeout"));
        assert!(started.elapsed() < Duration::from_millis(320));
        server.join().expect("redirect server");
    }

    #[test]
    fn slow_drip_body_is_cut_at_the_total_deadline() {
        let listener = TcpListener::bind("127.0.0.1:0").expect("local test listener");
        let address = listener.local_addr().expect("listener address");
        let server = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().expect("request");
            let mut request = [0_u8; 2048];
            let _ = stream.read(&mut request);
            let _ = stream.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 100\r\nConnection: close\r\n\r\n");
            for _ in 0..30 {
                std::thread::sleep(Duration::from_millis(50));
                if stream.write_all(b"x").is_err() {
                    break;
                }
            }
        });
        let started = std::time::Instant::now();
        let result = fetch_conditional(
            &format!("http://{address}/drip"),
            Guard::permissive_for_tests(),
            MAX_FEED_FETCH_BYTES,
            Duration::from_millis(400),
            None,
        );
        assert_eq!(result.err().as_deref(), Some("timeout"));
        assert!(started.elapsed() < Duration::from_millis(900));
        let _ = server.join();
    }

    #[test]
    fn sends_cached_validators_and_accepts_not_modified_response() {
        let listener = TcpListener::bind("127.0.0.1:0").expect("local test listener");
        let address = listener.local_addr().expect("listener address");
        let server = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().expect("conditional request");
            let mut request = [0_u8; 4096];
            let read = stream.read(&mut request).expect("read request");
            let request = String::from_utf8_lossy(&request[..read]).to_ascii_lowercase();
            assert!(request.contains("if-none-match: \"v1\""));
            stream.write_all(
                b"HTTP/1.1 304 Not Modified\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
            ).expect("write not-modified response");
        });

        let validators = FetchValidators {
            etag: Some("\"v1\"".to_owned()),
            last_modified: None,
        };
        let outcome = fetch_conditional(
            &format!("http://{address}/feed.xml"),
            Guard::permissive_for_tests(),
            MAX_FEED_FETCH_BYTES,
            Duration::from_secs(2),
            Some(&validators),
        ).expect("conditional feed fetch");
        assert!(matches!(outcome, FetchOutcome::NotModified));
        server.join().expect("conditional server");
    }
}


#[cfg(test)]
mod scheme_port_policy_tests {
    use super::port_ok;

    #[test]
    fn only_the_default_port_for_each_http_scheme_is_allowed() {
        assert!(port_ok("http://example.com/feed.xml"));
        assert!(port_ok("http://example.com:80/feed.xml"));
        assert!(port_ok("https://example.com/feed.xml"));
        assert!(port_ok("https://example.com:443/feed.xml"));

        assert!(!port_ok("http://example.com:443/feed.xml"));
        assert!(!port_ok("https://example.com:80/feed.xml"));
        assert!(!port_ok("https://example.com:8443/feed.xml"));
        assert!(!port_ok("ftp://example.com/feed.xml"));
    }
}
