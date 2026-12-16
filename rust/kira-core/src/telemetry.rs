//! Best-effort, bounded telemetry transport for native Kira components.
//!
//! Producers only perform a non-blocking queue send. A dedicated worker invokes
//! the installed sink, keeping Python/GIL work and log persistence off decision paths.
use crate::boundary::IntoEnvelope;
use serde::Serialize;
use std::fs::File;
use std::io::{Read, Seek, SeekFrom, Write};
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::sync::mpsc::{sync_channel, SyncSender, TrySendError};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

const QUEUE_CAPACITY: usize = 1024;

#[derive(Clone, Debug)]
#[derive(Serialize)]
pub struct RuntimeEvent {
    pub component: String,
    pub operation: String,
    pub status: String,
    pub duration_ms: Option<f64>,
    pub trace_id: Option<String>,
    pub details: Vec<(String, String)>,
}

static SENDER: OnceLock<SyncSender<RuntimeEvent>> = OnceLock::new();
static INSTALL_LOCK: Mutex<()> = Mutex::new(());
static DROPPED_EVENTS: AtomicU64 = AtomicU64::new(0);
static PENDING_EVENTS: AtomicU64 = AtomicU64::new(0);
static SINK_FAILURES: AtomicU64 = AtomicU64::new(0);

/// Counts one failed sink write (used by sink adapters outside the kernel).
pub fn record_sink_failure() {
    SINK_FAILURES.fetch_add(1, Ordering::Relaxed);
}


pub fn sink_failures() -> u64 {
    SINK_FAILURES.load(Ordering::Relaxed)
}

mod redact;
use redact::*;


/// Applies the kernel redaction and bounds to one event (also used by durable sinks).
pub fn sanitize_event(mut event: RuntimeEvent) -> RuntimeEvent {
    event.component = safe_text(&event.component, 128);
    event.operation = safe_text(&event.operation, 128);
    event.status = safe_text(&event.status, 32);
    event.trace_id = event.trace_id.map(|value| safe_text(&value, 256));
    if event.duration_ms.is_some_and(|value| !value.is_finite() || value < 0.0) {
        event.duration_ms = None;
    }
    event.details.truncate(32);
    for (key, value) in &mut event.details {
        *key = safe_text(key, 128);
        *value = if sensitive_key(key) { "[REDACTED]".to_owned() } else { safe_text(value, 1024) };
    }
    event
}

fn dispatch_to_sink<F>(sink: &F, event: RuntimeEvent) -> bool
where
    F: Fn(RuntimeEvent),
{
    let succeeded = catch_unwind(AssertUnwindSafe(|| sink(event))).is_ok();
    if !succeeded {
        SINK_FAILURES.fetch_add(1, Ordering::Relaxed);
    }
    succeeded
}

/// Install one asynchronous event sink for this native extension instance.
pub fn install_sink<F>(sink: F) -> bool
where
    F: Fn(RuntimeEvent) + Send + Sync + 'static,
{
    let Ok(_guard) = INSTALL_LOCK.lock() else {
        return false;
    };
    if SENDER.get().is_some() {
        return false;
    }
    let (sender, receiver) = sync_channel::<RuntimeEvent>(QUEUE_CAPACITY);
    let worker = std::thread::Builder::new()
        .name("KiraRustTelemetry".to_owned())
        .spawn(move || {
            while let Ok(event) = receiver.recv() {
                let _ = dispatch_to_sink(&sink, event);
                PENDING_EVENTS.fetch_sub(1, Ordering::Relaxed);
            }
        });
    if worker.is_err() {
        return false;
    }
    SENDER.set(sender).is_ok()
}

