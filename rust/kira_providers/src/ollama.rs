use crate::common::*;
use kira_chat::gateway::{ModelProvider, ModelRequest};
use kira_chat::retry::ProviderError;
use kira_chat::route::Route;
use serde_json::{json, Value};
use std::io::BufReader;
use std::sync::atomic::AtomicBool;

pub struct OllamaProvider {
    base_url: String,
}

impl OllamaProvider {
    /// `base_url` like `http://127.0.0.1:11434`. Local only: nothing here ever carries a key.
    pub fn new(base_url: &str) -> Self {
        Self {
            base_url: base_url.trim_end_matches('/').to_string(),
        }
    }
}

impl ModelProvider for OllamaProvider {
    fn stream(
        &self,
        route: &Route,
        q: &ModelRequest,
        cancel: &AtomicBool,
        emit: &mut dyn FnMut(&str),
    ) -> Result<String, ProviderError> {
        let mut msgs = vec![json!({"role": "system", "content": q.system_prompt})];
        msgs.extend(
            non_empty(&q.messages)
                .map(|m| json!({"role": role_for(&m.role, "assistant"), "content": m.content})),
        );
        let body = json!({"model": route.model, "messages": msgs, "stream": true});
        let agent = ureq::AgentBuilder::new()
            .timeout_connect(std::time::Duration::from_secs(3))
            .timeout_read(q.timeout)
            .build();
        let resp = agent
            .post(&format!("{}/api/chat", self.base_url))
            .send_json(body)
            .map_err(map_error)?;
        let mut full = String::new();
        for_each_line(BufReader::new(resp.into_reader()), cancel, |line| {
            let v: Value = serde_json::from_str(line).map_err(|_| {
                ProviderError::new("bad_response", "provider sent an unreadable stream", true)
            })?;
            if v.get("error").is_some() {
                return Err(ProviderError::new("server_error", "provider failed", true));
            }
            if let Some(t) = v["message"]["content"].as_str().filter(|t| !t.is_empty()) {
                full.push_str(t);
                emit(t);
            }
            Ok(v["done"].as_bool().unwrap_or(false))
        })?;
        Ok(full)
    }
}
