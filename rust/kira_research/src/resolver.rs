//! Destination checks that need DNS: the answer is validated before any connection, and the
//! connected peer is validated after it (port of `check_host` / `_peer_blocked`).
//!
//! Two improvements over the Python original: an empty DNS answer fails closed, and the validated
//! addresses are returned (`Destination::pinned`) so a transport can connect to exactly those
//! addresses instead of resolving the name a second time (DNS rebinding).
use crate::error::GuardError;
use crate::url_policy::{check_host_syntax, ip_blocked, HostKind};
use std::net::{IpAddr, Ipv4Addr, ToSocketAddrs};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::time::Duration;
use url::Url;

/// The address that Iranian ISPs return for filtered sites (`10.10.34.0/24`).
const CENSOR_NET: (Ipv4Addr, u8) = (Ipv4Addr::new(10, 10, 34, 0), 24);

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ResolveError;

pub trait HostResolver: Send + Sync {
    fn resolve(&self, host: &str, port: u16) -> Result<Vec<IpAddr>, ResolveError>;

    /// Resolve but give up after `wait` or as soon as `cancel` is set. The default delegates
    /// to `resolve` (for resolvers that are already non-blocking, such as test doubles).
    fn resolve_bounded(
        &self,
        host: &str,
        port: u16,
        _wait: Duration,
        _cancel: &AtomicBool,
    ) -> Result<Vec<IpAddr>, ResolveError> {
        self.resolve(host, port)
    }
}

/// Lookups still blocked inside the OS resolver; capped so slow DNS cannot pile up threads.
static DNS_IN_FLIGHT: AtomicUsize = AtomicUsize::new(0);
const MAX_DNS_IN_FLIGHT: usize = 8;

struct DnsSlot;
impl Drop for DnsSlot {
    fn drop(&mut self) {
        DNS_IN_FLIGHT.fetch_sub(1, Ordering::SeqCst);
    }
}

/// Operating-system resolver. Blocking and not cancellable; callers run it off the UI thread.
#[derive(Clone, Copy, Debug, Default)]
pub struct SystemResolver;

impl HostResolver for SystemResolver {
    fn resolve(&self, host: &str, port: u16) -> Result<Vec<IpAddr>, ResolveError> {
        (host, port)
            .to_socket_addrs()
            .map(|it| it.map(|sa| sa.ip()).collect())
            .map_err(|_| ResolveError)
    }

    fn resolve_bounded(
        &self,
        host: &str,
        port: u16,
        wait: Duration,
        cancel: &AtomicBool,
    ) -> Result<Vec<IpAddr>, ResolveError> {
        let name = host.to_owned();
        run_bounded(move || SystemResolver.resolve(&name, port), wait, cancel)
    }
}


/// Run a blocking lookup on a helper thread (capped in number) and stop waiting for it on
/// timeout or cancel; the thread ends by itself when the OS call returns.
fn run_bounded(
    lookup: impl FnOnce() -> Result<Vec<IpAddr>, ResolveError> + Send + 'static,
    wait: Duration,
    cancel: &AtomicBool,
) -> Result<Vec<IpAddr>, ResolveError> {
    if DNS_IN_FLIGHT.fetch_add(1, Ordering::SeqCst) >= MAX_DNS_IN_FLIGHT {
        DNS_IN_FLIGHT.fetch_sub(1, Ordering::SeqCst);
        return Err(ResolveError);
    }
    let slot = DnsSlot;
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::Builder::new()
        .name("kira-dns-resolve".into())
        .spawn(move || {
            let _slot = slot;
            let _ = tx.send(lookup());
        })
        .map_err(|_| ResolveError)?;
    let started = std::time::Instant::now();
    loop {
        if cancel.load(Ordering::SeqCst) || started.elapsed() >= wait {
            return Err(ResolveError);
        }
        match rx.recv_timeout(Duration::from_millis(25).min(wait)) {
            Ok(result) => return result,
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {}
            Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => return Err(ResolveError),
        }
    }
}

/// A destination that passed every pre-connection check.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Destination {
    pub host: String,
    pub port: u16,
    /// The only addresses a direct connection may use. Empty when the request goes through a
    /// proxy, because then the proxy resolves the name.
    pub pinned: Vec<IpAddr>,
}

fn in_censor_net(ip: Ipv4Addr) -> bool {
    let (net, bits) = CENSOR_NET;
    let mask = u32::MAX << (32 - u32::from(bits));
    (u32::from(ip) & mask) == (u32::from(net) & mask)
}

