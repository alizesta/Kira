//! `HttpTransport` over `ureq` 2.x (feature `ureq-adapter`).
//!
//! Guarantees required by the port: one request per call, redirects off, no cookie jar (the
//! `cookies` feature of ureq is not enabled), no headers except `HopRequest::headers`, and a
//! connection ONLY to the validated address. The name is resolved by a resolver that returns
//! the single pinned address, so the peer is known and reported as `PeerEvidence::Direct`.
//!
//! Not supported (fails closed with `TransportError::Connect`): proxy mode (`pinned` empty). A
//! proxy adapter must prove its own peer/redirect behavior before it is added.
use crate::fetch::{
    BodyStream, ChunkEvent, HopRequest, HopResponse, HttpTransport, TransportError,
};
use crate::mcp::http::{McpPost, PostReply};
use crate::mcp::protocol::McpError;
use crate::mcp::sse::MAX_STREAM;
use crate::resolver::{check_destination, HostResolver, PeerEvidence};
use crate::url_policy::clean_url;
use std::io::{self, Read};
use std::net::{IpAddr, SocketAddr};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc};
use std::time::Duration;

struct PinnedResolver(IpAddr);

impl ureq::Resolver for PinnedResolver {
    fn resolve(&self, netloc: &str) -> io::Result<Vec<SocketAddr>> {
        let port = netloc
            .rsplit_once(':')
            .and_then(|(_, p)| p.parse::<u16>().ok())
            .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "no port"))?;
        Ok(vec![SocketAddr::new(self.0, port)])
    }
}

#[derive(Default)]
pub struct UreqTransport;

fn map_error(error: &ureq::Error) -> TransportError {
    match error {
        ureq::Error::Transport(t) => match t.kind() {
            ureq::ErrorKind::Io => {
                let timed_out = std::error::Error::source(t)
                    .and_then(|s| s.downcast_ref::<io::Error>())
                    .is_some_and(|e| {
                        matches!(
                            e.kind(),
                            io::ErrorKind::TimedOut | io::ErrorKind::WouldBlock
                        )
                    });
                if timed_out {
                    TransportError::Timeout
                } else {
                    TransportError::Connect
                }
            }
            ureq::ErrorKind::ConnectionFailed | ureq::ErrorKind::Dns => TransportError::Connect,
            _ => TransportError::Tls,
        },
        ureq::Error::Status(..) => TransportError::Connect,
    }
}

/// Reads on a worker thread so `next_chunk(wait)` honors its own deadline whatever the socket does.
struct ChannelBody {
    rx: mpsc::Receiver<Result<Vec<u8>, io::ErrorKind>>,
    done: bool,
    /// Set by `close`; the worker checks it after every read and drops the connection.
    closed: Arc<AtomicBool>,
}

/// Worker loop: stops (and so drops the connection) when the body is closed, the absolute
/// deadline passes, the receiver is gone, or the stream ends. A blocked read can only end
/// by data/timeout, but the next return always terminates the worker.
fn pump(
    mut reader: impl Read,
    tx: mpsc::SyncSender<Result<Vec<u8>, io::ErrorKind>>,
    closed: &AtomicBool,
    deadline: std::time::Instant,
) {
    let mut buf = [0u8; 16 * 1024];
    loop {
        if closed.load(Ordering::SeqCst) || std::time::Instant::now() >= deadline {
            break;
        }
        match reader.read(&mut buf) {
            Ok(0) => {
                let _ = tx.send(Ok(Vec::new()));
                break;
            }
            Ok(n) => {
                if closed.load(Ordering::SeqCst) || tx.send(Ok(buf[..n].to_vec())).is_err() {
                    break;
                }
            }
            Err(e) => {
                let _ = tx.send(Err(e.kind()));
                break;
            }
        }
    }
}

impl BodyStream for ChannelBody {
    fn next_chunk(&mut self, wait: Duration) -> Result<ChunkEvent, TransportError> {
        if self.done {
            return Ok(ChunkEvent::End);
        }
        match self.rx.recv_timeout(wait) {
            Ok(Ok(chunk)) if chunk.is_empty() => {
                self.done = true;
                Ok(ChunkEvent::End)
            }
            Ok(Ok(chunk)) => Ok(ChunkEvent::Data(chunk)),
            Ok(Err(kind)) => {
                self.done = true;
                Err(
                    if matches!(kind, io::ErrorKind::TimedOut | io::ErrorKind::WouldBlock) {
                        TransportError::Timeout
                    } else {
                        TransportError::Interrupted
                    },
                )
            }
            Err(mpsc::RecvTimeoutError::Timeout) => Ok(ChunkEvent::Timeout),
            Err(mpsc::RecvTimeoutError::Disconnected) => {
                self.done = true;
                Ok(ChunkEvent::End)
            }
        }
    }

