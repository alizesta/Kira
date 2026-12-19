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
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{mpsc, Arc};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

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

const BODY_READ_POLL_INTERVAL: Duration = Duration::from_millis(500);
const BODY_CLOSE_GRACE: Duration = Duration::from_millis(750);
const MAX_BODY_WORKERS: usize = 8;

/// A hard process-wide bound. A permit belongs to the actual reader thread and is released
/// only when that thread exits, never when its caller stops waiting.
struct BodyWorkerSlots {
    active: AtomicUsize,
    maximum: usize,
}

impl BodyWorkerSlots {
    const fn new(maximum: usize) -> Self {
        Self { active: AtomicUsize::new(0), maximum }
    }

    fn try_acquire(&self) -> Option<BodyWorkerPermit<'_>> {
        let mut active = self.active.load(Ordering::Acquire);
        loop {
            if active >= self.maximum { return None; }
            match self.active.compare_exchange_weak(
                active, active + 1, Ordering::AcqRel, Ordering::Acquire,
            ) {
                Ok(_) => return Some(BodyWorkerPermit(self)),
                Err(actual) => active = actual,
            }
        }
    }

    #[cfg(test)]
    fn active(&self) -> usize { self.active.load(Ordering::Acquire) }
}

struct BodyWorkerPermit<'a>(&'a BodyWorkerSlots);

impl Drop for BodyWorkerPermit<'_> {
    fn drop(&mut self) { self.0.active.fetch_sub(1, Ordering::Release); }
}

static BODY_WORKERS: BodyWorkerSlots = BodyWorkerSlots::new(MAX_BODY_WORKERS);

/// Reads in short socket-timeout intervals so cancellation and the absolute hop deadline are
/// observed even when a peer keeps a read alive with occasional bytes.
fn pump(
    mut reader: impl Read,
    tx: mpsc::SyncSender<Result<Vec<u8>, io::ErrorKind>>,
    closed: &AtomicBool,
    total_deadline: Instant,
    idle_timeout: Duration,
) {
    let mut idle_deadline = Instant::now() + idle_timeout;
    let mut buf = [0u8; 16 * 1024];
    loop {
        if closed.load(Ordering::SeqCst) { break; }
        let now = Instant::now();
        if now >= total_deadline || now >= idle_deadline {
            let _ = tx.send(Err(io::ErrorKind::TimedOut));
            break;
        }
        match reader.read(&mut buf) {
            Ok(0) => { let _ = tx.send(Ok(Vec::new())); break; }
            Ok(n) => {
                idle_deadline = Instant::now() + idle_timeout;
                if closed.load(Ordering::SeqCst) || tx.send(Ok(buf[..n].to_vec())).is_err() { break; }
            }
            Err(error) if matches!(error.kind(), io::ErrorKind::TimedOut | io::ErrorKind::WouldBlock) => {
                // This is the short polling timeout, not the fetch timeout. Re-check deadlines and close.
                continue;
            }
            Err(error) => { let _ = tx.send(Err(error.kind())); break; }
        }
    }
}

struct ChannelBody {
    rx: Option<mpsc::Receiver<Result<Vec<u8>, io::ErrorKind>>>,
    worker_done: Option<mpsc::Receiver<()>>,
    worker: Option<JoinHandle<()>>,
    done: bool,
    closed: Arc<AtomicBool>,
}

impl BodyStream for ChannelBody {
    fn next_chunk(&mut self, wait: Duration) -> Result<ChunkEvent, TransportError> {
        if self.done { return Ok(ChunkEvent::End); }
        let event = match self.rx.as_ref() {
            Some(rx) => rx.recv_timeout(wait),
            None => return Ok(ChunkEvent::End),
        };
        match event {
            Ok(Ok(chunk)) if chunk.is_empty() => { self.done = true; Ok(ChunkEvent::End) }
            Ok(Ok(chunk)) => Ok(ChunkEvent::Data(chunk)),
            Ok(Err(kind)) => {
                self.done = true;
                Err(if matches!(kind, io::ErrorKind::TimedOut | io::ErrorKind::WouldBlock) {
                    TransportError::Timeout
                } else { TransportError::Interrupted })
            }
            Err(mpsc::RecvTimeoutError::Timeout) => Ok(ChunkEvent::Timeout),
            Err(mpsc::RecvTimeoutError::Disconnected) => { self.done = true; Ok(ChunkEvent::End) }
        }
    }

