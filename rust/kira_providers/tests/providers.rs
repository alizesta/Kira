use kira_chat::context::Message;
use kira_chat::gateway::{ModelProvider, ModelRequest};
use kira_chat::route::{Kind, Route};
use kira_providers::credential::{CredentialAvailability, SecretLease};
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
                let text = String::from_utf8_lossy(&buf);
                if let Some(head_end) = text.find("\r\n\r\n") {
                    let want = text[..head_end]
                        .to_lowercase()
                        .lines()
                        .find_map(|l| {
                            l.strip_prefix("content-length:")
                                .map(|v| v.trim().parse::<usize>().unwrap_or(0))
                        })
                        .unwrap_or(0);
                    if buf.len() >= head_end + 4 + want {
                        break;
                    }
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
        minimal_thinking: false,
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
        replay_policy: kira_chat::retry::ReplayPolicy::Never,
        timeout: Duration::from_secs(5),
        minimal_thinking: false,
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
    fn lease(&self) -> Result<SecretLease, CredentialAvailability> {
        self.0
            .map(|value| {
                SecretLease::new(value.as_bytes().to_vec())
                    .expect("static provider test credential must satisfy SecretLease bounds")
            })
            .ok_or(CredentialAvailability::NotConfigured)
    }
}
impl GoogleKeySource for Key {
    fn leases(&self) -> Result<Vec<SecretLease>, CredentialAvailability> {
        self.0
            .map(|value| vec![
                SecretLease::new(value.as_bytes().to_vec())
                    .expect("static provider test credential must satisfy SecretLease bounds")
            ])
            .ok_or(CredentialAvailability::NotConfigured)
    }
}

const SSE: &str = "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nConnection: close\r\n\r\ndata: {\"candidates\":[{\"content\":{\"parts\":[{\"text\":\"Sa\"}]}}]}\n\ndata: {\"candidates\":[{\"content\":{\"parts\":[{\"text\":\"lam\"}]},\"finishReason\":\"STOP\"}]}\n\n";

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
    assert_eq!((e.kind.as_str(), e.retryable), ("credential_not_configured", false));
}