/// Runs the syntactic rules, then (for a name) resolves it and judges every answer. Mixed answers
/// are refused as a whole. With a proxy only the known filter sinkhole address is tolerated,
/// because an external proxy resolves the real public destination itself.
pub fn check_destination(
    url: &Url,
    resolver: &dyn HostResolver,
    proxy_enabled: bool,
) -> Result<Destination, GuardError> {
    check_destination_bounded(
        url,
        resolver,
        proxy_enabled,
        Duration::from_secs(30),
        &AtomicBool::new(false),
    )
}

/// Same as `check_destination`, but DNS observes the caller's remaining time and cancel flag.
pub fn check_destination_bounded(
    url: &Url,
    resolver: &dyn HostResolver,
    proxy_enabled: bool,
    wait: Duration,
    cancel: &AtomicBool,
) -> Result<Destination, GuardError> {
    let port = url.port_or_known_default().ok_or(GuardError::InvalidUrl)?;
    let host = match check_host_syntax(url)? {
        HostKind::Ip(ip) => {
            return Ok(Destination {
                host: ip.to_string(),
                port,
                pinned: if proxy_enabled { Vec::new() } else { vec![ip] },
            })
        }
        HostKind::Domain(name) => name,
    };

    let answers = resolver
        .resolve_bounded(&host, port, wait, cancel)
        .map_err(|_| GuardError::NameNotFound(host.clone()))?;
    if answers.is_empty() {
        return Err(GuardError::NameNotFound(host));
    }
    let mut pinned = Vec::with_capacity(answers.len());
    for answer in answers {
        let canonical = answer.to_canonical();
        if let IpAddr::V4(v4) = canonical {
            if in_censor_net(v4) {
                if proxy_enabled {
                    continue;
                }
                return Err(GuardError::FilteredByNetwork);
            }
        }
        if ip_blocked(canonical) {
            return Err(GuardError::DnsPointsInternal);
        }
        pinned.push(canonical);
    }
    if proxy_enabled {
        pinned.clear();
    }
    Ok(Destination { host, port, pinned })
}

/// What the transport can prove about the connection that actually carried a response.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PeerEvidence {
    /// The socket belongs to the proxy; the destination was validated before dispatch.
    ViaProxy,
    Direct(IpAddr),
    /// A direct connection whose peer could not be inspected is not trusted.
    Unknown,
}

