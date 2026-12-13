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

fn port_ok(url: &str) -> bool {
    let rest = url.split("://").nth(1).unwrap_or("");
    let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
    match authority.rsplit_once(':') {
        Some((_, p)) if p.chars().all(|c| c.is_ascii_digit()) => p == "80" || p == "443",
        _ => true,
    }
}

fn resolve_location(base: &str, loc: &str) -> String {
    if loc.starts_with("http://") || loc.starts_with("https://") {
        return loc.to_owned();
    }
    let scheme_end = base.find("://").map_or(0, |i| i + 3);
    let origin_end = base[scheme_end..]
        .find('/')
        .map_or(base.len(), |i| scheme_end + i);
    if loc.starts_with('/') {
        format!("{}{}", &base[..origin_end], loc)
    } else {
        String::new()
    }
}

/// Downloads at most `max_bytes`; errors are short, typed strings (never URL or body text).
pub fn fetch(
    url: &str,
    guard: Guard,
    max_bytes: usize,
    timeout: Duration,
) -> Result<Vec<u8>, String> {
    if guard.offline {
        return Err("offline".into());
    }
    let agent = ureq::AgentBuilder::new()
        .resolver(FilteredResolver(guard))
        .try_proxy_from_env(false)
        .redirects(0)
        .timeout_connect(Duration::from_secs(5))
        .timeout_read(timeout)
        .user_agent("Mozilla/5.0 (compatible; KiraNews/1.0)")
        .build();
    let mut current = url.to_owned();
    for _ in 0..=2 {
        let lower = current.to_lowercase();
        if !(lower.starts_with("https://") || lower.starts_with("http://")) {
            return Err("unsupported_scheme".into());
        }
        if !guard.allow_private && !port_ok(&current) {
            return Err("port_not_allowed".into());
        }
        let resp = match agent.get(&current).call() {
            Ok(r) => r,
            Err(ureq::Error::Status(code, r)) => {
                if !(300..400).contains(&code) {
                    return Err(format!("http_{code}"));
                }
                r
            }
            Err(_) => return Err("unreachable".into()),
        };
        if (300..400).contains(&resp.status()) {
            current = resolve_location(&current, resp.header("location").unwrap_or(""));
            if current.is_empty() {
                return Err("bad_redirect".into());
            }
            continue;
        }
        if resp.status() >= 400 {
            return Err(format!("http_{}", resp.status()));
        }
        let mut body = Vec::new();
        resp.into_reader()
            .take(max_bytes as u64 + 1)
            .read_to_end(&mut body)
            .map_err(|_| "read_failed".to_owned())?;
        if body.len() > max_bytes {
            return Err("too_large".into());
        }
        return Ok(body);
    }
    Err("too_many_redirects".into())
}