    fn close(&mut self) {
        self.done = true;
        self.closed.store(true, Ordering::SeqCst);
        // Dropping the receiver makes the worker's next send fail; it then drops the connection.
        let (_, dead) = mpsc::channel();
        self.rx = dead;
    }
}

impl HttpTransport for UreqTransport {
    fn get(&self, request: &HopRequest) -> Result<HopResponse, TransportError> {
        let Some(ip) = request.pinned.first().copied() else {
            return Err(TransportError::Connect);
        };
        let agent = ureq::AgentBuilder::new()
            .redirects(0)
            .resolver(PinnedResolver(ip))
            .timeout_connect(request.connect_timeout)
            .timeout_read(request.read_timeout)
            .build();
        let mut call = agent.get(request.url.as_str());
        for (name, value) in &request.headers {
            call = call.set(name, value);
        }
        let response = match call.call() {
            Ok(r) => r,
            Err(ureq::Error::Status(_, r)) => r,
            Err(e) => return Err(map_error(&e)),
        };
        let header = |name: &str| response.header(name).map(str::to_owned);
        let (status, location, content_type, encoding) = (
            response.status(),
            header("location"),
            header("content-type"),
            header("content-encoding"),
        );
        let content_length = header("content-length").and_then(|v| v.trim().parse().ok());
        let (tx, rx) = mpsc::sync_channel::<Result<Vec<u8>, io::ErrorKind>>(2);
        let closed = Arc::new(AtomicBool::new(false));
        let worker_closed = closed.clone();
        let deadline = std::time::Instant::now() + request.read_timeout;
        std::thread::spawn(move || pump(response.into_reader(), tx, &worker_closed, deadline));
        Ok(HopResponse {
            status,
            location,
            content_type,
            content_length,
            encoding,
            peer: PeerEvidence::Direct(ip),
            body: Box::new(ChannelBody { rx, done: false, closed }),
        })
    }
}

/// `McpPost` over ureq: the address goes through `clean_url` + `check_destination` first, the
/// connection is pinned to the validated address, redirects are off and the answer is capped at
/// `MAX_STREAM`. Proxy mode is not supported (fails closed).
pub struct UreqPost<R: HostResolver> {
    resolver: R,
}

impl<R: HostResolver> UreqPost<R> {
    pub fn new(resolver: R) -> Self {
        Self { resolver }
    }
}

fn post_error(message: &str) -> McpError {
    McpError(message.to_owned())
}

fn post_pinned_blocking(
    url: &str,
    ip: IpAddr,
    headers: &[(String, String)],
    body: &[u8],
    timeout: Duration,
) -> Result<PostReply, McpError> {
    let agent = ureq::AgentBuilder::new()
        .redirects(0)
        .resolver(PinnedResolver(ip))
        .timeout(timeout)
        .build();
    let mut call = agent.post(url);
    for (name, value) in headers {
        call = call.set(name, value);
    }
    let response = match call.send_bytes(body) {
        Ok(r) => r,
        Err(ureq::Error::Status(_, r)) => r,
        Err(_) => return Err(post_error("cannot reach the server")),
    };
    let header = |name: &str| response.header(name).map(str::to_owned);
    let (status, content_type, session_id) = (
        response.status(),
        header("content-type").unwrap_or_default(),
        header("mcp-session-id"),
    );
    let mut data = Vec::new();
    let read = response
        .into_reader()
        .take(MAX_STREAM as u64 + 1)
        .read_to_end(&mut data);
    if read.is_err() {
        return Err(post_error("server answer was interrupted"));
    }
    if data.len() > MAX_STREAM {
        return Err(post_error("server answer too large"));
    }
    Ok(PostReply {
        status,
        content_type,
        session_id,
        body: data,
    })
}

