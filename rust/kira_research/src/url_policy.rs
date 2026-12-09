//! Address normalization and the syntactic / address-class SSRF rules (port of
//! `kira/webintel/netguard.py` `clean_url`, `check_host` and `_ip_blocked`).
//!
//! Differences that only make the policy stricter than the Python original:
//! * the `url` crate canonicalizes decimal / hex / short IPv4 spellings (`2130706433`, `0x7f.1`),
//!   so they are judged as the literal address they really are;
//! * whitespace or control characters inside an address are refused;
//! * IPv6 is default-deny outside global unicast `2000::/3`, and addresses that embed IPv4
//!   (NAT64, 6to4, Teredo, IPv4-compatible) are never allowed to reach a private IPv4.
use crate::error::GuardError;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};
use url::{Host, Url};

/// Only the ordinary web ports are reachable.
pub const ALLOWED_PORTS: [u16; 4] = [80, 443, 8080, 8443];
pub const BAD_SUFFIXES: [&str; 9] = [
    ".local",
    ".localhost",
    ".internal",
    ".lan",
    ".home",
    ".home.arpa",
    ".corp",
    ".intranet",
    ".localdomain",
];
const MAX_URL_LEN: usize = 8192;

/// What the host part of an address is, after the syntactic checks.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum HostKind {
    /// Lowercase ASCII (punycode) name without a trailing dot.
    Domain(String),
    Ip(IpAddr),
}

/// Normalizes a user / model supplied address: trims, adds `https://`, drops the `#fragment`
/// and refuses `user:password@`, non-http(s) schemes and anything without a host.
pub fn clean_url(input: &str) -> Result<Url, GuardError> {
    let trimmed = input
        .trim()
        .trim_matches(|c| matches!(c, '<' | '>' | '"' | '\''));
    if trimmed.is_empty() {
        return Err(GuardError::EmptyUrl);
    }
    if trimmed.len() > MAX_URL_LEN || trimmed.chars().any(|c| c.is_control() || c.is_whitespace()) {
        return Err(GuardError::InvalidUrl);
    }

    let candidate = match scheme_colon(trimmed) {
        Some(i) if trimmed[i..].starts_with("://") => trimmed.to_owned(),
        Some(_) if !looks_like_host_port(trimmed) => return Err(GuardError::SchemeNotAllowed),
        _ => format!("https://{trimmed}"),
    };

    // Same authority rule as the Python original (`@` anywhere before the first / ? #), which also
    // refuses `evil.com\@good.com` that a browser-style parser would read differently.
    let after_scheme = candidate.split_once("://").map_or("", |(_, rest)| rest);
    let authority = after_scheme.split(['/', '?', '#']).next().unwrap_or("");
    if authority.contains('@') {
        return Err(GuardError::UserInfoInUrl);
    }

    let mut url = Url::parse(&candidate).map_err(|_| GuardError::InvalidUrl)?;
    if !matches!(url.scheme(), "http" | "https") {
        return Err(GuardError::SchemeNotAllowed);
    }
    if !url.username().is_empty() || url.password().is_some() {
        return Err(GuardError::UserInfoInUrl);
    }
    if url.host().is_none() {
        return Err(GuardError::MissingHost);
    }
    url.set_fragment(None);
    Ok(url)
}

/// Index of the `:` that ends a leading `scheme` token (`^[a-z][a-z0-9+.-]*:`), if there is one.
fn scheme_colon(s: &str) -> Option<usize> {
    let mut chars = s.char_indices();
    match chars.next() {
        Some((_, c)) if c.is_ascii_alphabetic() => {}
        _ => return None,
    }
    for (i, c) in chars {
        if c.is_ascii_alphanumeric() || matches!(c, '+' | '.' | '-') {
            continue;
        }
        return (c == ':').then_some(i);
    }
    None
}

/// `^[^/]+:\d+(/|$)` — a bare `host:port[/...]` is an address, `javascript:x` is not.
fn looks_like_host_port(s: &str) -> bool {
    let segment = s.split('/').next().unwrap_or("");
    match segment.rsplit_once(':') {
        Some((host, port)) => {
            !host.is_empty() && !port.is_empty() && port.bytes().all(|b| b.is_ascii_digit())
        }
        None => false,
    }
}