/// Enqueue a diagnostic event without waiting for the consumer or touching disk.
pub fn record(event: RuntimeEvent) {
    let Some(sender) = SENDER.get() else {
        return;
    };
    PENDING_EVENTS.fetch_add(1, Ordering::Relaxed);
    let dropped_before = DROPPED_EVENTS.swap(0, Ordering::Relaxed);
    let mut event = event;
    if dropped_before > 0 {
        if event.details.len() >= 32 {
            event.details.truncate(31);
        }
        event.details.push((
            "dropped_diagnostic_events_before_this_record".to_owned(),
            dropped_before.to_string(),
        ));
    }
    let event = sanitize_event(event);
    if let Err(TrySendError::Full(_)) | Err(TrySendError::Disconnected(_)) = sender.try_send(event)
    {
        PENDING_EVENTS.fetch_sub(1, Ordering::Relaxed);
        DROPPED_EVENTS.fetch_add(dropped_before + 1, Ordering::Relaxed);
    }
}

/// Measure a native API operation while preserving its exact result.
pub fn measure_result<T, E, F>(
    component: &str,
    operation: &str,
    trace_id: Option<&str>,
    details: Vec<(String, String)>,
    action: F,
) -> Result<T, E>
where
    F: FnOnce() -> Result<T, E>,
{
    let started = std::time::Instant::now();
    let result = action();
    record(RuntimeEvent {
        component: component.to_owned(),
        operation: operation.to_owned(),
        status: if result.is_ok() { "success" } else { "error" }.to_owned(),
        duration_ms: Some(started.elapsed().as_secs_f64() * 1_000.0),
        trace_id: trace_id.map(str::to_owned),
        details,
    });
    result
}

/// Wait for queued events to reach the Python sink. Intended only for shutdown paths.
pub fn flush(timeout: Duration) -> bool {
    let started = Instant::now();
    loop {
        if PENDING_EVENTS.load(Ordering::Relaxed) == 0 {
            return true;
        }
        let remaining = timeout.saturating_sub(started.elapsed());
        if remaining.is_zero() {
            return false;
        }
        std::thread::sleep(remaining.min(Duration::from_millis(1)));
    }
}

/// Number of native diagnostic events discarded because the bounded queue was unavailable.
pub fn dropped_events() -> u64 {
    DROPPED_EVENTS.load(Ordering::Relaxed)
}

#[cfg(test)]
mod tests {
    use super::*;

    static NEXT_TEST_FILE_ID: AtomicU64 = AtomicU64::new(1);

    #[test]
    fn flush_accepts_maximum_duration_without_deadline_overflow() {
        assert!(flush(Duration::MAX));
    }

    #[test]
    fn measurement_preserves_success_and_error_results() {
        let success: Result<u32, &'static str> =
            measure_result("test", "success", None, Vec::new(), || Ok(7));
        let failure: Result<u32, &'static str> =
            measure_result("test", "failure", None, Vec::new(), || Err("unchanged"));
        assert_eq!(success, Ok(7));
        assert_eq!(failure, Err("unchanged"));
    }

    #[test]
    fn record_without_sink_is_a_noop() {
        assert!(flush(Duration::from_millis(1)));
        record(RuntimeEvent {
            component: "test".to_owned(),
            operation: "no_sink".to_owned(),
            status: "info".to_owned(),
            duration_ms: None,
            trace_id: None,
            details: Vec::new(),
        });
    }
    #[test]
    fn telemetry_sink_panic_isolated_and_counted_before_next_event() {
        let calls = AtomicU64::new(0);
        let delivered = AtomicU64::new(0);
        let sink = |_: RuntimeEvent| {
            if calls.fetch_add(1, Ordering::SeqCst) == 0 {
                panic!("simulated telemetry sink panic");
            }
            delivered.fetch_add(1, Ordering::SeqCst);
        };
        let make_event = || RuntimeEvent {
            component: "test".to_owned(),
            operation: "dispatch".to_owned(),
            status: "info".to_owned(),
            duration_ms: None,
            trace_id: None,
            details: Vec::new(),
        };

        let before = sink_failures();
        assert!(!dispatch_to_sink(&sink, make_event()));
        assert!(dispatch_to_sink(&sink, make_event()));
        assert_eq!(delivered.load(Ordering::SeqCst), 1);
        assert_eq!(sink_failures(), before + 1);
    }

