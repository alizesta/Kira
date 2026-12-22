//! SSRF policy and DNS-pinned destination planning for Research.
//!
//! This module does not issue HTTP requests. A production transport must use the exact
//! validated socket addresses returned here, disable automatic redirects, and revalidate
//! every redirect hop through this policy.

use std::collections::BTreeSet;
use std::fmt;
use std::io;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr, ToSocketAddrs};
use std::time::Duration;
use url::{Host, Url};

pub const MAX_REDIRECTS: u8 = 4;
pub const MAX_RESPONSE_BYTES: usize = 3_000_000;
pub const CONNECT_TIMEOUT: Duration = Duration::from_secs(8);
pub const TOTAL_TIMEOUT: Duration = Duration::from_secs(40);
const ALLOWED_PORTS: &[u16] = &[80, 443, 8080, 8443];
const BLOCKED_SUFFIXES: &[&str] = &[
    ".local", ".localhost", ".internal", ".lan", ".home", ".home.arpa",
    ".corp", ".intranet", ".localdomain",
];

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum NetworkError {
    InvalidUrl, UnsupportedScheme, Credentials, UnsupportedPort, LocalHostname,
    NonPublicAddress, DnsResolution, EmptyDnsAnswer, SensitiveUrlParameter,
    TooManyRedirects, RedirectLoop,
}

impl fmt::Display for NetworkError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::InvalidUrl => "invalid web URL",
            Self::UnsupportedScheme => "only HTTP and HTTPS are allowed",
            Self::Credentials => "URLs containing credentials are refused",
            Self::UnsupportedPort => "the destination port is not allowed",
            Self::LocalHostname => "local and single-label hostnames are refused",
            Self::NonPublicAddress => "the destination resolves to a non-public IP address",
            Self::DnsResolution => "the destination hostname could not be resolved",
            Self::EmptyDnsAnswer => "the destination hostname returned no addresses",
            Self::SensitiveUrlParameter => "the URL contains a credential-like parameter",
            Self::TooManyRedirects => "the redirect limit was exceeded",
            Self::RedirectLoop => "a redirect loop was detected",
        })
    }
}
impl std::error::Error for NetworkError {}

pub trait ResearchResolver: Send + Sync {
    fn resolve(&self, host: &str, port: u16) -> io::Result<Vec<SocketAddr>>;
}

