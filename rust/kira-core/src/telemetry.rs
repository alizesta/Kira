//! Neutral telemetry contract for the shared kernel (BUG-029/042).
//!
//! Only the event shape and redaction/bounds contract live here. The bounded queue,
//! worker thread, sink installation and runtime counters live in `kira_app::telemetry_runtime`.
use serde::Serialize;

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

#[cfg(test)]
mod tests {
    use super::*;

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
        let persian = safe_text(&"Ø´".repeat(300), 128);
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