pub fn check_peer(peer: PeerEvidence) -> Result<(), GuardError> {
    match peer {
        PeerEvidence::ViaProxy => Ok(()),
        PeerEvidence::Direct(ip) if !ip_blocked(ip) => Ok(()),
        PeerEvidence::Direct(_) | PeerEvidence::Unknown => Err(GuardError::PeerBlocked),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU32, Ordering};

    struct Fixed {
        answer: Result<Vec<IpAddr>, ResolveError>,
        calls: AtomicU32,
    }
    impl Fixed {
        fn new(ips: &[&str]) -> Self {
            Self {
                answer: Ok(ips.iter().map(|s| s.parse().expect("ip")).collect()),
                calls: AtomicU32::new(0),
            }
        }
    }
    impl HostResolver for Fixed {
        fn resolve(&self, _host: &str, _port: u16) -> Result<Vec<IpAddr>, ResolveError> {
            self.calls.fetch_add(1, Ordering::SeqCst);
            self.answer.clone()
        }
    }

    fn url(s: &str) -> Url {
        crate::url_policy::clean_url(s).expect("url")
    }

    #[test]
    fn dns_is_checked_even_when_a_proxy_is_enabled() {
        let r = Fixed::new(&["192.168.1.10"]);
        let err = check_destination(&url("https://example.com/"), &r, true).unwrap_err();
        assert_eq!(err, GuardError::DnsPointsInternal);
        assert_eq!(r.calls.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn public_answers_pass_and_are_pinned_only_for_direct_connections() {
        let r = Fixed::new(&["8.8.8.8", "2606:4700:4700::1111"]);
        let d = check_destination(&url("https://example.com/"), &r, false).expect("public");
        assert_eq!(d.pinned.len(), 2);
        assert_eq!(d.host, "example.com");
        assert_eq!(d.port, 443);
        let d = check_destination(&url("https://example.com/"), &r, true).expect("public");
        assert!(d.pinned.is_empty());
    }

    #[test]
    fn one_private_answer_among_public_ones_refuses_the_name() {
        let r = Fixed::new(&["8.8.8.8", "127.0.0.1"]);
        assert_eq!(
            check_destination(&url("https://example.com/"), &r, false).unwrap_err(),
            GuardError::DnsPointsInternal
        );
        let r = Fixed::new(&["8.8.8.8", "::ffff:10.0.0.1"]);
        assert_eq!(
            check_destination(&url("https://example.com/"), &r, false).unwrap_err(),
            GuardError::DnsPointsInternal
        );
    }

    #[test]
    fn proxy_tolerates_only_the_known_filter_sinkhole() {
        let r = Fixed::new(&["10.10.34.2"]);
        assert!(check_destination(&url("https://blocked.example/"), &r, true).is_ok());
        assert_eq!(
            check_destination(&url("https://blocked.example/"), &r, false).unwrap_err(),
            GuardError::FilteredByNetwork
        );
        // Other 10/8 space is never tolerated, with or without a proxy.
        let r = Fixed::new(&["10.10.35.2"]);
        assert_eq!(
            check_destination(&url("https://blocked.example/"), &r, true).unwrap_err(),
            GuardError::DnsPointsInternal
        );
    }

    #[test]
    fn unresolvable_and_empty_answers_fail_closed() {
        let r = Fixed {
            answer: Err(ResolveError),
            calls: AtomicU32::new(0),
        };
        assert_eq!(
            check_destination(&url("https://nope.example/"), &r, false).unwrap_err(),
            GuardError::NameNotFound("nope.example".into())
        );
        let r = Fixed::new(&[]);
        assert_eq!(
            check_destination(&url("https://nope.example/"), &r, false).unwrap_err(),
            GuardError::NameNotFound("nope.example".into())
        );
    }

    #[test]
    fn literal_addresses_never_touch_dns() {
        let r = Fixed::new(&["127.0.0.1"]);
        let d = check_destination(&url("https://8.8.8.8/"), &r, false).expect("public literal");
        assert_eq!(d.pinned, vec!["8.8.8.8".parse::<IpAddr>().expect("ip")]);
        assert_eq!(r.calls.load(Ordering::SeqCst), 0);
        assert!(check_destination(&url("https://127.0.0.1/"), &r, false).is_err());
        assert_eq!(r.calls.load(Ordering::SeqCst), 0);
    }

    #[test]
    fn peer_check_fails_closed_for_uninspectable_direct_connections() {
        assert!(check_peer(PeerEvidence::ViaProxy).is_ok());
        assert_eq!(
            check_peer(PeerEvidence::Unknown).unwrap_err(),
            GuardError::PeerBlocked
        );
        let private: IpAddr = "127.0.0.1".parse().expect("ip");
        let public: IpAddr = "8.8.8.8".parse().expect("ip");
        assert_eq!(
            check_peer(PeerEvidence::Direct(private)).unwrap_err(),
            GuardError::PeerBlocked
        );
        assert!(check_peer(PeerEvidence::Direct(public)).is_ok());
    }

    #[test]
    fn censor_net_boundaries() {
        assert!(in_censor_net(Ipv4Addr::new(10, 10, 34, 0)));
        assert!(in_censor_net(Ipv4Addr::new(10, 10, 34, 255)));
        assert!(!in_censor_net(Ipv4Addr::new(10, 10, 33, 255)));
        assert!(!in_censor_net(Ipv4Addr::new(10, 10, 35, 0)));
    }
}

#[cfg(test)]
mod bounded_tests {
    use super::*;

    #[test]
    fn blocked_lookup_returns_on_deadline_and_on_cancel() {
        let started = std::time::Instant::now();
        let r = run_bounded(
            || {
                std::thread::sleep(Duration::from_millis(1500));
                Ok(vec![])
            },
            Duration::from_millis(100),
            &AtomicBool::new(false),
        );
        assert!(r.is_err());
        assert!(started.elapsed() < Duration::from_millis(800));

        let started = std::time::Instant::now();
        let r = run_bounded(
            || {
                std::thread::sleep(Duration::from_millis(1500));
                Ok(vec![])
            },
            Duration::from_secs(30),
            &AtomicBool::new(true),
        );
        assert!(r.is_err());
        assert!(started.elapsed() < Duration::from_millis(800));
    }

    #[test]
    fn fast_lookup_returns_its_answer() {
        let ip: IpAddr = "93.184.216.34".parse().unwrap();
        let r = run_bounded(move || Ok(vec![ip]), Duration::from_secs(5), &AtomicBool::new(false));
        assert_eq!(r, Ok(vec![ip]));
    }
}
