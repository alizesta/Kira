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
use crate::resolver::PeerEvidence;
use std::io::{self, Read};
use std::net::{IpAddr, SocketAddr};
use std::sync::mpsc;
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
        std::thread::spawn(move || {
            let mut reader = response.into_reader();
            let mut buf = [0u8; 16 * 1024];
            loop {
                match reader.read(&mut buf) {
                    Ok(0) => {
                        let _ = tx.send(Ok(Vec::new()));
                        break;
                    }
                    Ok(n) => {
                        if tx.send(Ok(buf[..n].to_vec())).is_err() {
                            break;
                        }
                    }
                    Err(e) => {
                        let _ = tx.send(Err(e.kind()));
                        break;
                    }
                }
            }
        });
        Ok(HopResponse {
            status,
            location,
            content_type,
            content_length,
            encoding,
            peer: PeerEvidence::Direct(ip),
            body: Box::new(ChannelBody { rx, done: false }),
        })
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