#[test]
fn http_statuses_map_to_typed_errors_without_leaking_bodies() {
    for (status, kind, retry) in [
        ("401 Unauthorized", "credential_rejected", false),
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
    assert_eq!((e.kind.as_str(), e.retryable), ("provider_unreachable", true));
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

const OAI: &str = "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nConnection: close\r\n\r\ndata: {\"choices\":[{\"delta\":{\"content\":\"Sa\"}}]}\n\ndata: {\"choices\":[{\"delta\":{\"content\":\"lam\"}}]}\n\ndata: [DONE]\n\n";

#[test]
fn openai_streams_sse_with_bearer_header_and_v1_path() {
    let (url, seen) = serve(OAI);
    let (r, chunks) = run(&kira_providers::openai::OpenAiProvider::new(
        &url,
        Arc::new(Key(Some("SECRET-KEY"))),
        true,
    ));
    assert_eq!(r.unwrap(), "Salam");
    assert_eq!(chunks, ["Sa", "lam"]);
    let raw = seen.lock().unwrap().clone();
    assert!(raw.starts_with("POST /v1/chat/completions"));
    assert!(raw
        .to_lowercase()
        .contains("authorization: bearer secret-key"));
    assert!(raw.contains("\"role\":\"assistant\"") && raw.contains("SYS"));
}

#[test]
fn openai_keyless_local_server_works_but_cloud_requires_a_key() {
    let (url, seen) = serve(OAI);
    let (r, _) = run(&kira_providers::openai::OpenAiProvider::new(
        &format!("{url}/v1"),
        Arc::new(Key(None)),
        false,
    ));
    assert_eq!(r.unwrap(), "Salam");
    assert!(seen
        .lock()
        .unwrap()
        .starts_with("POST /v1/chat/completions"));
    let (r, _) = run(&kira_providers::openai::OpenAiProvider::new(
        "http://127.0.0.1:1",
        Arc::new(Key(None)),
        true,
    ));
    assert_eq!(r.unwrap_err().kind.as_str(), "credential_not_configured");
}

const CLAUDE: &str = "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nConnection: close\r\n\r\nevent: content_block_delta\ndata: {\"type\":\"content_block_delta\",\"delta\":{\"type\":\"text_delta\",\"text\":\"Sa\"}}\n\ndata: {\"type\":\"content_block_delta\",\"delta\":{\"type\":\"text_delta\",\"text\":\"lam\"}}\n\ndata: {\"type\":\"message_stop\"}\n\n";

#[test]
fn anthropic_streams_sse_with_key_header_and_system_field() {
    let (url, seen) = serve(CLAUDE);
    let (r, chunks) = run(&kira_providers::anthropic::AnthropicProvider::new(
        &url,
        Arc::new(Key(Some("SECRET-KEY"))),
    ));
    assert_eq!(r.unwrap(), "Salam");
    assert_eq!(chunks, ["Sa", "lam"]);
    let raw = seen.lock().unwrap().clone();
    assert!(raw.starts_with("POST /v1/messages"));
    let low = raw.to_lowercase();
    assert!(low.contains("x-api-key: secret-key") && low.contains("anthropic-version: 2023-06-01"));
    assert!(raw.contains("\"system\":\"SYS\""));
}

#[test]
fn anthropic_stream_errors_map_to_typed_errors() {
    let resp = "HTTP/1.1 200 OK\r\nConnection: close\r\n\r\ndata: {\"type\":\"error\",\"error\":{\"type\":\"overloaded_error\",\"message\":\"SECRET\"}}\n\n";
    let (url, _) = serve(resp);
    let (r, _) = run(&kira_providers::anthropic::AnthropicProvider::new(
        &url,
        Arc::new(Key(Some("k"))),
    ));
    let e = r.unwrap_err();
    assert_eq!((e.kind.as_str(), e.retryable), ("quota", true));
    assert!(!e.message.contains("SECRET"));
}

fn vision_req() -> ModelRequest {
    let mut m = Message::new("user", "look");
    m.images = vec![
        "data:image/png;base64,QUJD".into(),
        "plain-name.png".into(),
        "data:text/html;base64,QUJD".into(),
    ];
    ModelRequest {
        system_prompt: "SYS".into(),
        messages: vec![m],
        replay_policy: kira_chat::retry::ReplayPolicy::Never,
        timeout: Duration::from_secs(5),
        minimal_thinking: false,
    }
}

fn one(p: &dyn ModelProvider) -> Result<String, kira_chat::retry::ProviderError> {
    p.stream(
        &route("m1"),
        &vision_req(),
        &AtomicBool::new(false),
        &mut |_| {},
    )
}

#[test]
fn every_driver_sends_inline_images_and_skips_non_images() {
    let (url, seen) = serve(OAI);
    one(&kira_providers::openai::OpenAiProvider::new(
        &url,
        Arc::new(Key(Some("k"))),
        true,
    ))
    .unwrap();
    let raw = seen.lock().unwrap().clone();
    assert!(raw.contains("\"image_url\"") && raw.contains("data:image/png;base64,QUJD"));
    assert!(!raw.contains("text/html") && !raw.contains("plain-name"));

    let (url, seen) = serve(CLAUDE);
    one(&kira_providers::anthropic::AnthropicProvider::new(
        &url,
        Arc::new(Key(Some("k"))),
    ))
    .unwrap();
    let raw = seen.lock().unwrap().clone();
    assert!(raw.contains("\"media_type\":\"image/png\"") && raw.contains("\"data\":\"QUJD\""));

    let (url, seen) = serve(SSE);
    one(&GeminiProvider::new(&url, Arc::new(Key(Some("k"))))).unwrap();
    let raw = seen.lock().unwrap().clone();
    assert!(raw.contains("inlineData") && raw.contains("\"mimeType\":\"image/png\""));

    let (url, seen) = serve(NDJSON);
    one(&OllamaProvider::new(&url)).unwrap();
    let raw = seen.lock().unwrap().clone();
    assert!(raw.contains("\"images\":[\"QUJD\"]"));
}

fn spec() -> kira_chat::gateway::ToolSpec {
    kira_chat::gateway::ToolSpec {
        name: "get_time".into(),
        description: "time".into(),
        schema: serde_json::json!({"type": "object", "properties": {"tz": {"type": "string"}}}),
    }
}

fn exchange() -> kira_chat::gateway::ToolExchange {
    kira_chat::gateway::ToolExchange {
        call: kira_chat::gateway::ToolCall {
            id: "c1".into(),
            name: "get_time".into(),
            arguments: serde_json::json!({"tz": "UTC"}),
        },
        result: "12:00".into(),
        is_error: false,
    }
}

fn turn(
    p: &dyn ModelProvider,
    history: &[kira_chat::gateway::ToolExchange],
) -> kira_chat::gateway::TurnOutput {
    p.stream_turn(
        &route("m1"),
        &req(),
        &[spec()],
        history,
        &AtomicBool::new(false),
        &mut |_| {},
    )
    .unwrap()
}

#[test]
fn openai_tool_call_turn_roundtrip() {
    let resp = "HTTP/1.1 200 OK\r\nConnection: close\r\n\r\ndata: {\"choices\":[{\"delta\":{\"tool_calls\":[{\"index\":0,\"id\":\"c1\",\"function\":{\"name\":\"get_time\",\"arguments\":\"{\\\"tz\\\":\"}}]}}]}\n\ndata: {\"choices\":[{\"delta\":{\"tool_calls\":[{\"index\":0,\"function\":{\"arguments\":\"\\\"UTC\\\"}\"}}]}}]}\n\ndata: [DONE]\n\n";
    let (url, seen) = serve(resp);
    let p = kira_providers::openai::OpenAiProvider::new(&url, Arc::new(Key(Some("k"))), true);
    let out = turn(&p, &[]);
    assert_eq!(out.calls.len(), 1);
    assert_eq!(
        (out.calls[0].id.as_str(), out.calls[0].name.as_str()),
        ("c1", "get_time")
    );
    assert_eq!(out.calls[0].arguments, serde_json::json!({"tz": "UTC"}));
    assert!(seen.lock().unwrap().contains("\"type\":\"function\""));
    let (url, seen) = serve(OAI);
    let p = kira_providers::openai::OpenAiProvider::new(&url, Arc::new(Key(Some("k"))), true);
    let out = turn(&p, &[exchange()]);
    assert_eq!(out.text, "Salam");
    let raw = seen.lock().unwrap().clone();
    assert!(raw.contains("\"role\":\"tool\"") && raw.contains("\"tool_call_id\":\"c1\""));
}

#[test]
fn anthropic_tool_use_turn_roundtrip() {
    let resp = "HTTP/1.1 200 OK\r\nConnection: close\r\n\r\ndata: {\"type\":\"content_block_start\",\"index\":1,\"content_block\":{\"type\":\"tool_use\",\"id\":\"tu1\",\"name\":\"get_time\"}}\n\ndata: {\"type\":\"content_block_delta\",\"index\":1,\"delta\":{\"type\":\"input_json_delta\",\"partial_json\":\"{\\\"tz\\\":\\\"UTC\\\"}\"}}\n\ndata: {\"type\":\"message_stop\"}\n\n";
    let (url, seen) = serve(resp);
    let p = kira_providers::anthropic::AnthropicProvider::new(&url, Arc::new(Key(Some("k"))));
    let out = turn(&p, &[]);
    assert_eq!(out.calls[0].id, "tu1");
    assert_eq!(out.calls[0].arguments, serde_json::json!({"tz": "UTC"}));
    assert!(seen.lock().unwrap().contains("\"input_schema\""));
    let (url, seen) = serve(CLAUDE);
    let p = kira_providers::anthropic::AnthropicProvider::new(&url, Arc::new(Key(Some("k"))));
    turn(&p, &[exchange()]);
    let raw = seen.lock().unwrap().clone();
    assert!(raw.contains("\"type\":\"tool_use\"") && raw.contains("\"type\":\"tool_result\""));
}

#[test]
fn gemini_and_ollama_tool_call_turns() {
    let resp = "HTTP/1.1 200 OK\r\nConnection: close\r\n\r\ndata: {\"candidates\":[{\"content\":{\"parts\":[{\"functionCall\":{\"name\":\"get_time\",\"args\":{\"tz\":\"UTC\"}}}]},\"finishReason\":\"STOP\"}]}\n\n";
    let (url, seen) = serve(resp);
    let out = turn(&GeminiProvider::new(&url, Arc::new(Key(Some("k")))), &[]);
    assert_eq!(out.calls[0].name, "get_time");
    assert!(seen.lock().unwrap().contains("functionDeclarations"));
    let (url, seen) = serve(SSE);
    turn(
        &GeminiProvider::new(&url, Arc::new(Key(Some("k")))),
        &[exchange()],
    );
    assert!(seen.lock().unwrap().contains("functionResponse"));

    let resp = "HTTP/1.1 200 OK\r\nConnection: close\r\n\r\n{\"message\":{\"content\":\"\",\"tool_calls\":[{\"function\":{\"name\":\"get_time\",\"arguments\":{\"tz\":\"UTC\"}}}]},\"done\":true}\n";
    let (url, _) = serve(resp);
    let out = turn(&OllamaProvider::new(&url), &[]);
    assert_eq!(out.calls[0].arguments, serde_json::json!({"tz": "UTC"}));
    let (url, seen) = serve(NDJSON);
    turn(&OllamaProvider::new(&url), &[exchange()]);
    assert!(seen.lock().unwrap().contains("\"role\":\"tool\""));
}

#[test]
fn gemini_echoes_thought_signature_on_function_call_in_history() {
    let resp = "HTTP/1.1 200 OK\r\nConnection: close\r\n\r\ndata: {\"candidates\":[{\"content\":{\"parts\":[{\"functionCall\":{\"name\":\"get_time\",\"args\":{}},\"thoughtSignature\":\"SIG123\"}]},\"finishReason\":\"STOP\"}]}\n\n";
    let (url, _) = serve(resp);
    let provider = GeminiProvider::new(&url, Arc::new(Key(Some("k"))));
    let out = turn(&provider, &[]);
    let mut ex = exchange();
    ex.call = out.calls[0].clone();
    let (url, seen) = serve(SSE);
    turn(&GeminiProvider::new(&url, Arc::new(Key(Some("k")))), &[ex]);
    assert!(seen.lock().unwrap().contains("\"thoughtSignature\":\"SIG123\""));
}

#[test]
fn cancelled_turn_returns_no_tool_calls() {
    let resp = "HTTP/1.1 200 OK\r\nConnection: close\r\n\r\n{\"message\":{\"tool_calls\":[{\"function\":{\"name\":\"x\",\"arguments\":{}}}]},\"done\":true}\n";
    let (url, _) = serve(resp);
    let out = OllamaProvider::new(&url)
        .stream_turn(
            &route("m"),
            &req(),
            &[spec()],
            &[],
            &AtomicBool::new(true),
            &mut |_| {},
        )
        .unwrap();
    assert!(out.calls.is_empty());
}

#[test]
fn default_trait_refuses_tools_permanently() {
    struct Plain;
    impl ModelProvider for Plain {
        fn stream(
            &self,
            _: &Route,
            _: &ModelRequest,
            _: &AtomicBool,
            _: &mut dyn FnMut(&str),
        ) -> Result<String, kira_chat::retry::ProviderError> {
            Ok("x".into())
        }
    }
    let e = Plain
        .stream_turn(
            &route("m"),
            &req(),
            &[spec()],
            &[],
            &AtomicBool::new(false),
            &mut |_| {},
        )
        .unwrap_err();
    assert_eq!((e.kind.as_str(), e.retryable), ("tools_unsupported", false));
}

#[test]
fn quota_429_body_reports_window_and_retry_delay() {
    use kira_chat::retry::QuotaWindow;
    use kira_providers::common::map_status_with_detail;
    use std::time::Duration;
    let minute = br#"{"error":{"code":429,"status":"RESOURCE_EXHAUSTED","details":[
        {"@type":"type.googleapis.com/google.rpc.QuotaFailure","violations":[{"quotaId":"GenerateRequestsPerMinutePerProjectPerModel-FreeTier"}]},
        {"@type":"type.googleapis.com/google.rpc.RetryInfo","retryDelay":"35s"}]}}"#;
    let e = map_status_with_detail(429, minute);
    assert_eq!(e.kind, "quota");
    assert_eq!(e.quota_window, QuotaWindow::Minute);
    assert_eq!(e.retry_after, Some(Duration::from_secs(35)));

    let day = br#"{"error":{"details":[{"violations":[
        {"quotaId":"GenerateRequestsPerMinutePerProjectPerModel-FreeTier"},
        {"quotaId":"GenerateRequestsPerDayPerProjectPerModel-FreeTier"}]}]}}"#;
    assert_eq!(map_status_with_detail(429, day).quota_window, QuotaWindow::Day);

    let bare = map_status_with_detail(429, b"{}");
    assert_eq!((bare.quota_window, bare.retry_after), (QuotaWindow::Unknown, None));
    // Only 429 carries a hint.
    assert_eq!(map_status_with_detail(503, minute).quota_window, QuotaWindow::Unknown);
}

