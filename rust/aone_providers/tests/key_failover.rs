//! OPT-092: end-to-end key-first failover and project-aware quota handling of the Gemini driver,
//! against a scripted local server that records which API key every request used.
use aone_chat::context::Message;
use aone_chat::gateway::{ModelProvider, ModelRequest};
use aone_chat::retry::ProviderError;
use aone_chat::route::{Kind, Route};
use aone_providers::credential::{CredentialAvailability, SecretLease};
use aone_providers::gemini::{set_key_project_resolver, GeminiProvider, GoogleKeySource};
use std::io::{Read, Write};
use std::net::TcpListener;
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};
use std::time::Duration;

const OK: &str = "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nConnection: close\r\n\r\ndata: {\"candidates\":[{\"content\":{\"parts\":[{\"text\":\"Salam\"}]},\"finishReason\":\"STOP\"}]}\n\n";
const R429: &str = "HTTP/1.1 429 Too Many Requests\r\nContent-Length: 0\r\nConnection: close\r\n\r\n";
const R503: &str = "HTTP/1.1 503 Service Unavailable\r\nContent-Length: 0\r\nConnection: close\r\n\r\n";
const R409: &str = "HTTP/1.1 409 Conflict\r\nContent-Length: 0\r\nConnection: close\r\n\r\n";
const R400: &str = "HTTP/1.1 400 Bad Request\r\nContent-Length: 0\r\nConnection: close\r\n\r\n";
const R401: &str = "HTTP/1.1 401 Unauthorized\r\nContent-Length: 0\r\nConnection: close\r\n\r\n";

/// Serves `responses` in order, one per connection, and records the API key of each request.
fn serve(responses: Vec<&'static str>) -> (String, Arc<Mutex<Vec<String>>>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let seen = Arc::new(Mutex::new(Vec::new()));
    let recorded = seen.clone();
    std::thread::spawn(move || {
        for response in responses {
            let Ok((mut connection, _)) = listener.accept() else { return };
            connection.set_read_timeout(Some(Duration::from_millis(500))).ok();
            let mut buffer = Vec::new();
            let mut chunk = [0u8; 4096];
            while let Ok(count) = connection.read(&mut chunk) {
                if count == 0 {
                    break;
                }
                buffer.extend_from_slice(&chunk[..count]);
                let text = String::from_utf8_lossy(&buffer).to_lowercase();
                if let Some(end) = text.find("\r\n\r\n") {
                    let want = text[..end]
                        .lines()
                        .find_map(|line| {
                            line.strip_prefix("content-length:")
                                .map(|value| value.trim().parse::<usize>().unwrap_or(0))
                        })
                        .unwrap_or(0);
                    if buffer.len() >= end + 4 + want {
                        break;
                    }
                }
            }
            let text = String::from_utf8_lossy(&buffer).to_string();
            let key = text
                .lines()
                .find_map(|line| {
                    let lower = line.to_lowercase();
                    lower
                        .starts_with("x-goog-api-key:")
                        .then(|| line["x-goog-api-key:".len()..].trim().to_owned())
                })
                .unwrap_or_default();
            recorded.lock().unwrap().push(key);
            let _ = connection.write_all(response.as_bytes());
        }
    });
    (url, seen)
}

/// Stored key lines (a leading `#` is a switched-off slot).
struct Keys {
    lines: Vec<&'static str>,
}

impl GoogleKeySource for Keys {
    fn leases(&self) -> Result<Vec<SecretLease>, CredentialAvailability> {
        Ok(self
            .lines
            .iter()
            .map(|line| SecretLease::new(line.as_bytes().to_vec()).expect("test credential"))
            .collect())
    }
}

/// The driver reads project labels from one process-wide resolver; tests take turns through a lock.
static LABELS: Mutex<Vec<String>> = Mutex::new(Vec::new());
static SERIAL: Mutex<()> = Mutex::new(());

fn install_labels(labels: &[&str]) {
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| {
        set_key_project_resolver(Arc::new(|keys| {
            let labels = LABELS.lock().unwrap();
            keys.iter().map(|(position, _)| {
                labels.get(*position as usize - 1).cloned().unwrap_or_else(|| "default".to_owned())
            }).collect()
        }));
    });
    *LABELS.lock().unwrap() = labels.iter().map(|label| label.to_string()).collect();
}

