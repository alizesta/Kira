use kira_chat::context::Message;
use kira_chat::gateway::{ModelProvider, ModelRequest};
use kira_chat::route::{Kind, Route};
use kira_providers::gemini::*;
use kira_providers::ollama::OllamaProvider;
use std::io::{Read, Write};
use std::net::TcpListener;
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};
use std::time::Duration;

/// One-shot fake HTTP server: records the raw request, replies with `response`.
fn serve(response: &'static str) -> (String, Arc<Mutex<String>>) {
    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}", l.local_addr().unwrap());
    let seen = Arc::new(Mutex::new(String::new()));
    let s2 = seen.clone();
    std::thread::spawn(move || {
        if let Ok((mut c, _)) = l.accept() {
            c.set_read_timeout(Some(Duration::from_millis(300))).ok();
            let mut buf = Vec::new();
            let mut tmp = [0u8; 4096];
            while let Ok(n) = c.read(&mut tmp) {
                if n == 0 {
                    break;
                }
                buf.extend_from_slice(&tmp[..n]);
                if String::from_utf8_lossy(&buf).contains("\r\n\r\n") && buf.len() > 200 {
                    break;
                }
            }
            *s2.lock().unwrap() = String::from_utf8_lossy(&buf).into_owned();
            let _ = c.write_all(response.as_bytes());
        }
    });
    (url, seen)
}

fn route(model: &str) -> Route {
    Route {
        id: "r".into(),
        provider: "p".into(),
        model: model.into(),
        kind: Kind::Local,
        is_google: false,
        supports_vision: false,
        vision_enabled: false,
    }
}

fn req() -> ModelRequest {
    ModelRequest {
        system_prompt: "SYS".into(),
        messages: vec![
            Message::new("user", "hi"),
            Message::new("assistant", "yo"),
            Message::new("user", "  "),
        ],
        repeatable: false,
        timeout: Duration::from_secs(5),
    }
}

fn run(p: &dyn ModelProvider) -> (Result<String, kira_chat::retry::ProviderError>, Vec<String>) {
    let mut chunks = Vec::new();
    let r = p.stream(&route("m1"), &req(), &AtomicBool::new(false), &mut |c| {
        chunks.push(c.to_string())
    });
    (r, chunks)
}

const NDJSON: &str = "HTTP/1.1 200 OK\r\nContent-Type: application/x-ndjson\r\nConnection: close\r\n\r\n{\"message\":{\"content\":\"He\"},\"done\":false}\n{\"message\":{\"content\":\"llo\"},\"done\":false}\n{\"message\":{\"content\":\"\"},\"done\":true}\n";

#[test]
fn ollama_streams_ndjson_and_sends_neutral_messages() {
    let (url, seen) = serve(NDJSON);
    let (r, chunks) = run(&OllamaProvider::new(&url));
    assert_eq!(r.unwrap(), "Hello");
    assert_eq!(chunks, ["He", "llo"]);
    let raw = seen.lock().unwrap().clone();
    assert!(
        raw.starts_with("POST /api/chat") && raw.contains("\"stream\":true") && raw.contains("SYS")
    );
    assert!(
        !raw.contains("\"content\":\"  \""),
        "blank messages are dropped"
    );
}

struct Key(Option<&'static str>);
impl KeySource for Key {
    fn key(&self) -> Option<String> {
        self.0.map(String::from)
    }
}

const SSE: &str = "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nConnection: close\r\n\r\ndata: {\"candidates\":[{\"content\":{\"parts\":[{\"text\":\"Sa\"}]}}]}\n\ndata: {\"candidates\":[{\"content\":{\"parts\":[{\"text\":\"lam\"}]}}]}\n\n";

#[test]
fn gemini_streams_sse_with_key_in_header_only() {
    let (url, seen) = serve(SSE);
    let (r, chunks) = run(&GeminiProvider::new(
        &url,
        Arc::new(Key(Some("SECRET-KEY"))),
    ));
    assert_eq!(r.unwrap(), "Salam");
    assert_eq!(chunks, ["Sa", "lam"]);
    let raw = seen.lock().unwrap().clone();
    let first_line = raw.lines().next().unwrap_or("");
    assert!(first_line.contains("streamGenerateContent") && !first_line.contains("SECRET-KEY"));
    assert!(raw.to_lowercase().contains("x-goog-api-key: secret-key"));
    assert!(raw.contains("\"role\":\"model\"") && raw.contains("systemInstruction"));
}

#[test]
fn missing_key_is_a_permanent_auth_error_without_network() {
    let (r, _) = run(&GeminiProvider::new(
        "http://127.0.0.1:1",
        Arc::new(Key(None)),
    ));
    let e = r.unwrap_err();
    assert_eq!((e.kind.as_str(), e.retryable), ("auth", false));
}

#[test]
fn http_statuses_map_to_typed_errors_without_leaking_bodies() {
    for (status, kind, retry) in [
        ("401 Unauthorized", "auth", false),
        ("429 Too Many Requests", "quota", true),
        ("500 Internal Server Error", "server_error", true),
        ("404 Not Found", "model_not_found", false),
    ] {
        let resp: &'static str = Box::leak(format!("HTTP/1.1 {status}\r\nContent-Length: 20\r\nConnection: close\r\n\r\nSECRET-BODY-CONTENT!").into_boxed_str());
        let (url, _) = serve(resp);
        let (r, _) = run(&OllamaProvider::new(&url));
        let e = r.unwrap_err();
        assert_eq!((e.kind.as_str(), e.retryable), (kind, retry), "{status}");
        assert!(!e.message.contains("SECRET"));
    }
}

#[test]
fn unreachable_server_is_retryable_unavailable() {
    let (r, _) = run(&OllamaProvider::new("http://127.0.0.1:1"));
    let e = r.unwrap_err();
    assert_eq!((e.kind.as_str(), e.retryable), ("unavailable", true));
}

#[test]
fn gemini_block_reason_is_permanent() {
    let (url, _) = serve("HTTP/1.1 200 OK\r\nConnection: close\r\n\r\ndata: {\"promptFeedback\":{\"blockReason\":\"SAFETY\"}}\n\n");
    let (r, _) = run(&GeminiProvider::new(&url, Arc::new(Key(Some("k")))));
    let e = r.unwrap_err();
    assert_eq!((e.kind.as_str(), e.retryable), ("blocked", false));
}

#[test]
fn cancelled_stream_stops_without_error() {
    let (url, _) = serve(NDJSON);
    let mut got = Vec::new();
    let r =
        OllamaProvider::new(&url).stream(&route("m"), &req(), &AtomicBool::new(true), &mut |c| {
            got.push(c.to_string())
        });
    assert!(r.is_ok() && got.is_empty());
}