    #[test]
    fn redacts_sensitive_detail_keys_and_bearer_tokens() {
        let event = sanitize_event(RuntimeEvent {
            component: "voice".to_owned(),
            operation: "provider_request".to_owned(),
            status: "error".to_owned(),
            duration_ms: None,
            trace_id: None,
            details: vec![
                ("api_key".to_owned(), "sk-abcdefghijklmnopqrstuvwxyz".to_owned()),
                ("authorization".to_owned(), "Bearer abcdefghijklmnopqrstuvwxyz".to_owned()),
                ("message".to_owned(), "Authorization: Bearer token-value".to_owned()),
            ],
        });
        assert_eq!(event.details[0].1, "[REDACTED]");
        assert_eq!(event.details[1].1, "[REDACTED]");
        assert!(!event.details[2].1.contains("token-value"));
    }

    #[test]
    fn redacts_inline_provider_tokens_and_key_value_secrets() {
        let safe = safe_text(
            "api_key=abc123 api_key:split-secret access_token:xyz access_token = split-token Bearer supersecret Authorization: Bearer auth-secret sk-abcdefghijklmnopqrstuvwxyz ghp_abcdefghijklmnopqrstuvwxyz",
            1024,
        );
        assert!(!safe.contains("abc123"));
        assert!(!safe.contains("xyz"));
        assert!(!safe.contains("split-secret"));
        assert!(!safe.contains("split-token"));
        assert!(!safe.contains("auth-secret"));
        assert!(!safe.contains("supersecret"));
        assert!(!safe.contains("sk-abcdefghijklmnopqrstuvwxyz"));
        assert!(!safe.contains("ghp_abcdefghijklmnopqrstuvwxyz"));
    }

