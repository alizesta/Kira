//! OpenAI-compatible chat completions (OpenAI, OpenRouter, custom endpoints), streamed as SSE.
use crate::common::*;
use crate::gemini::KeySource;
use kira_chat::gateway::{ModelProvider, ModelRequest};
use kira_chat::retry::ProviderError;
use kira_chat::route::Route;
use serde_json::{json, Value};
use std::io::BufReader;
use std::sync::atomic::AtomicBool;
use std::sync::Arc;

pub struct OpenAiProvider {
    base_url: String,
    keys: Arc<dyn KeySource>,
    /// Local servers (llama.cpp, LM Studio) may run without a key.
    key_required: bool,
}

impl OpenAiProvider {
    pub fn new(base_url: &str, keys: Arc<dyn KeySource>, key_required: bool) -> Self {
        Self {
            base_url: base_url.trim_end_matches('/').to_string(),
            keys,
            key_required,
        }
    }

    fn endpoint(&self) -> String {
        if self.base_url.ends_with("/v1") {
            format!("{}/chat/completions", self.base_url)
        } else {
            format!("{}/v1/chat/completions", self.base_url)
        }
    }
}

impl ModelProvider for OpenAiProvider {
    fn stream(
        &self,
        route: &Route,
        q: &ModelRequest,
        cancel: &AtomicBool,
        emit: &mut dyn FnMut(&str),
    ) -> Result<String, ProviderError> {
        let key = self.keys.key().filter(|k| !k.is_empty());
        if key.is_none() && self.key_required {
            return Err(ProviderError::new("auth", "no API key configured", false));
        }
        let mut msgs = vec![json!({"role": "system", "content": q.system_prompt})];
        msgs.extend(
            non_empty(&q.messages)
                .filter(|m| m.role != "system")
                .map(|m| json!({"role": role_for(&m.role, "assistant"), "content": m.content})),
        );
        let body = json!({"model": route.model, "messages": msgs, "stream": true});
        let agent = ureq::AgentBuilder::new()
            .timeout_connect(std::time::Duration::from_secs(5))
            .timeout_read(q.timeout)
            .build();
        let mut request = agent.post(&self.endpoint());
        if let Some(k) = &key {
            request = request.set("Authorization", &format!("Bearer {k}"));
        }
        let resp = request.send_json(body).map_err(map_error)?;
        let mut full = String::new();
        for_each_line(BufReader::new(resp.into_reader()), cancel, |line| {
            let Some(data) = line.strip_prefix("data:") else {
                return Ok(false);
            };
            let data = data.trim();
            if data == "[DONE]" {
                return Ok(true);
            }
            let v: Value = serde_json::from_str(data).map_err(|_| {
                ProviderError::new("bad_response", "provider sent an unreadable stream", true)
            })?;
            if v.get("error").is_some() {
                return Err(ProviderError::new("server_error", "provider failed", true));
            }
            if let Some(t) = v["choices"][0]["delta"]["content"]
                .as_str()
                .filter(|t| !t.is_empty())
            {
                full.push_str(t);
                emit(t);
            }
            Ok(false)
        })?;
        Ok(full)
    }
}
