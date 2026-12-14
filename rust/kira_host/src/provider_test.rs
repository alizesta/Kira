//! `providers.test_connection` (SEC-002): tests one saved provider key on request.
//! The reply carries only the provider id, the credential state code and the HTTP status.
//! It never contains the key, the URL, request headers or any response body.
use crate::providers::RouteRegistry;
use kira_app::settings::{SecretState, SettingsAuthorizer};
use crate::settings_runtime::{SettingsHandle};
use kira_ipc::dispatch::Dispatcher;
use kira_ipc::envelope::IpcError;
use kira_providers::connection_test::{probe, ConnectionProbe, ConnectionReport};
use kira_providers::credential::CredentialState;
use serde_json::{json, Value};
use std::sync::Arc;
use std::time::Duration;

const GOOGLE_MODELS_URL: &str = "https://generativelanguage.googleapis.com/v1beta/models";
const TIMEOUT: Duration = Duration::from_secs(8);

#[derive(Debug, PartialEq, Eq)]
struct Target {
    url: String,
    header: &'static str,
    bearer: bool,
}

/// Model-list URL for an OpenAI-compatible base URL.
fn models_url(base: &str) -> String {
    let base = base.trim().trim_end_matches('/');
    if base.ends_with("/v1") || base.ends_with("/openai") {
        format!("{base}/models")
    } else {
        format!("{base}/v1/models")
    }
}

fn target_for(provider_id: &str, user_provider: Option<(String, bool)>) -> Option<Target> {
    if provider_id == "google" {
        return Some(Target {
            url: GOOGLE_MODELS_URL.to_owned(),
            header: "x-goog-api-key",
            bearer: false,
        });
    }
    let (base, _local) = user_provider?;
    Some(Target {
        url: models_url(&base),
        header: "Authorization",
        bearer: true,
    })
}

fn read_secret<A>(settings: &SettingsHandle<A>, key_name: &str) -> Result<String, CredentialState>
where
    A: SettingsAuthorizer + 'static,
{
    settings
        .with(|st| {
            Ok(match st.secret_state(key_name) {
                SecretState::NotConfigured => Err(CredentialState::NotConfigured),
                SecretState::Unreadable => Err(CredentialState::UnreadableForThisUser),
                SecretState::Readable => st
                    .with_secret_for_provider(key_name, |b| String::from_utf8(b.to_vec()).ok())
                    .ok()
                    .flatten()
                    .ok_or(CredentialState::UnreadableForThisUser),
            })
        })
        .unwrap_or(Err(CredentialState::UnreadableForThisUser))
}

fn reply(report: &ConnectionReport) -> Value {
    json!({
        "provider_id": report.provider,
        "state": report.state.code(),
        "http_status": report.http_status,
    })
}

pub fn register<A>(
    d: &mut Dispatcher,
    registry: Arc<RouteRegistry>,
    settings: SettingsHandle<A>,
) -> Result<(), String>
where
    A: SettingsAuthorizer + 'static,
{
    d.register(
        "providers.test_connection",
        Box::new(move |r| {
            let id = r
                .payload
                .get("provider_id")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .ok_or_else(|| IpcError::new("invalid_payload", "provider_id is required", false))?
                .to_owned();
            let user = registry.user_provider(&id);
            let local = user.as_ref().is_some_and(|(_, local)| *local);
            let target = target_for(&id, user)
                .ok_or_else(|| IpcError::new("invalid_payload", "unknown provider", false))?;
            let secret = read_secret(&settings, &format!("providers.{id}.api_key"));
            let report = match secret {
                Ok(key) => {
                    let value = if target.bearer { format!("Bearer {key}") } else { key };
                    probe(&ConnectionProbe {
                        provider: &id,
                        url: &target.url,
                        auth_header: Some((target.header, &value)),
                        timeout: TIMEOUT,
                    })
                }
                // A local server may legitimately run without a key.
                Err(CredentialState::NotConfigured) if local => probe(&ConnectionProbe {
                    provider: &id,
                    url: &target.url,
                    auth_header: None,
                    timeout: TIMEOUT,
                }),
                Err(state) => ConnectionReport {
                    provider: id.clone(),
                    state,
                    http_status: None,
                },
            };
            Ok(reply(&report))
        }),
    )?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn models_url_covers_v1_openai_and_plain_bases() {
        assert_eq!(models_url("https://api.openai.com/v1"), "https://api.openai.com/v1/models");
        assert_eq!(models_url("https://api.openai.com/v1/"), "https://api.openai.com/v1/models");
        assert_eq!(
            models_url("https://generativelanguage.googleapis.com/v1beta/openai"),
            "https://generativelanguage.googleapis.com/v1beta/openai/models"
        );
        assert_eq!(models_url("http://127.0.0.1:1234"), "http://127.0.0.1:1234/v1/models");
    }

    #[test]
    fn built_in_google_uses_the_key_header_and_user_providers_use_bearer() {
        let google = target_for("google", None).unwrap();
        assert_eq!((google.header, google.bearer), ("x-goog-api-key", false));
        let custom = target_for("custom-x", Some(("https://api.example.com/v1".into(), false))).unwrap();
        assert_eq!((custom.header, custom.bearer), ("Authorization", true));
        assert_eq!(custom.url, "https://api.example.com/v1/models");
    }

    #[test]
    fn unknown_provider_has_no_target() {
        assert!(target_for("custom-missing", None).is_none());
        assert!(target_for("ollama", None).is_none());
    }

    #[test]
    fn reply_contains_state_code_and_status_only() {
        let value = reply(&ConnectionReport {
            provider: "custom-x".into(),
            state: CredentialState::RejectedByProvider,
            http_status: Some(401),
        });
        assert_eq!(
            value,
            json!({"provider_id": "custom-x", "state": "rejected_by_provider", "http_status": 401})
        );
    }
}
