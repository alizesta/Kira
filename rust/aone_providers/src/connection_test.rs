//! SEC-002: on-demand test of one provider connection. The report carries only the credential
//! state, the HTTP status code and the provider name. It never carries the key, the URL, the
//! Authorization header or any response body. SEC-023: the probe uses the same guarded agent as
//! the provider drivers (`common::guarded_agent`): pinned DNS, public HTTPS or loopback only, no
//! redirects, no environment proxy, no credentials in the URL, so there is no second HTTP policy.
use crate::common::guarded_agent;
use crate::credential::{CredentialAvailability, ProviderValidation};
use std::sync::atomic::AtomicBool;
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
    /// Same meaning as in `guarded_agent`: local providers may use loopback, never public HTTPS.
    pub allow_loopback: bool,
    /// Cloud providers may use public HTTPS on port 443, never loopback or private ranges.
    pub allow_public_https: bool,
}

/// Mapping: 2xx and 429 mean the key was accepted (429 is a rate limit, not a credential failure);
/// 401 and 403 mean the provider rejected the key; anything else, including transport failures
/// and timeouts, means the provider could not be reached or did not answer usefully.
pub fn probe(probe: &ConnectionProbe<'_>) -> ConnectionReport {
    // A destination the normal provider transport would refuse is reported as unreachable and no
    // connection is attempted.
    let cancel = AtomicBool::new(false);
    let Ok(agent) = guarded_agent(
        probe.url,
        probe.timeout,
        probe.timeout,
        probe.allow_loopback,
        probe.allow_public_https,
        &cancel,
    ) else {
        return ConnectionReport {
            provider: probe.provider.to_owned(),
            availability: None,
            validation: ProviderValidation::Unreachable,
            http_status: None,
        };
    };
    let mut request = agent.get(probe.url).timeout(probe.timeout);
    if let Some((name, value)) = probe.auth_header {
        request = request.set(name, value);
    }
    let (validation, http_status) = match request.call() {
        Ok(response) => (classify(response.status()), Some(response.status())),
        // Google answers an invalid API key with 400, not 401.
        Err(ureq::Error::Status(400, _))
            if probe.auth_header.is_some_and(|(name, _)| name == "x-goog-api-key") =>
        {
            (ProviderValidation::RejectedByProvider, Some(400))
        }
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
            allow_loopback: true,
            allow_public_https: false,
        })
    }

    #[test]
    fn accepted_key_reports_configured_with_status_only() {
        let (url, server) = one_shot_server("HTTP/1.1 200 OK");
        let report = run(&url);
        assert_eq!(report.validation, ProviderValidation::Accepted);
        assert_eq!(report.http_status, Some(200));
        assert!(
            server.join().unwrap().contains(SECRET),
            "key was sent in the request"
        );
        assert!(!format!("{report:?}").contains(SECRET));
    }

    #[test]
    fn rejected_key_reports_rejected_by_provider() {
        for line in ["HTTP/1.1 401 Unauthorized", "HTTP/1.1 403 Forbidden"] {
            let (url, server) = one_shot_server(line);
            let report = run(&url);
            assert_eq!(
                report.validation,
                ProviderValidation::RejectedByProvider,
                "{line}"
            );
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
        let (url, server) =
            one_shot_server("HTTP/1.1 302 Found\r\nLocation: http://127.0.0.1:9/elsewhere");
        let report = run(&url);
        assert_eq!(report.validation, ProviderValidation::Unreachable);
        assert_eq!(report.http_status, Some(302));
        server.join().unwrap();
    }

    fn blocked(url: &str, loopback: bool, public_https: bool) -> ConnectionReport {
        probe(&ConnectionProbe {
            provider: "Acme",
            url,
            auth_header: Some(("Authorization", &format!("Bearer {SECRET}"))),
            timeout: Duration::from_secs(2),
            allow_loopback: loopback,
            allow_public_https: public_https,
        })
    }

    #[test]
    fn loopback_is_refused_for_cloud_providers_without_connecting() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        listener.set_nonblocking(true).unwrap();
        let url = format!("http://{}/models", listener.local_addr().unwrap());
        let report = blocked(&url, false, true);
        assert_eq!(report.validation, ProviderValidation::Unreachable);
        assert_eq!(report.http_status, None);
        assert!(
            listener.accept().is_err(),
            "no connection may be attempted to a blocked destination"
        );
    }

    #[test]
    fn private_plain_http_and_nonstandard_port_destinations_are_refused() {
        for url in [
            "https://10.0.0.5/models",
            "https://192.168.1.10/models",
            "https://169.254.169.254/latest/meta-data",
            "https://127.0.0.1/models",
            "http://8.8.8.8/models",
            "https://8.8.8.8:8443/models",
        ] {
            let report = blocked(url, false, true);
            assert_eq!(report.validation, ProviderValidation::Unreachable, "{url}");
            assert_eq!(report.http_status, None, "{url}");
        }
    }

    #[test]
    fn credentials_in_the_url_or_query_are_refused() {
        for url in [
            "https://user:pw@8.8.8.8/models",
            "https://8.8.8.8/models?api_key=abc",
        ] {
            let report = blocked(url, false, true);
            assert_eq!(report.validation, ProviderValidation::Unreachable, "{url}");
        }
    }

    #[test]
    fn a_provider_that_never_answers_times_out_without_a_status() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/models", listener.local_addr().unwrap());
        let holder = thread::spawn(move || {
            let (_stream, _) = listener.accept().unwrap();
            thread::sleep(Duration::from_millis(1500));
        });
        let started = std::time::Instant::now();
        let report = probe(&ConnectionProbe {
            provider: "Acme",
            url: &url,
            auth_header: None,
            timeout: Duration::from_millis(300),
            allow_loopback: true,
            allow_public_https: false,
        });
        assert_eq!(report.validation, ProviderValidation::Unreachable);
        assert_eq!(report.http_status, None);
        assert!(
            started.elapsed() < Duration::from_secs(1),
            "timeout must be enforced"
        );
        holder.join().unwrap();
    }
}