    fn close(&mut self) {
        self.done = true;
        self.closed.store(true, Ordering::SeqCst);
        // Drop the receiver first: a worker blocked on a bounded send is released immediately.
        self.rx.take();
        let worker_finished = match self.worker_done.take() {
            Some(done) => !matches!(done.recv_timeout(BODY_CLOSE_GRACE), Err(mpsc::RecvTimeoutError::Timeout)),
            None => self.worker.as_ref().map(JoinHandle::is_finished).unwrap_or(true),
        };
        if worker_finished {
            if let Some(worker) = self.worker.take() { let _ = worker.join(); }
        } else {
            // The permit stays with a detached worker until it really exits; the global cap
            // prevents repeated cancellation from creating an unbounded number of reader threads.
            self.worker.take();
        }
    }
}
impl HttpTransport for UreqTransport {
    fn get(&self, request: &HopRequest) -> Result<HopResponse, TransportError> {
        let Some(ip) = request.pinned.first().copied() else {
            return Err(TransportError::Connect);
        };
        if request.read_timeout.is_zero() || request.total_timeout.is_zero() {
            return Err(TransportError::Timeout);
        }
        // One absolute budget is created before the HTTP exchange and is never restarted for the body worker.
        let total_deadline = Instant::now() + request.total_timeout;
        let agent = ureq::AgentBuilder::new()
            .redirects(0)
            .resolver(PinnedResolver(ip))
            .timeout_connect(request.connect_timeout)
            // Individual socket reads are bounded so close/deadline checks cannot wait 15 seconds.
            .timeout_read(BODY_READ_POLL_INTERVAL)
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
        if total_deadline <= Instant::now() {
            return Err(TransportError::Timeout);
        }
        let permit = BODY_WORKERS.try_acquire().ok_or(TransportError::WorkerLimit)?;
        let (tx, rx) = mpsc::sync_channel::<Result<Vec<u8>, io::ErrorKind>>(2);
        let (done_tx, done_rx) = mpsc::sync_channel(1);
        let closed = Arc::new(AtomicBool::new(false));
        let worker_closed = closed.clone();
        let idle_timeout = request.read_timeout;
        let worker = thread::Builder::new()
            .name("kira-web-fetch-reader".into())
            .spawn(move || {
                let _permit = permit;
                pump(response.into_reader(), tx, &worker_closed, total_deadline, idle_timeout);
                let _ = done_tx.send(());
            })
            .map_err(|_| TransportError::Connect)?;
        Ok(HopResponse {
            status,
            location,
            content_type,
            content_length,
            encoding,
            peer: PeerEvidence::Direct(ip),
            body: Box::new(ChannelBody {
                rx: Some(rx),
                worker_done: Some(done_rx),
                worker: Some(worker),
                done: false,
                closed,
            }),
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

    fn slow_drip_server(requests: usize) -> (u16, JoinHandle<()>) {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
        let port = listener.local_addr().expect("addr").port();
        let server = thread::spawn(move || {
            for _ in 0..requests {
                let Ok((mut socket, _)) = listener.accept() else { return; };
                let mut request = [0u8; 4096];
                let _ = socket.read(&mut request);
                let _ = socket.write_all(
                    b"HTTP/1.1 200 OK\r\nContent-Type: text/plain\r\nContent-Length: 104857600\r\nConnection: keep-alive\r\n\r\n",
                );
                let Ok(observer) = socket.try_clone() else { return; };
                let _ = observer.set_read_timeout(Some(Duration::from_millis(50)));
                let observer = thread::spawn(move || {
                    let mut byte = [0u8; 1];
                    loop {
                        match observer.read(&mut byte) {
                            Ok(0) => break,
                            Ok(_) => {},
                            Err(error) if matches!(error.kind(), io::ErrorKind::TimedOut | io::ErrorKind::WouldBlock) => {},
                            Err(_) => break,
                        }
                    }
                });
                for _ in 0..300 {
                    if observer.is_finished() { break; }
                    thread::sleep(Duration::from_millis(10));
                    if socket.write_all(&[b'x'; 4096]).is_err() { break; }
                }
                drop(socket);
                let _ = observer.join();
            }
        });
        (port, server)
    }

    fn request(port: u16, pinned: Vec<IpAddr>) -> HopRequest {
        HopRequest {
            url: Url::parse(&format!("http://pinned.invalid:{port}/x")).expect("url"),
            headers: vec![("Accept", "text/html".to_owned())],
            pinned,
            connect_timeout: Duration::from_secs(2),
            read_timeout: Duration::from_secs(2),
            total_timeout: Duration::from_secs(3),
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
    #[test]
    fn slow_drip_worker_stops_at_the_absolute_total_deadline() {
        let (port, server) = slow_drip_server(1);
        let baseline = BODY_WORKERS.active();
        let lo: IpAddr = "127.0.0.1".parse().expect("ip");
        let mut req = request(port, vec![lo]);
        req.total_timeout = Duration::from_millis(300);
        let started = Instant::now();
        let response = UreqTransport.get(&req).expect("response headers");
        let mut body = response.body;
        let mut received = false;
        let mut timed_out = false;
        loop {
            match body.next_chunk(Duration::from_millis(50)) {
                Ok(ChunkEvent::Data(_)) => received = true,
                Ok(ChunkEvent::Timeout) => {},
                Ok(ChunkEvent::End) => break,
                Err(TransportError::Timeout) => { timed_out = true; break; },
                Err(error) => panic!("unexpected body error: {error:?}"),
            }
        }
        assert!(received, "server should have delivered slow-drip chunks");
        assert!(timed_out, "absolute deadline must terminate the reader");
        body.close();
        assert!(started.elapsed() < Duration::from_millis(1200), "reader exceeded bounded cleanup: {:?}", started.elapsed());
        assert_eq!(BODY_WORKERS.active(), baseline, "reader worker must be joined");
        server.join().expect("slow-drip server");
    }

    #[test]
    fn repeated_cancellation_reaps_slow_drip_reader_workers() {
        const REQUESTS: usize = 6;
        let (port, server) = slow_drip_server(REQUESTS);
        let baseline = BODY_WORKERS.active();
        let lo: IpAddr = "127.0.0.1".parse().expect("ip");
        for _ in 0..REQUESTS {
            let response = UreqTransport.get(&request(port, vec![lo])).expect("response headers");
            let mut body = response.body;
            assert!(matches!(body.next_chunk(Duration::from_secs(1)), Ok(ChunkEvent::Data(_))));
            let closed_at = Instant::now();
            body.close();
            assert!(closed_at.elapsed() <= BODY_CLOSE_GRACE + Duration::from_millis(100));
            assert_eq!(BODY_WORKERS.active(), baseline, "cancelled worker did not exit");
        }
        server.join().expect("slow-drip server");
    }


}
ener.local_addr().expect("addr").port();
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

    #[test]
    fn slow_drip_worker_stops_at_the_absolute_total_deadline() {
        let (port, server) = slow_drip_server(1);
        let baseline = BODY_WORKERS.active();
        let lo: IpAddr = "127.0.0.1".parse().expect("ip");
        let mut req = request(port, vec![lo]);
        req.total_timeout = Duration::from_millis(300);
        let started = Instant::now();
        let response = UreqTransport.get(&req).expect("response headers");
        let mut body = response.body;
        let mut received = false;
        let mut timed_out = false;
        loop {
            match body.next_chunk(Duration::from_millis(50)) {
                Ok(ChunkEvent::Data(_)) => received = true,
                Ok(ChunkEvent::Timeout) => {},
                Ok(ChunkEvent::End) => break,
                Err(TransportError::Timeout) => { timed_out = true; break; },
                Err(error) => panic!("unexpected body error: {error:?}"),
            }
        }
        assert!(received, "server should have delivered slow-drip chunks");
        assert!(timed_out, "absolute deadline must terminate the reader");
        body.close();
        assert!(started.elapsed() < Duration::from_millis(1200), "reader exceeded bounded cleanup: {:?}", started.elapsed());
        assert_eq!(BODY_WORKERS.active(), baseline, "reader worker must be joined");
        server.join().expect("slow-drip server");
    }

    #[test]
    fn repeated_cancellation_reaps_slow_drip_reader_workers() {
        const REQUESTS: usize = 6;
        let (port, server) = slow_drip_server(REQUESTS);
        let baseline = BODY_WORKERS.active();
        let lo: IpAddr = "127.0.0.1".parse().expect("ip");
        for _ in 0..REQUESTS {
            let response = UreqTransport.get(&request(port, vec![lo])).expect("response headers");
            let mut body = response.body;
            assert!(matches!(body.next_chunk(Duration::from_secs(1)), Ok(ChunkEvent::Data(_))));
            let closed_at = Instant::now();
            body.close();
            assert!(closed_at.elapsed() <= BODY_CLOSE_GRACE + Duration::from_millis(100));
            assert_eq!(BODY_WORKERS.active(), baseline, "cancelled worker did not exit");
        }
        server.join().expect("slow-drip server");
    }

}

#[cfg(test)]
mod pump_tests {
    use super::*;
    use std::sync::atomic::AtomicUsize;

    struct Drip(Arc<AtomicUsize>);
    impl Read for Drip {
        fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
            thread::sleep(Duration::from_millis(20));
            self.0.fetch_add(1, Ordering::SeqCst);
            buf[0] = 1;
            Ok(1)
        }
    }

    #[test]
    fn worker_enforces_the_absolute_deadline_even_when_reads_keep_succeeding() {
        let (tx, rx) = mpsc::sync_channel(16);
        let started = Instant::now();
        pump(Drip(Arc::new(AtomicUsize::new(0))), tx, &AtomicBool::new(false), started + Duration::from_millis(100), Duration::from_secs(5));
        assert!(started.elapsed() < Duration::from_millis(400));
        assert!(rx.try_iter().any(|e| matches!(e, Err(io::ErrorKind::TimedOut))));
    }

    #[test]
    fn worker_slots_are_a_hard_limit_and_release_only_when_worker_drops_lease() {
        let slots = BodyWorkerSlots::new(2);
        let first = slots.try_acquire().expect("first slot");
        let second = slots.try_acquire().expect("second slot");
        assert_eq!(slots.active(), 2);
        assert!(slots.try_acquire().is_none());
        drop(first);
        assert_eq!(slots.active(), 1);
        let third = slots.try_acquire().expect("released slot");
        drop(second);
        assert_eq!(slots.active(), 1);
        drop(third);
        assert_eq!(slots.active(), 0);
    }
}