#[test]
fn retry_after_header_fills_a_missing_body_delay_only_for_quota() {
    use kira_chat::retry::{ProviderError, QuotaWindow};
    use kira_providers::common::{apply_retry_after_header, map_status_with_detail};
    use std::time::Duration;
    let quota = map_status_with_detail(429, b"{}");
    assert_eq!(apply_retry_after_header(quota.clone(), Some(" 12 ")).retry_after, Some(Duration::from_secs(12)));
    assert_eq!(apply_retry_after_header(quota.clone(), Some("Wed, 21 Oct 2026 07:28:00 GMT")).retry_after, None);
    assert_eq!(apply_retry_after_header(quota, None).retry_after, None);
    // The body's delay wins over the header, and the window is kept.
    let minute = map_status_with_detail(429, br#"{"error":{"details":[{"retryDelay":"5s"},{"violations":[{"quotaId":"XPerMinuteY"}]}]}}"#);
    let kept = apply_retry_after_header(minute, Some("99"));
    assert_eq!((kept.retry_after, kept.quota_window), (Some(Duration::from_secs(5)), QuotaWindow::Minute));
    // Non-quota errors are untouched.
    let server = ProviderError::new("server_error", "x", true);
    assert_eq!(apply_retry_after_header(server.clone(), Some("30")), server);
}

struct Keys(Vec<&'static str>);
impl GoogleKeySource for Keys {
    fn leases(&self) -> Result<Vec<SecretLease>, CredentialAvailability> {
        Ok(self.0.iter().map(|k| SecretLease::new(k.as_bytes().to_vec()).unwrap()).collect())
    }
}

/// Serves one scripted response per connection and records the api key of every request.
fn serve_script(responses: Vec<&'static str>) -> (String, Arc<Mutex<Vec<String>>>) {
    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}", l.local_addr().unwrap());
    let keys = Arc::new(Mutex::new(Vec::new()));
    let k2 = keys.clone();
    std::thread::spawn(move || {
        for response in responses {
            let Ok((mut c, _)) = l.accept() else { return };
            c.set_read_timeout(Some(Duration::from_millis(300))).ok();
            let mut buf = Vec::new();
            let mut tmp = [0u8; 4096];
            while let Ok(n) = c.read(&mut tmp) {
                if n == 0 { break; }
                buf.extend_from_slice(&tmp[..n]);
                let text = String::from_utf8_lossy(&buf).to_string();
                if let Some(end) = text.find("\r\n\r\n") {
                    let want = text[..end].to_lowercase().lines()
                        .find_map(|l| l.strip_prefix("content-length:").map(|v| v.trim().parse::<usize>().unwrap_or(0)))
                        .unwrap_or(0);
                    if buf.len() >= end + 4 + want { break; }
                }
            }
            let text = String::from_utf8_lossy(&buf).to_lowercase();
            let key = text.lines().find_map(|l| l.strip_prefix("x-goog-api-key:").map(|v| v.trim().to_owned())).unwrap_or_default();
            k2.lock().unwrap().push(key);
            c.write_all(response.as_bytes()).ok();
        }
    });
    (url, keys)
}

#[test]
fn gemini_key_failover_is_key_first_and_project_aware() {
    const R429: &str = "HTTP/1.1 429 Too Many Requests\r\nContent-Length: 0\r\nConnection: close\r\n\r\n";
    const R503: &str = "HTTP/1.1 503 Service Unavailable\r\nContent-Length: 0\r\nConnection: close\r\n\r\n";
    const R401: &str = "HTTP/1.1 401 Unauthorized\r\nContent-Length: 0\r\nConnection: close\r\n\r\n";
    // Keys 1-2 share project "a", key 3 is project "b", key 4 is project "b" too.
    set_key_project_resolver(Arc::new(|keys| {
        let labels = ["a", "a", "b", "b"];
        keys.iter().map(|(position, _)| {
            labels.get(*position as usize - 1).copied().unwrap_or("default").to_owned()
        }).collect()
    }));

    // 429 on key 1 skips key 2 (same project), then key 3 answers.
    let (url, seen) = serve_script(vec![R429, SSE]);
    let (r, _) = run(&GeminiProvider::new(&url, Arc::new(Keys(vec!["k1", "k2", "k3", "k4"]))));
    assert_eq!(r.unwrap(), "Salam");
    assert_eq!(*seen.lock().unwrap(), ["k1", "k3"]);

    // 503 rotates to the very next key, even inside the same project.
    let (url, seen) = serve_script(vec![R503, SSE]);
    let (r, _) = run(&GeminiProvider::new(&url, Arc::new(Keys(vec!["k1", "k2", "k3", "k4"]))));
    assert_eq!(r.unwrap(), "Salam");
    assert_eq!(*seen.lock().unwrap(), ["k1", "k2"]);

    // Every project exhausted: one truthful quota error, no endless loop (k1 then k3 only).
    let (url, seen) = serve_script(vec![R429, R429]);
    let (r, _) = run(&GeminiProvider::new(&url, Arc::new(Keys(vec!["k1", "k2", "k3", "k4"]))));
    assert_eq!(r.unwrap_err().kind, "quota");
    assert_eq!(*seen.lock().unwrap(), ["k1", "k3"]);

    // A rejected key is final: no rotation.
    let (url, seen) = serve_script(vec![R401, SSE]);
    let (r, _) = run(&GeminiProvider::new(&url, Arc::new(Keys(vec!["k1", "k2"]))));
    assert_eq!(r.unwrap_err().kind, "credential_rejected");
    assert_eq!(seen.lock().unwrap().len(), 1);
}