fn run(
    lines: Vec<&'static str>,
    labels: Vec<&'static str>,
    responses: Vec<&'static str>,
) -> (Result<String, ProviderError>, Vec<String>) {
    let _serial = SERIAL.lock().unwrap_or_else(|error| error.into_inner());
    // No labels: the driver puts every key in one shared `default` project.
    install_labels(&labels);
    let (url, seen) = serve(responses);
    let provider = GeminiProvider::new(&url, Arc::new(Keys { lines }));
    let route = Route {
        id: "r".into(),
        provider: "google".into(),
        model: "gemini-flash-lite-latest".into(),
        kind: Kind::Cloud,
        is_google: true,
        supports_vision: false,
        vision_enabled: false,
        minimal_thinking: false,
    };
    let request = ModelRequest {
        system_prompt: "SYS".into(),
        messages: vec![Message::new("user", "hi")],
        replay_policy: aone_chat::retry::ReplayPolicy::Never,
        timeout: Duration::from_secs(5),
        minimal_thinking: false,
    };
    let result = provider.stream(&route, &request, &AtomicBool::new(false), &mut |_| {});
    // Give the scripted server a moment to record the last request.
    std::thread::sleep(Duration::from_millis(100));
    let keys = seen.lock().unwrap().clone();
    (result, keys)
}

#[test]
fn a_503_tries_the_next_key_for_the_same_model_first() {
    let (result, keys) = run(vec!["k1", "k2", "k3"], vec![], vec![R503, OK]);
    assert_eq!(result.unwrap(), "Salam");
    assert_eq!(keys, ["k1", "k2"]);
}

#[test]
fn a_409_is_transient_and_rotates_keys_too() {
    let (result, keys) = run(vec!["k1", "k2"], vec![], vec![R409, OK]);
    assert_eq!(result.unwrap(), "Salam");
    assert_eq!(keys, ["k1", "k2"]);
}

#[test]
fn an_outage_tries_every_key_once_and_returns_one_error() {
    let (result, keys) = run(vec!["k1", "k2", "k3"], vec![], vec![R503, R503, R503, OK]);
    assert_eq!(result.unwrap_err().kind, "server_error");
    assert_eq!(keys, ["k1", "k2", "k3"]);
}

#[test]
fn quota_skips_every_key_of_the_exhausted_project_and_uses_another_project() {
    let (result, keys) = run(vec!["k1", "k2", "k3"], vec!["a", "a", "b"], vec![R429, OK]);
    assert_eq!(result.unwrap(), "Salam");
    assert_eq!(keys, ["k1", "k3"], "k2 shares the exhausted project of k1");
}

#[test]
fn three_keys_in_three_projects_are_each_tried_on_quota() {
    let (result, keys) = run(vec!["k1", "k2", "k3"], vec!["a", "b", "c"], vec![R429, R429, OK]);
    assert_eq!(result.unwrap(), "Salam");
    assert_eq!(keys, ["k1", "k2", "k3"]);
}

#[test]
fn when_every_project_is_exhausted_the_quota_error_goes_to_the_gateway() {
    let (result, keys) =
        run(vec!["k1", "k2", "k3", "k4"], vec!["a", "a", "b", "b"], vec![R429, R429, OK]);
    assert_eq!(result.unwrap_err().kind, "quota");
    assert_eq!(keys, ["k1", "k3"]);
}

#[test]
fn unlabeled_keys_count_as_one_project_so_quota_does_not_rotate() {
    let (result, keys) = run(vec!["k1", "k2"], vec![], vec![R429, OK]);
    assert_eq!(result.unwrap_err().kind, "quota");
    assert_eq!(keys, ["k1"], "the owner has to label keys that belong to different projects");
}

#[test]
fn switched_off_keys_are_never_tried_and_labels_follow_the_stored_positions() {
    // Position 1 is switched off (project a); k2 and k3 sit in projects b and c.
    let (result, keys) = run(vec!["#off", "k2", "k3"], vec!["a", "b", "c"], vec![R429, OK]);
    assert_eq!(result.unwrap(), "Salam");
    assert_eq!(keys, ["k2", "k3"]);
}

#[test]
fn permanent_errors_stop_without_trying_more_keys() {
    let (result, keys) = run(vec!["k1", "k2"], vec![], vec![R400, OK]);
    assert_eq!(result.unwrap_err().kind, "bad_request");
    assert_eq!(keys, ["k1"]);
    let (result, keys) = run(vec!["k1", "k2"], vec![], vec![R401, OK]);
    assert!(result.is_err());
    assert_eq!(keys, ["k1"], "rejected credentials are not retried");
}