/// Port, name and literal-address rules. For a literal address this is the whole check; for a
/// name the caller must still resolve it (see `resolver::check_destination`).
pub fn check_host_syntax(url: &Url) -> Result<HostKind, GuardError> {
    let port = url.port_or_known_default().ok_or(GuardError::InvalidUrl)?;
    if !ALLOWED_PORTS.contains(&port) {
        return Err(GuardError::PortNotAllowed(port));
    }
    match url.host() {
        None => Err(GuardError::MissingHost),
        Some(Host::Domain(name)) => {
            let name = name.to_ascii_lowercase();
            let name = name.trim_end_matches('.');
            if name == "localhost"
                || BAD_SUFFIXES.iter().any(|s| name.ends_with(s))
                || !name.contains('.')
            {
                return Err(GuardError::InternalHost);
            }
            Ok(HostKind::Domain(name.to_owned()))
        }
        Some(Host::Ipv4(ip)) => literal(IpAddr::V4(ip)),
        Some(Host::Ipv6(ip)) => literal(IpAddr::V6(ip)),
    }
}

fn literal(ip: IpAddr) -> Result<HostKind, GuardError> {
    if ip_blocked(ip) {
        Err(GuardError::PrivateAddress)
    } else {
        Ok(HostKind::Ip(ip))
    }
}

/// True for every address that is not ordinary public internet: private, loopback, link-local,
/// multicast, reserved, shared (`100.64/10`), benchmarking, documentation and anything that tunnels
/// to such an address.
pub fn ip_blocked(ip: IpAddr) -> bool {
    match ip.to_canonical() {
        IpAddr::V4(v4) => v4_blocked(v4),
        IpAddr::V6(v6) => v6_blocked(v6),
    }
}

fn v4_blocked(ip: Ipv4Addr) -> bool {
    let o = ip.octets();
    ip.is_unspecified()
        || ip.is_loopback()
        || ip.is_private()
        || ip.is_link_local()
        || ip.is_broadcast()
        || ip.is_multicast()
        || ip.is_documentation()
        || o[0] == 0
        || (o[0] == 100 && (o[1] & 0xC0) == 64)
        || (o[0] == 192 && o[1] == 0 && o[2] == 0)
        || (o[0] == 192 && o[1] == 88 && o[2] == 99)
        || (o[0] == 198 && (o[1] & 0xFE) == 18)
        || o[0] >= 240
}