/// Blocking ureq POST runs on a bounded worker so the caller can honor cancellation
/// while the server is still sending headers or a body (BUG-067). `ureq`'s own
/// timeout bounds the worker even if the caller stops waiting.
fn post_pinned(
    url: &str,
    ip: IpAddr,
    headers: &[(String, String)],
    body: &[u8],
    timeout: Duration,
    cancel: &AtomicBool,
) -> Result<PostReply, McpError> {
    if cancel.load(Ordering::SeqCst) {
        return Err(post_error("cancelled"));
    }
    let (url, headers, body) = (url.to_owned(), headers.to_vec(), body.to_vec());
    let (tx, rx) = mpsc::sync_channel(1);
    std::thread::Builder::new()
        .name("kira-research-mcp-post".into())
        .spawn(move || {
            let reply = post_pinned_blocking(&url, ip, &headers, &body, timeout);
            let _ = tx.send(reply);
        })
        .map_err(|_| post_error("request worker could not start"))?;
    let deadline = std::time::Instant::now() + timeout;
    loop {
        if cancel.load(Ordering::SeqCst) {
            return Err(post_error("cancelled"));
        }
        let left = deadline.saturating_duration_since(std::time::Instant::now());
        if left.is_zero() {
            return Err(post_error("request timed out"));
        }
        match rx.recv_timeout(left.min(Duration::from_millis(10))) {
            Ok(reply) => return reply,
            Err(mpsc::RecvTimeoutError::Timeout) => {}
            Err(mpsc::RecvTimeoutError::Disconnected) => {
                return Err(post_error("request worker failed"));
            }
        }
    }
}

impl<R: HostResolver> McpPost for UreqPost<R> {
    fn post(
        &self,
        url: &str,
        headers: &[(String, String)],
        body: &[u8],
        timeout: Duration,
        cancel: &AtomicBool,
    ) -> Result<PostReply, McpError> {
        if cancel.load(Ordering::SeqCst) {
            return Err(post_error("cancelled"));
        }
        let parsed = clean_url(url).map_err(|e| McpError(e.to_string()))?;
        let destination = check_destination(&parsed, &self.resolver, false)
            .map_err(|e| McpError(e.to_string()))?;
        let Some(ip) = destination.pinned.first().copied() else {
            return Err(post_error("no validated address"));
        };
        post_pinned(parsed.as_str(), ip, headers, body, timeout, cancel)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    use std::net::TcpListener;
    use url::Url;

    fn serve(response: &'static [u8]) -> u16 {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
        let port = listener.local_addr().expect("addr").port();
        std::thread::spawn(move || {
            if let Ok((mut s, _)) = listener.accept() {
                let mut buf = [0u8; 2048];
                let _ = s.read(&mut buf);
                let _ = s.write_all(response);
            }
        });
        port
    }

    fn request(port: u16, pinned: Vec<IpAddr>) -> HopRequest {
        HopRequest {
            url: Url::parse(&format!("http://pinned.invalid:{port}/x")).expect("url"),
            headers: vec![("Accept", "text/html".to_owned())],
            pinned,
            connect_timeout: Duration::from_secs(2),
            read_timeout: Duration::from_secs(2),
        }
    }

    #[test]
    fn connects_only_to_the_pinned_address_and_streams_the_body() {
        let port = serve(b"HTTP/1.1 200 OK\r\nContent-Type: text/html\r\nContent-Length: 5\r\nConnection: close\r\n\r\nhello");
        let lo: IpAddr = "127.0.0.1".parse().expect("ip");
        let resp = UreqTransport
            .get(&request(port, vec![lo]))
            .expect("response");
        assert_eq!(resp.status, 200);
        assert_eq!(resp.peer, PeerEvidence::Direct(lo));
        assert_eq!(resp.content_length, Some(5));
        let mut body = resp.body;
        let mut got = Vec::new();
        loop {
            match body.next_chunk(Duration::from_secs(2)).expect("chunk") {
                ChunkEvent::Data(d) => got.extend(d),
                ChunkEvent::End => break,
                ChunkEvent::Timeout => panic!("timeout"),
            }
        }
        assert_eq!(got, b"hello");
        body.close();
        body.close();
    }

    #[test]
    fn redirects_and_error_statuses_are_returned_not_followed() {
        let port = serve(b"HTTP/1.1 302 Found\r\nLocation: http://127.0.0.1:1/\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
        let lo: IpAddr = "127.0.0.1".parse().expect("ip");
        let resp = UreqTransport
            .get(&request(port, vec![lo]))
            .expect("response");
        assert_eq!(resp.status, 302);
        assert_eq!(resp.location.as_deref(), Some("http://127.0.0.1:1/"));
        let port = serve(b"HTTP/1.1 503 Busy\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
        let resp = UreqTransport
            .get(&request(port, vec![lo]))
            .expect("response");
        assert_eq!(resp.status, 503);
    }

    #[test]
    fn mcp_post_pins_caps_and_refuses_internal_addresses() {
        let lo: IpAddr = "127.0.0.1".parse().expect("ip");
        let port = serve(b"HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nMcp-Session-Id: s1\r\nContent-Length: 2\r\nConnection: close\r\n\r\n{}");
        let url = format!("http://pinned.invalid:{port}/mcp");
        let h = vec![("Content-Type".to_owned(), "application/json".to_owned())];
        let r = post_pinned(
            &url,
            lo,
            &h,
            b"{}",
            Duration::from_secs(2),
            &AtomicBool::new(false),
        )
        .expect("reply");
        assert_eq!((r.status, r.session_id.as_deref()), (200, Some("s1")));
        assert_eq!(r.body, b"{}");
        // The public entry point applies the network policy before any connection.
        let post = UreqPost::new(crate::resolver::SystemResolver);
        let cancel = AtomicBool::new(false);
        for bad in [
            "http://127.0.0.1:8080/mcp",
            "http://10.0.0.1/mcp",
            "ftp://x.example/",
        ] {
            let err = post
                .post(bad, &h, b"{}", Duration::from_secs(1), &cancel)
                .err();
            assert!(err.is_some(), "{bad}");
        }
        cancel.store(true, Ordering::SeqCst);
        let err = post.post(
            "https://x.example/",
            &h,
            b"{}",
            Duration::from_secs(1),
            &cancel,
        );
        assert_eq!(err.err().map(|e| e.0), Some("cancelled".to_owned()));
    }

    #[test]
    fn mcp_post_cancellation_returns_while_the_server_stalls() {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
        let port = listener.local_addr().expect("addr").port();
        let server = std::thread::spawn(move || {
            if let Ok((mut socket, _)) = listener.accept() {
                let mut buffer = [0u8; 2048];
                let _ = socket.read(&mut buffer);
                std::thread::sleep(Duration::from_millis(350));
            }
        });
        let lo: IpAddr = "127.0.0.1".parse().expect("ip");
        let url = format!("http://pinned.invalid:{port}/mcp");
        let h = vec![("Content-Type".to_owned(), "application/json".to_owned())];
        let cancel = Arc::new(AtomicBool::new(false));
        let toggler = cancel.clone();
        let trigger = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(40));
            toggler.store(true, Ordering::SeqCst);
        });
        let started = std::time::Instant::now();
        let error = post_pinned(
            &url,
            lo,
            &h,
            b"{}",
            Duration::from_secs(5),
            &cancel,
        )
        .err()
        .expect("cancelled request must fail");
        trigger.join().unwrap();
        assert_eq!(error.0, "cancelled");
        assert!(
            started.elapsed() < Duration::from_secs(1),
            "cancel should not wait for the stalled server"
        );
        server.join().unwrap();
    }

