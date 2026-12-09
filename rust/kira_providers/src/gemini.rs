use crate::common::*;
use kira_chat::gateway::{ModelProvider, ModelRequest};
use kira_chat::retry::ProviderError;
use kira_chat::route::Route;
use serde_json::{json, Value};
use std::io::BufReader;
use std::sync::atomic::AtomicBool;
use std::sync::Arc;

/// The key is fetched per call so rotation takes effect and it is never stored in the driver.
pub trait KeySource: Send + Sync {
    fn key(&self) -> Option<String>;
}

pub struct GeminiProvider {
    base_url: String,
    keys: Arc<dyn KeySource>,
}

impl GeminiProvider {
    pub fn new(base_url: &str, keys: Arc<dyn KeySource>) -> Self {
        Self {
            base_url: base_url.trim_end_matches('/').to_string(),
            keys,
        }
    }
}

impl ModelProvider for GeminiProvider {
    fn stream(
        &self,
        route: &Route,
        q: &ModelRequest,
        cancel: &AtomicBool,
        emit: &mut dyn FnMut(&str),
    ) -> Result<String, ProviderError> {
        let key = self
            .keys
            .key()
            .filter(|k| !k.is_empty())
            .ok_or_else(|| ProviderError::new("auth", "no API key configured", false))?;
        let contents: Vec<Value> = non_empty(&q.messages)
            .filter(|m| m.role != "system")
            .map(|m| json!({"role": role_for(&m.role, "model"), "parts": [{"text": m.content}]}))
            .collect();
        let body = json!({"systemInstruction": {"parts": [{"text": q.system_prompt}]}, "contents": contents});
        let url = format!(
            "{}/v1beta/models/{}:streamGenerateContent?alt=sse",
            self.base_url, route.model
        );
        let agent = ureq::AgentBuilder::new()
            .timeout_connect(std::time::Duration::from_secs(5))
            .timeout_read(q.timeout)
            .build();
        // header, never the query string: URLs end up in logs and error text
        let resp = agent
            .post(&url)
            .set("x-goog-api-key", &key)
            .send_json(body)
            .map_err(map_error)?;
        let mut full = String::new();
        for_each_line(BufReader::new(resp.into_reader()), cancel, |line| {
            let Some(data) = line.strip_prefix("data:") else {
                return Ok(false);
            };
            let v: Value = serde_json::from_str(data.trim()).map_err(|_| {
                ProviderError::new("bad_response", "provider sent an unreadable stream", true)
            })?;
            if let Some(reason) = v["promptFeedback"]["blockReason"].as_str() {
                return Err(ProviderError::new(
                    "blocked",
                    &format!("prompt blocked: {reason}"),
                    false,
                ));
            }
            for part in v["candidates"][0]["content"]["parts"]
                .as_array()
                .into_iter()
                .flatten()
            {
                if let Some(t) = part["text"].as_str().filter(|t| !t.is_empty()) {
                    full.push_str(t);
                    emit(t);
                }
            }
            Ok(false)
        })?;
        Ok(full)
    }
}