fn v6_blocked(ip: Ipv6Addr) -> bool {
    let s = ip.segments();
    // Default deny: only global unicast 2000::/3 may pass. That already refuses loopback,
    // unspecified, IPv4-compatible, NAT64 (64:ff9b::/96 can embed an internal IPv4), unique-local,
    // link-local, site-local and multicast. Special-purpose blocks inside 2000::/3 follow: the whole
    // 2001::/23 (IETF protocol assignments, Teredo, ORCHID), 2001:db8::/32, 2002::/16 (6to4) and the
    // documentation range 3fff::/20.
    if (s[0] & 0xE000) != 0x2000 {
        return true;
    }
    (s[0] == 0x2001 && s[1] < 0x0200)
        || (s[0] == 0x2001 && s[1] == 0x0db8)
        || s[0] == 0x2002
        || (s[0] == 0x3fff && (s[1] & 0xF000) == 0)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ip(s: &str) -> IpAddr {
        s.parse().expect("test address")
    }

    #[test]
    fn clean_url_adds_https_and_drops_fragment() {
        let u = clean_url("  <Example.com/path?a=1#frag>  ").expect("valid");
        assert_eq!(u.as_str(), "https://example.com/path?a=1");
        assert_eq!(clean_url("http://example.com").expect("valid").path(), "/");
    }

    #[test]
    fn clean_url_refuses_schemes_userinfo_and_empty() {
        assert_eq!(clean_url("").unwrap_err(), GuardError::EmptyUrl);
        assert_eq!(clean_url("  <>  ").unwrap_err(), GuardError::EmptyUrl);
        for bad in [
            "javascript:alert(1)",
            "mailto:me@example.com",
            "ftp://example.com/x",
            "file:///etc/passwd",
            "data:text/html,hi",
        ] {
            assert_eq!(
                clean_url(bad).unwrap_err(),
                GuardError::SchemeNotAllowed,
                "{bad}"
            );
        }
        for bad in [
            "https://user:pass@example.com/",
            "https://user@example.com/",
            "https://@example.com/",
            "https://evil.com\\@good.com/",
            "example.com@evil.com",
        ] {
            assert_eq!(
                clean_url(bad).unwrap_err(),
                GuardError::UserInfoInUrl,
                "{bad}"
            );
        }
        assert_eq!(
            clean_url("https://exa mple.com").unwrap_err(),
            GuardError::InvalidUrl
        );
        assert_eq!(
            clean_url("https://exa\nmple.com").unwrap_err(),
            GuardError::InvalidUrl
        );
    }

    #[test]
    fn bare_host_with_port_is_an_address_not_a_scheme() {
        let u = clean_url("example.com:8443/x").expect("host:port");
        assert_eq!(u.as_str(), "https://example.com:8443/x");
        assert_eq!(
            check_host_syntax(&u).expect("allowed port"),
            HostKind::Domain("example.com".into())
        );
    }

    #[test]
    fn idn_hosts_become_punycode() {
        let u = clean_url("https://bücher.example/").expect("idn");
        assert_eq!(u.host_str(), Some("xn--bcher-kva.example"));
    }

    #[test]
    fn only_ordinary_web_ports_are_allowed() {
        for port in [22, 25, 3306, 6379, 9200, 8000, 65535] {
            let u = clean_url(&format!("https://example.com:{port}/")).expect("parses");
            assert_eq!(
                check_host_syntax(&u).unwrap_err(),
                GuardError::PortNotAllowed(port)
            );
        }
        for port in [80, 443, 8080, 8443] {
            let u = clean_url(&format!("https://example.com:{port}/")).expect("parses");
            assert!(check_host_syntax(&u).is_ok(), "{port}");
        }
        let http = clean_url("http://example.com/").expect("parses");
        assert!(check_host_syntax(&http).is_ok());
    }

    #[test]
    fn internal_names_are_refused() {
        for host in [
            "localhost",
            "LOCALHOST.",
            "app.localhost",
            "printer.local",
            "metadata.google.internal",
            "nas.lan",
            "router.home.arpa",
            "intranet",
            "wiki.corp",
            "svc.intranet",
            "host.localdomain",
            "singlelabel",
        ] {
            let u = clean_url(&format!("https://{host}/")).expect("parses");
            assert_eq!(
                check_host_syntax(&u).unwrap_err(),
                GuardError::InternalHost,
                "{host}"
            );
        }
    }

    #[test]
    fn literal_internal_addresses_are_refused_in_every_spelling() {
        for host in [
            "127.0.0.1",
            "127.1",
            "0x7f.1",
            "2130706433",
            "017700000001",
            "0.0.0.0",
            "10.1.2.3",
            "172.16.0.1",
            "172.31.255.255",
            "192.168.1.1",
            "169.254.169.254",
            "100.64.0.1",
            "[::1]",
            "[::]",
            "[::ffff:127.0.0.1]",
            "[::ffff:10.0.0.1]",
            "[fe80::1]",
            "[fd00::1]",
            "[fc00::1]",
            "[ff02::1]",
            "[fec0::1]",
            "[2002:7f00:1::]",
            "[2001:db8::1]",
            "[2001:0:4136:e378:8000:63bf:3fff:fdd2]",
            "[64:ff9b::7f00:1]",
        ] {
            let u = clean_url(&format!("https://{host}/")).expect("parses");
            assert_eq!(
                check_host_syntax(&u).unwrap_err(),
                GuardError::PrivateAddress,
                "{host}"
            );
        }
    }

    #[test]
    fn public_literals_pass() {
        for host in [
            "8.8.8.8",
            "1.1.1.1",
            "93.184.216.34",
            "[2606:4700:4700::1111]",
            "[2001:4860:4860::8888]",
        ] {
            let u = clean_url(&format!("https://{host}/")).expect("parses");
            assert!(
                matches!(check_host_syntax(&u), Ok(HostKind::Ip(_))),
                "{host}"
            );
        }
    }

    #[test]
    fn shared_and_special_purpose_ipv4_space_is_blocked() {
        for a in [
            "100.64.0.1",
            "100.127.255.254",
            "192.0.0.1",
            "198.18.0.1",
            "198.19.255.255",
            "192.0.2.1",
            "198.51.100.1",
            "203.0.113.1",
            "240.0.0.1",
            "255.255.255.255",
            "224.0.0.1",
            "0.1.2.3",
            "192.88.99.1",
        ] {
            assert!(ip_blocked(ip(a)), "{a}");
        }
        for a in [
            "100.63.255.255",
            "100.128.0.1",
            "198.17.0.1",
            "198.20.0.1",
            "8.8.8.8",
            "172.32.0.1",
            "172.15.255.255",
        ] {
            assert!(!ip_blocked(ip(a)), "{a}");
        }
    }

    #[test]
    fn ipv6_is_default_deny_outside_global_unicast() {
        assert!(ip_blocked(ip("4000::1")));
        assert!(ip_blocked(ip("::2")));
        assert!(ip_blocked(ip("3fff::1")));
        assert!(!ip_blocked(ip("2606:4700:4700::1111")));
    }

    #[test]
    fn nat64_and_other_non_global_ipv6_forms_are_refused() {
        for a in [
            "64:ff9b::7f00:1",
            "64:ff9b::c0a8:101",
            "64:ff9b::a9fe:a9fe",
            "64:ff9b::808:808",
            "::7f00:1",
            "::ffff:0:7f00:1",
        ] {
            assert!(ip_blocked(ip(a)), "{a}");
        }
        assert!(!ip_blocked(ip("8.8.8.8")));
    }
}