    #[test]
    fn proxy_mode_and_refused_connections_fail_closed() {
        assert_eq!(
            UreqTransport.get(&request(80, vec![])).err(),
            Some(TransportError::Connect)
        );
        let lo: IpAddr = "127.0.0.1".parse().expect("ip");
        assert_eq!(
            UreqTransport.get(&request(1, vec![lo])).err(),
            Some(TransportError::Connect)
        );
    }
}

#[cfg(test)]
mod pump_tests {
    use super::*;
    use std::sync::atomic::AtomicUsize;

    struct Drip(Arc<AtomicUsize>);
    impl Read for Drip {
        fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
            std::thread::sleep(Duration::from_millis(20));
            self.0.fetch_add(1, Ordering::SeqCst);
            buf[0] = 1;
            Ok(1)
        }
    }

    #[test]
    fn close_stops_the_worker_at_its_next_read() {
        let reads = Arc::new(AtomicUsize::new(0));
        let (tx, rx) = mpsc::sync_channel(2);
        let closed = Arc::new(AtomicBool::new(false));
        let mut body = ChannelBody { rx, done: false, closed: closed.clone() };
        let (r, c) = (reads.clone(), closed.clone());
        let worker = std::thread::spawn(move || {
            pump(Drip(r), tx, &c, std::time::Instant::now() + Duration::from_secs(60))
        });
        assert!(matches!(body.next_chunk(Duration::from_secs(1)), Ok(ChunkEvent::Data(_))));
        body.close();
        worker.join().unwrap();
        assert!(reads.load(Ordering::SeqCst) <= 4);
    }

    #[test]
    fn worker_stops_at_the_absolute_deadline() {
        let (tx, _rx) = mpsc::sync_channel(1000);
        let started = std::time::Instant::now();
        pump(
            Drip(Arc::new(AtomicUsize::new(0))),
            tx,
            &AtomicBool::new(false),
            std::time::Instant::now() + Duration::from_millis(100),
        );
        assert!(started.elapsed() < Duration::from_secs(1));
    }
}
