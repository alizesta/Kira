//! SEC-002: on-demand test of one provider connection. The report carries only the credential
//! state, the HTTP status code and the provider name. It never carries the key, the URL, the
//! Authorization header or any response body. Redirects are not followed, so a key cannot be
//! forwarded to another host.
use crate::credential::{CredentialAvailability, ProviderValidation};
use std::time::Duration;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ConnectionReport {
    pub provider: String,
    pub availability: Option<CredentialAvailability>,
    pub validation: ProviderValidation,
    pub http_status: Option<u16>,
}

pub struct ConnectionProbe<'a> {
    pub provider: &'a str,
    /// A lightweight authenticated endpoint, for example a model-list request.
    pub url: &'a str,
    /// Header name and value, for example ("Authorization", "Bearer ...") or ("x-goog-api-key", key).
    pub auth_header: Option<(&'a str, &'a str)>,
    pub timeout: Duration,
}

/// Mapping: 2xx and 429 mean the key was accepted (429 is a rate limit, not a credential failure);
/// 401 and 403 mean the provider rejected the key; anything else, including transport failures
/// and timeouts, means the provider could not be reached or did not answer usefully.
pub fn probe(probe: &ConnectionProbe<'_>) -> ConnectionReport {
    let agent = ureq::AgentBuilder::new()
        .timeout(probe.timeout)
        .redirects(0)
        .build();
    let mut request = agent.get(probe.url);
    if let Some((name, value)) = probe.auth_header {
        request = request.set(name, value);
    }
    let (validation, http_status) = match request.call() {
        Ok(response) => (classify(response.status()), Some(response.status())),
        Err(ureq::Error::Status(code, _)) => (classify(code), Some(code)),
        Err(ureq::Error::Transport(_)) => (ProviderValidation::Unreachable, None),
    };
    ConnectionReport {
        provider: probe.provider.to_owned(),
        availability: None,
        validation,
        http_status,
    }
}

fn classify(status: u16) -> ProviderValidation {
    match status {
        200..=299 => ProviderValidation::Accepted,
        429 => ProviderValidation::RateLimited,
        401 | 403 => ProviderValidation::RejectedByProvider,
        _ => ProviderValidation::Unreachable,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Read, Write};
    use std::net::TcpListener;
    use std::thread;

    const SECRET: &str = "sk-test-SECRET-VALUE-123";

    /// Serves exactly one request with the given status line and body, then closes.
    fn one_shot_server(status_line: &'static str) -> (String, thread::JoinHandle<String>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = format!("http://{}/models", listener.local_addr().unwrap());
        let handle = thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut received = Vec::new();
            let mut chunk = [0u8; 1024];
            while !received.windows(4).any(|w| w == b"\r\n\r\n") {
                let read = stream.read(&mut chunk).unwrap();
                if read == 0 {
                    break;
                }
                received.extend_from_slice(&chunk[..read]);
            }
            let body = "{\"echo\":\"provider body must not be reported\"}";
            let response = format!(
                "{status_line}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            );
            stream.write_all(response.as_bytes()).unwrap();
            String::from_utf8_lossy(&received).into_owned()
        });
        (address, handle)
    }

    fn run(url: &str) -> ConnectionReport {
        probe(&ConnectionProbe {
            provider: "Acme",
            url,
            auth_header: Some(("Authorization", &format!("Bearer {SECRET}"))),
            timeout: Duration::from_secs(5),
        })
    }

    #[test]
    fn accepted_key_reports_configured_with_status_only() {
        let (url, server) = one_shot_server("HTTP/1.1 200 OK");
        let report = run(&url);
        assert_eq!(report.validation, ProviderValidation::Accepted);
        assert_eq!(report.http_status, Some(200));
        assert!(server.join().unwrap().contains(SECRET), "key was sent in the request");
        assert!(!format!("{report:?}").contains(SECRET));
    }

    #[test]
    fn rejected_key_reports_rejected_by_provider() {
        for line in ["HTTP/1.1 401 Unauthorized", "HTTP/1.1 403 Forbidden"] {
            let (url, server) = one_shot_server(line);
            let report = run(&url);
            assert_eq!(report.validation, ProviderValidation::RejectedByProvider, "{line}");
            server.join().unwrap();
        }
    }

    #[test]
    fn rate_limit_still_means_the_key_is_accepted() {
        let (url, server) = one_shot_server("HTTP/1.1 429 Too Many Requests");
        assert_eq!(run(&url).validation, ProviderValidation::RateLimited);
        server.join().unwrap();
    }

    #[test]
    fn server_error_is_unreachable_not_a_credential_failure() {
        let (url, server) = one_shot_server("HTTP/1.1 500 Internal Server Error");
        let report = run(&url);
        assert_eq!(report.validation, ProviderValidation::Unreachable);
        assert_eq!(report.http_status, Some(500));
        server.join().unwrap();
    }

    #[test]
    fn closed_port_is_unreachable_without_status() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        drop(listener);
        let report = run(&format!("http://127.0.0.1:{port}/models"));
        assert_eq!(report.validation, ProviderValidation::Unreachable);
        assert_eq!(report.http_status, None);
    }

    #[test]
    fn redirects_are_not_followed_so_the_key_stays_on_one_host() {
        let (url, server) = one_shot_server("HTTP/1.1 302 Found\r\nLocation: http://127.0.0.1:9/elsewhere");
        let report = run(&url);
        assert_eq!(report.validation, ProviderValidation::Unreachable);
        assert_eq!(report.http_status, Some(302));
        server.join().unwrap();
    }
}
