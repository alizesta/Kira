//! Anthropic Messages API, streamed as SSE.
use crate::common::*;
use crate::gemini::KeySource;
use kira_chat::gateway::{ModelProvider, ModelRequest};
use kira_chat::retry::ProviderError;
use kira_chat::route::Route;
use serde_json::{json, Value};
use std::io::BufReader;
use std::sync::atomic::AtomicBool;
use std::sync::Arc;

const MAX_TOKENS: u32 = 4096;

pub struct AnthropicProvider {
    base_url: String,
    keys: Arc<dyn KeySource>,
}

impl AnthropicProvider {
    pub fn new(base_url: &str, keys: Arc<dyn KeySource>) -> Self {
        Self {
            base_url: base_url.trim_end_matches('/').to_string(),
            keys,
        }
    }
}

impl ModelProvider for AnthropicProvider {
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
        let messages: Vec<Value> = non_empty(&q.messages)
            .filter(|m| m.role != "system")
            .map(|m| json!({"role": role_for(&m.role, "assistant"), "content": m.content}))
            .collect();
        let body = json!({
            "model": route.model,
            "max_tokens": MAX_TOKENS,
            "system": q.system_prompt,
            "messages": messages,
            "stream": true,
        });
        let agent = ureq::AgentBuilder::new()
            .timeout_connect(std::time::Duration::from_secs(5))
            .timeout_read(q.timeout)
            .build();
        let resp = agent
            .post(&format!("{}/v1/messages", self.base_url))
            .set("x-api-key", &key)
            .set("anthropic-version", "2023-06-01")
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
            match v["type"].as_str() {
                Some("error") => {
                    return Err(match v["error"]["type"].as_str() {
                        Some("overloaded_error") | Some("rate_limit_error") => ProviderError::new(
                            "quota",
                            "provider quota or rate limit reached",
                            true,
                        ),
                        Some("authentication_error") | Some("permission_error") => {
                            ProviderError::new("auth", "provider rejected the credentials", false)
                        }
                        _ => ProviderError::new("server_error", "provider failed", true),
                    })
                }
                Some("content_block_delta") => {
                    if let Some(t) = v["delta"]["text"].as_str().filter(|t| !t.is_empty()) {
                        full.push_str(t);
                        emit(t);
                    }
                }
                Some("message_stop") => return Ok(true),
                _ => {}
            }
            Ok(false)
        })?;
        Ok(full)
    }
}