    #[test]
    fn redacts_private_paths_wrapped_in_error_punctuation() {
        let safe = safe_text(
            r#"failed to open (/home/alize/.config/kira/token.json), also [C:\Users\Alize\AppData\Local\secret]."#,
            1024,
        );
        assert!(!safe.contains("/home/alize"));
        assert!(!safe.contains("token.json"));
        assert!(!safe.contains(r#"C:\Users"#));
        assert!(!safe.contains("AppData"));
        assert!(safe.contains("[PATH_REDACTED]"));
    }

    #[test]
    fn redacts_complete_quoted_paths_with_spaces() {
        let unix = safe_text(
            r#"failed to open "/home/alize/My Documents/Kira/private/settings.json" denied"#,
            1024,
        );
        assert!(!unix.contains("/home"));
        assert!(!unix.contains("My"));
        assert!(!unix.contains("Documents"));
        assert!(!unix.contains("settings.json"));
        assert!(unix.contains("[PATH_REDACTED]"));
        assert!(unix.contains("denied"));

        let windows = safe_text(
            r#"failed to open file="C:\Users\Alize\Project Kira\private\config.json" denied"#,
            1024,
        );
        assert!(!windows.contains("Users"));
        assert!(!windows.contains("Project Kira"));
        assert!(!windows.contains("config.json"));
        assert!(windows.contains("[PATH_REDACTED]"));
        assert!(windows.contains("denied"));
    }

    #[test]
    fn redacts_quoted_and_punctuation_wrapped_provider_tokens() {
        let safe = safe_text(
            r#"provider returned "sk-abcdefghijklmnopqrstuvwxyz", ["ghp_abcdefghijklmnopqrstuvwxyz"]"#,
            1024,
        );
        assert!(!safe.contains("sk-abcdefghijklmnopqrstuvwxyz"));
        assert!(!safe.contains("ghp_abcdefghijklmnopqrstuvwxyz"));
        assert_eq!(safe.matches("[REDACTED]").count(), 2);
    }

    #[test]
    fn redacts_passphrases_cookies_and_signing_keys() {
        let safe = safe_text(
            "passphrase=ssh-passphrase cookie=session-cookie signingKey=private-signing-key encryption_key=local-encryption-key openrouter_key=router-secret provider_key=service-secret",
            1024,
        );
        for secret in ["ssh-passphrase", "session-cookie", "private-signing-key", "local-encryption-key", "router-secret", "service-secret"] {
            assert!(!safe.contains(secret));
        }
        assert!(safe.contains("passphrase=[REDACTED]"));
        assert!(safe.contains("cookie=[REDACTED]"));
        assert!(safe.contains("signingKey=[REDACTED]"));
        assert!(safe.contains("encryption_key=[REDACTED]"));
        assert!(safe.contains("openrouter_key=[REDACTED]"));
        assert!(safe.contains("provider_key=[REDACTED]"));
    }

    #[test]
    fn redacts_quoted_compact_jwt_tokens() {
        let token = "eyJhbGciOiJIUzI1NiJ9.eyJzdWIiOiIxMjMifQ.signature1234567890";
        let safe = safe_text(&format!("provider returned \"{token}\","), 1024);
        assert!(!safe.contains(token));
        assert!(safe.contains("[REDACTED]"));
    }

    #[test]
    fn redacts_complete_multiline_pem_key_blocks() {
        let safe = safe_text(
            "private key follows:\n-----BEGIN RSA PRIVATE KEY-----\nBASE64_PRIVATE_KEY_MATERIAL\nMORE_PRIVATE_KEY_MATERIAL\n-----END RSA PRIVATE KEY-----\nfinished",
            1024,
        );
        assert!(!safe.contains("BASE64_PRIVATE_KEY_MATERIAL"));
        assert!(!safe.contains("MORE_PRIVATE_KEY_MATERIAL"));
        assert!(safe.contains("[PEM_REDACTED]"));
        assert!(safe.contains("finished"));

        let incomplete = safe_text(
            "-----BEGIN PRIVATE KEY-----\nINCOMPLETE_PRIVATE_KEY_MATERIAL",
            1024,
        );
        assert!(!incomplete.contains("INCOMPLETE_PRIVATE_KEY_MATERIAL"));
        assert!(incomplete.contains("[PEM_REDACTED]"));
    }

    #[test]
    fn redacts_credentials_embedded_in_url_userinfo() {
        let safe = safe_text(
            "database https://alice:db-password@db.internal:5432/kira and postgres://service:sql-secret@localhost/kira",
            1024,
        );
        assert!(!safe.contains("alice"));
        assert!(!safe.contains("db-password"));
        assert!(!safe.contains("service"));
        assert!(!safe.contains("sql-secret"));
        assert_eq!(safe.matches("[REDACTED]").count(), 2);
    }

    #[test]
    fn redacts_camel_case_api_and_private_keys() {
        let safe = safe_text(
            r#"apiKey=provider-secret privateKey=signing-secret "clientApiKey":"json-secret" openrouterKey=router-secret APIKey=legacy-secret"#,
            1024,
        );
        for secret in ["provider-secret", "signing-secret", "json-secret", "router-secret", "legacy-secret"] {
            assert!(!safe.contains(secret));
        }
        assert!(safe.contains("apiKey=[REDACTED]"));
        assert!(safe.contains("privateKey=[REDACTED]"));
        assert!(safe.contains("clientApiKey=[REDACTED]"));
        assert!(safe.contains("openrouterKey=[REDACTED]"));
        assert!(safe.contains("APIKey=[REDACTED]"));
    }

    #[test]
    fn redacts_basic_authorization_credentials() {
        let safe = safe_text(
            "Authorization: Basic dXNlcjpwYXNz",
            1024,
        );
        assert!(!safe.contains("dXNlcjpwYXNz"));
        assert!(safe.contains("Authorization=[REDACTED]"));
    }

    #[test]
    fn redacts_complete_json_and_bearer_secret_values() {
        let safe = safe_text(
            r#"{"api_key":"do not leak", "password": "my secret phrase", authorization: Bearer auth-secret}"#,
            1024,
        );
        for secret in ["do", "not", "leak", "my", "secret", "phrase", "auth-secret"] {
            assert!(!safe.split_whitespace().any(|word| word.contains(secret)));
        }
        assert!(safe.contains("api_key=[REDACTED]"));
        assert!(safe.contains("password=[REDACTED]"));
        assert!(safe.contains("authorization=[REDACTED]"));
    }

    #[test]
    fn redacts_tavily_api_keys_in_unstructured_messages() {
        let key = "tvly-abcdefghijklmnopqrstuvwxyz";
        let safe = safe_text(
            &format!("search failed with credential {key}"),
            1024,
        );

        assert!(!safe.contains(key));
        assert!(safe.contains("[REDACTED]"));
    }

    #[test]
    fn redacts_google_ai_studio_api_keys_in_unstructured_messages() {
        let key = "AIzaSyD3MOabcdefghijklmnopqrstuv";
        let safe = safe_text(
            &format!("Gemini failed key={key}; provider returned \"{key}\""),
            1024,
        );

        assert!(!safe.contains(key));
        assert_eq!(safe.matches("[REDACTED]").count(), 2);
    }

    #[test]
    fn redacts_provider_tokens_inside_arbitrary_key_value_fields() {
        let safe = safe_text(
            r#"client_header=sk-abcdefghijklmnopqrstuvwxyz "custom":"ghp_abcdefghijklmnopqrstuvwxyz""#,
            1024,
        );
        assert!(!safe.contains("sk-abcdefghijklmnopqrstuvwxyz"));
        assert!(!safe.contains("ghp_abcdefghijklmnopqrstuvwxyz"));
        assert_eq!(safe.matches("[REDACTED]").count(), 2);
    }

    #[test]
    fn redacts_additional_provider_and_cloud_access_tokens() {
        let tokens = [
            "ya29.abcdefghijklmnopqrstuvwxyz",
            "hf_abcdefghijklmnopqrstuvwxyz",
            "AKIAABCDEFGHIJKLMNOP",
            "npm_abcdefghijklmnopqrstuvwxyz",
            "pypi-abcdefghijklmnopqrstuvwxyz",
        ];
        let message = format!("cloud credentials: {}", tokens.join(" "));
        let safe = safe_text(&message, 1024);

        for token in tokens {
            assert!(!safe.contains(token), "token was not redacted: {token}");
        }
        assert_eq!(safe.matches("[REDACTED]").count(), 5);
    }

    #[test]
    fn redacts_absolute_and_relative_unix_paths_outside_known_roots() {
        let safe = safe_text(
            "failed to read /etc/kira/settings.toml; workspace ~/Kira/secrets/config.json file=../private/token.txt",
            1024,
        );
        assert!(!safe.contains("/etc/kira"));
        assert!(!safe.contains("~/Kira"));
        assert!(!safe.contains("../private"));
        assert_eq!(safe.matches("[PATH_REDACTED]").count(), 3);
    }

    #[test]
    fn telemetry_payload_is_bounded_before_entering_the_queue() {
        let event = sanitize_event(RuntimeEvent {
            component: "c".repeat(1024),
            operation: "op".repeat(1024),
            status: "status".repeat(128),
            duration_ms: None,
            trace_id: Some("trace".repeat(128)),
            details: (0..100).map(|index| (format!("field_{index}"), "v".repeat(5000))).collect(),
        });
        assert!(event.component.len() <= 128);
        assert!(event.operation.len() <= 128);
        assert!(event.status.len() <= 32);
        assert!(event.trace_id.as_ref().unwrap().len() <= 256);
        assert_eq!(event.details.len(), 32);
        assert!(event.details.iter().all(|(key, value)| key.len() <= 128 && value.len() <= 1024));
        let persian = safe_text(&"ش".repeat(300), 128);
        assert!(persian.len() <= 128);
        assert!(persian.is_char_boundary(persian.len()));
        let path_safe = safe_text(r#"A:\Project KIRA\private\token.json /home/kira/.config/secret"#, 1024);
        assert!(!path_safe.contains("private"));
        assert!(!path_safe.contains("secret"));
        let invalid_duration = sanitize_event(RuntimeEvent {
            component: "test".to_owned(),
            operation: "test".to_owned(),
            status: "ok".to_owned(),
            duration_ms: Some(f64::NAN),
            trace_id: None,
            details: Vec::new(),
        });
        assert!(invalid_duration.duration_ms.is_none());
    }

}