#[derive(Clone, Copy, Debug, Default)]
pub struct SystemResearchResolver;
impl ResearchResolver for SystemResearchResolver {
    fn resolve(&self, host: &str, port: u16) -> io::Result<Vec<SocketAddr>> {
        (host, port).to_socket_addrs().map(|addresses| addresses.collect())
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct NetworkLimits {
    pub max_redirects: u8,
    pub max_response_bytes: usize,
    pub connect_timeout: Duration,
    pub total_timeout: Duration,
}
impl Default for NetworkLimits {
    fn default() -> Self {
        Self {
            max_redirects: MAX_REDIRECTS,
            max_response_bytes: MAX_RESPONSE_BYTES,
            connect_timeout: CONNECT_TIMEOUT,
            total_timeout: TOTAL_TIMEOUT,
        }
    }
}
impl NetworkLimits {
    pub fn bounded(self) -> Self {
        Self {
            max_redirects: self.max_redirects.min(MAX_REDIRECTS),
            max_response_bytes: self.max_response_bytes.clamp(1, MAX_RESPONSE_BYTES),
            connect_timeout: self.connect_timeout.clamp(Duration::from_millis(250), Duration::from_secs(15)),
            total_timeout: self.total_timeout.clamp(Duration::from_secs(1), TOTAL_TIMEOUT),
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ValidatedTarget {
    url: Url,
    host: String,
    port: u16,
    /// All DNS answers were validated. A transport must connect to these pinned addresses
    /// and must not resolve this hostname again after the policy check.
    addresses: Vec<SocketAddr>,
}
impl ValidatedTarget {
    pub fn url(&self) -> &Url { &self.url }
    pub fn host(&self) -> &str { &self.host }
    pub fn port(&self) -> u16 { self.port }
    pub fn addresses(&self) -> &[SocketAddr] { &self.addresses }
}

#[derive(Clone, Debug)]
pub struct ResearchNetworkPolicy {
    limits: NetworkLimits,
}
impl ResearchNetworkPolicy {
    pub fn new(limits: NetworkLimits) -> Self {
        Self { limits: limits.bounded() }
    }
    pub fn limits(&self) -> NetworkLimits { self.limits }

    pub fn prepare(
        &self,
        value: &str,
        resolver: &dyn ResearchResolver,
    ) -> Result<ValidatedTarget, NetworkError> {
        let mut url = Url::parse(value.trim()).map_err(|_| NetworkError::InvalidUrl)?;
        match url.scheme() {
            "http" | "https" => {}
            _ => return Err(NetworkError::UnsupportedScheme),
        }
        if !url.username().is_empty() || url.password().is_some() {
            return Err(NetworkError::Credentials);
        }
        if has_sensitive_query_parameter(&url) {
            return Err(NetworkError::SensitiveUrlParameter);
        }
        url.set_fragment(None);

        let port = url.port_or_known_default().ok_or(NetworkError::UnsupportedPort)?;
        if !ALLOWED_PORTS.contains(&port) {
            return Err(NetworkError::UnsupportedPort);
        }
        let (host, literal) = match url.host().ok_or(NetworkError::InvalidUrl)? {
            Host::Domain(domain) => {
                validate_domain(domain)?;
                (domain.to_owned(), None)
            }
            Host::Ipv4(ip) => (ip.to_string(), Some(IpAddr::V4(ip))),
            Host::Ipv6(ip) => (ip.to_string(), Some(IpAddr::V6(ip))),
        };
        let addresses = if let Some(ip) = literal {
            vec![SocketAddr::new(ip, port)]
        } else {
            resolver.resolve(&host, port).map_err(|_| NetworkError::DnsResolution)?
        };
        if addresses.is_empty() { return Err(NetworkError::EmptyDnsAnswer); }
        if addresses.iter().any(|address| !is_public_ip(address.ip())) {
            return Err(NetworkError::NonPublicAddress);
        }
        Ok(ValidatedTarget { url, host, port, addresses })
    }

    pub fn redirect<'a>(
        &self,
        chain: &'a mut RedirectChain,
        location: &str,
        resolver: &dyn ResearchResolver,
    ) -> Result<&'a ValidatedTarget, NetworkError> {
        if chain.redirects >= self.limits.max_redirects {
            return Err(NetworkError::TooManyRedirects);
        }
        let joined = chain.current.url.join(location).map_err(|_| NetworkError::InvalidUrl)?;
        let next = self.prepare(joined.as_str(), resolver)?;
        let canonical = next.url.as_str().to_owned();
        if chain.visited.contains(&canonical) { return Err(NetworkError::RedirectLoop); }
        chain.redirects = chain.redirects.saturating_add(1);
        chain.visited.insert(canonical);
        chain.current = next;
        Ok(&chain.current)
    }
}

pub struct RedirectChain {
    current: ValidatedTarget,
    visited: BTreeSet<String>,
    redirects: u8,
}
impl RedirectChain {
    pub fn new(initial: ValidatedTarget) -> Self {
        let mut visited = BTreeSet::new();
        visited.insert(initial.url.as_str().to_owned());
        Self { current: initial, visited, redirects: 0 }
    }
    pub fn current(&self) -> &ValidatedTarget { &self.current }
    pub fn redirects_followed(&self) -> u8 { self.redirects }
}

fn validate_domain(domain: &str) -> Result<(), NetworkError> {
    let host = domain.trim_end_matches('.').to_ascii_lowercase();
    if host.is_empty() || host.len() > 253 || host == "localhost" || !host.contains('.')
        || BLOCKED_SUFFIXES.iter().any(|suffix| host.ends_with(suffix))
        || host.split('.').any(|label| {
            label.is_empty()
                || label.len() > 63
                || label.starts_with('-')
                || label.ends_with('-')
                || !label.bytes().all(|byte| byte.is_ascii_alphanumeric() || byte == b'-')
        })
    {
        return Err(NetworkError::LocalHostname);
    }
    Ok(())
}

fn has_sensitive_query_parameter(url: &Url) -> bool {
    const SENSITIVE: &[&str] = &[
        "api_key", "apikey", "key", "token", "access_token", "secret", "password",
        "passwd", "pwd", "auth", "authorization", "session", "sid", "signature",
        "sig", "credential",
    ];
    url.query_pairs().any(|(key, _)| {
        let normalized = key.to_ascii_lowercase();
        SENSITIVE.iter().any(|candidate| *candidate == normalized)
    })
}

fn ipv4_in_subnet(address: Ipv4Addr, network: Ipv4Addr, prefix: u8) -> bool {
    let mask = if prefix == 0 { 0 } else { u32::MAX << (32 - prefix) };
    (u32::from(address) & mask) == (u32::from(network) & mask)
}

fn is_public_ipv4(ip: Ipv4Addr) -> bool {
    if ip.is_private() || ip.is_loopback() || ip.is_link_local()
        || ip.is_broadcast() || ip.is_unspecified() || ip.is_multicast()
    {
        return false;
    }
    const NON_GLOBAL: &[(Ipv4Addr, u8)] = &[
        (Ipv4Addr::new(0, 0, 0, 0), 8),
        (Ipv4Addr::new(100, 64, 0, 0), 10),
        (Ipv4Addr::new(192, 0, 0, 0), 24),
        (Ipv4Addr::new(192, 0, 2, 0), 24),
        (Ipv4Addr::new(192, 88, 99, 0), 24),
        (Ipv4Addr::new(198, 18, 0, 0), 15),
        (Ipv4Addr::new(198, 51, 100, 0), 24),
        (Ipv4Addr::new(203, 0, 113, 0), 24),
        (Ipv4Addr::new(224, 0, 0, 0), 4),
        (Ipv4Addr::new(240, 0, 0, 0), 4),
    ];
    !NON_GLOBAL.iter().any(|(network, prefix)| ipv4_in_subnet(ip, *network, *prefix))
}

fn is_public_ipv6(ip: Ipv6Addr) -> bool {
    if let Some(mapped) = ip.to_ipv4_mapped() { return is_public_ipv4(mapped); }
    if ip.is_loopback() || ip.is_unspecified() || ip.is_multicast() { return false; }
    let octets = ip.octets();
    if octets[0] & 0xe0 != 0x20 { return false; } // Global unicast 2000::/3 only.
    // 6to4 embeds an arbitrary IPv4 destination in 2002::/16. Do not let
    // a globally routed relay turn a private/loopback IPv4 target into SSRF.
    if octets[0] == 0x20 && octets[1] == 0x02 { return false; }
    if octets[0] == 0x20 && octets[1] == 0x01
        && ((octets[2] == 0x0d && octets[3] == 0xb8)
            || (octets[2] == 0x00
                && (octets[3] <= 0x02
                    || octets[3] & 0xf0 == 0x10
                    || octets[3] & 0xf0 == 0x20)))
    {
        return false;
    } // Documentation, protocol assignments, benchmarking and ORCHID ranges.
    true
}
pub fn is_public_ip(ip: IpAddr) -> bool {
    match ip { IpAddr::V4(ip) => is_public_ipv4(ip), IpAddr::V6(ip) => is_public_ipv6(ip) }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;

    #[derive(Default)]
    struct FakeResolver { routes: BTreeMap<String, Vec<SocketAddr>> }
    impl ResearchResolver for FakeResolver {
        fn resolve(&self, host: &str, port: u16) -> io::Result<Vec<SocketAddr>> {
            Ok(self.routes.get(host).cloned().unwrap_or_default().into_iter()
                .map(|mut address| { address.set_port(port); address }).collect())
        }
    }
    fn addr(value: &str) -> SocketAddr { format!("{value}:443").parse().unwrap() }
    fn policy() -> ResearchNetworkPolicy { ResearchNetworkPolicy::new(NetworkLimits::default()) }

    #[test]
    fn accepts_public_literal_and_dns_addresses_and_drops_fragments() {
        let resolver = FakeResolver { routes: BTreeMap::from([
            ("example.com".into(), vec![addr("93.184.216.34")]),
        ])};
        let target = policy().prepare("https://example.com/article#section", &resolver).unwrap();
        assert_eq!(target.url().as_str(), "https://example.com/article");
        assert_eq!(target.addresses(), &[addr("93.184.216.34")]);
        assert!(policy().prepare("https://93.184.216.34/path", &resolver).is_ok());
    }

    #[test]
    fn refuses_local_single_label_and_internal_hostnames() {
        let resolver = FakeResolver::default();
        for host in ["localhost", "printer", "router.local", "service.internal",
            "nas.lan", "machine.home.arpa", "intranet.corp"]
        {
            assert_eq!(policy().prepare(&format!("https://{host}/"), &resolver).unwrap_err(),
                NetworkError::LocalHostname, "{host}");
        }
    }

    #[test]
    fn refuses_private_reserved_and_documentation_ipv4_literals() {
        for ip in ["0.1.2.3", "10.0.0.1", "100.64.0.1", "127.0.0.1", "169.254.1.2",
            "172.16.0.1", "192.0.0.8", "192.0.2.1", "192.88.99.1", "192.168.1.1",
            "198.18.0.1", "198.51.100.2", "203.0.113.1", "224.0.0.1", "240.0.0.1",
            "255.255.255.255"]
        {
            assert!(!is_public_ip(ip.parse().unwrap()), "{ip}");
        }
    }

    #[test]
    fn refuses_local_and_non_global_ipv6_literals() {
        for ip in ["::", "::1", "::ffff:127.0.0.1", "fc00::1", "fe80::1",
            "ff02::1", "2001:db8::1", "2001:0::1", "2001:2::1", "2001:10::1", "2001:20::1"]
        {
            assert!(!is_public_ip(ip.parse().unwrap()), "{ip}");
        }
        assert!(is_public_ip("2606:4700:4700::1111".parse().unwrap()));
    }

    #[test]
    fn refuses_6to4_ipv6_addresses_that_can_embed_private_ipv4_destinations() {
        for ip in ["2002:7f00:0001::1", "2002:0a00:0001::1", "2002:a9fe:0101::1", "2002:c0a8:0001::1"] {
            assert!(!is_public_ip(ip.parse().unwrap()), "{ip}");
        }
        assert!(is_public_ip("2606:4700:4700::1111".parse().unwrap()));
    }

    #[test]
    fn refuses_any_dns_answer_set_containing_a_non_public_address() {
        let resolver = FakeResolver { routes: BTreeMap::from([
            ("mixed.example".into(), vec![addr("93.184.216.34"), addr("127.0.0.1")]),
        ])};
        assert_eq!(policy().prepare("https://mixed.example", &resolver),
            Err(NetworkError::NonPublicAddress));
    }

    #[test]
    fn refuses_credentials_sensitive_query_parameters_and_unsafe_ports() {
        let resolver = FakeResolver::default();
        for url in ["https://user:pass@example.com/", "https://example.com/?api_key=secret",
            "https://example.com/?TOKEN=secret", "https://example.com:22/", "file:///etc/passwd"]
        {
            assert!(policy().prepare(url, &resolver).is_err(), "{url}");
        }
    }

    #[test]
    fn every_redirect_is_resolved_and_rechecked_before_becoming_current() {
        let resolver = FakeResolver { routes: BTreeMap::from([
            ("public.example".into(), vec![addr("93.184.216.34")]),
            ("internal.example".into(), vec![addr("10.0.0.7")]),
        ])};
        let initial = policy().prepare("https://public.example/start", &resolver).unwrap();
        let mut chain = RedirectChain::new(initial);
        assert_eq!(policy().redirect(&mut chain, "/next", &resolver).unwrap().url().as_str(),
            "https://public.example/next");
        assert_eq!(policy().redirect(&mut chain, "https://internal.example/admin", &resolver),
            Err(NetworkError::NonPublicAddress));
        assert_eq!(chain.redirects_followed(), 1);
        assert_eq!(chain.current().host(), "public.example");
    }

    #[test]
    fn redirect_loops_and_excessive_redirects_are_rejected() {
        let resolver = FakeResolver { routes: BTreeMap::from([
            ("example.com".into(), vec![addr("93.184.216.34")]),
        ])};
        let initial = policy().prepare("https://example.com/start", &resolver).unwrap();
        let mut chain = RedirectChain::new(initial);
        assert_eq!(policy().redirect(&mut chain, "/start", &resolver), Err(NetworkError::RedirectLoop));
        let mut chain = RedirectChain::new(policy().prepare("https://example.com/start", &resolver).unwrap());
        for index in 0..MAX_REDIRECTS {
            policy().redirect(&mut chain, &format!("/page-{index}"), &resolver).unwrap();
        }
        assert_eq!(policy().redirect(&mut chain, "/last", &resolver), Err(NetworkError::TooManyRedirects));
    }

    #[test]
    fn network_limits_cannot_exceed_hard_caps() {
        let bounded = NetworkLimits {
            max_redirects: 100,
            max_response_bytes: usize::MAX,
            connect_timeout: Duration::from_secs(60),
            total_timeout: Duration::from_secs(300),
        }.bounded();
        assert_eq!(bounded.max_redirects, MAX_REDIRECTS);
        assert_eq!(bounded.max_response_bytes, MAX_RESPONSE_BYTES);
        assert_eq!(bounded.connect_timeout, Duration::from_secs(15));
        assert_eq!(bounded.total_timeout, TOTAL_TIMEOUT);
    }
}
