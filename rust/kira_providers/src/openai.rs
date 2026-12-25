//! OpenAI-compatible chat completions (OpenAI, OpenRouter, custom endpoints), streamed as SSE.
use crate::common::*;
use crate::gemini::KeySource;
use kira_chat::gateway::{ModelProvider, ModelRequest, ToolExchange, ToolSpec, TurnOutput};
use kira_chat::retry::ProviderError;
use kira_chat::route::Route;
use serde_json::{json, Value};
use std::io::BufReader;
use std::sync::atomic::AtomicBool;
use std::sync::Arc;
use zeroize::Zeroizing;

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

fn user_content(m: &kira_chat::context::Message) -> Value {
    let imgs = image_parts(m);
    if imgs.is_empty() {
        return json!(m.content);
    }
    let mut parts = vec![json!({"type": "text", "text": m.content})];
    parts.extend(
        imgs.iter()
            .map(|i| json!({"type": "image_url", "image_url": {"url": i.data_url()}})),
    );
    Value::Array(parts)
}

impl ModelProvider for OpenAiProvider {
    fn stream(
        &self,
        route: &Route,
        q: &ModelRequest,
        cancel: &AtomicBool,
        emit: &mut dyn FnMut(&str),
    ) -> Result<String, ProviderError> {
        self.stream_turn(route, q, &[], &[], cancel, emit)
            .map(|o| o.text)
    }

    fn stream_turn(
        &self,
        route: &Route,
        q: &ModelRequest,
        tools: &[ToolSpec],
        history: &[ToolExchange],
        cancel: &AtomicBool,
        emit: &mut dyn FnMut(&str),
    ) -> Result<TurnOutput, ProviderError> {
        let key_lease = match self.keys.lease() {
            Ok(lease) if !lease.is_empty() => Some(lease),
            Ok(_) if !self.key_required => None,
            Err(crate::credential::CredentialAvailability::NotConfigured) if !self.key_required => None,
            Ok(_) => {
                return Err(crate::gemini::missing_key_error(
                    crate::credential::CredentialAvailability::NotConfigured,
                    "provider",
                ));
            }
            Err(availability) => {
                return Err(crate::gemini::missing_key_error(availability, "provider"));
            }
        };
        // The lease stays alive until the entire SSE response has been consumed. This is the
        // only temporary String copy, and its allocation is zeroized at scope exit.
        let authorization = match key_lease.as_ref() {
            Some(lease) => {
                let key = lease.as_str().map_err(|_| ProviderError::new(
                    "credential_invalid_encoding",
                    "stored provider credential is not valid UTF-8",
                    false,
                ))?;
                Some(Zeroizing::new(format!("Bearer {key}")))
            }
            None => None,
        };
        let mut msgs = vec![json!({"role": "system", "content": q.system_prompt})];
        msgs.extend(
            non_empty(&q.messages)
                .filter(|m| m.role != "system")
                .map(|m| match role_for(&m.role, "assistant") {
                    "user" => json!({"role": "user", "content": user_content(m)}),
                    r => json!({"role": r, "content": m.content}),
                }),
        );
        if !history.is_empty() {
            let calls: Vec<Value> = history
                .iter()
                .map(|h| {
                    json!({"id": h.call.id, "type": "function", "function": {
                        "name": h.call.name, "arguments": h.call.arguments.to_string()}})
                })
                .collect();
            msgs.push(json!({"role": "assistant", "content": null, "tool_calls": calls}));
            msgs.extend(
                history.iter().map(
                    |h| json!({"role": "tool", "tool_call_id": h.call.id, "content": h.result}),
                ),
            );
        }
        let mut body = json!({"model": route.model, "messages": msgs, "stream": true});
        if !tools.is_empty() {
            body["tools"] = tools
                .iter()
                .map(|t| {
                    json!({"type": "function", "function": {
                    "name": t.name, "description": t.description, "parameters": t.schema}})
                })
                .collect();
        }
        let agent = guarded_agent(
            &self.endpoint(),
            q.timeout.min(std::time::Duration::from_secs(5)),
            q.timeout,
            true,
            true,
            cancel,
        )?;
        let mut request = agent.post(&self.endpoint());
        if let Some(value) = authorization.as_ref() {
            request = request.set("Authorization", value.as_str());
        }
        let resp = request.send_json(body).map_err(map_error)?;
        let mut full = String::new();
        let mut acc = ToolAcc::default();
        let mut finished = false;
        for_each_line(BufReader::new(resp.into_reader()), cancel, |line| {
            let Some(data) = line.strip_prefix("data:") else {
                return Ok(false);
            };
            let data = data.trim();
            if data == "[DONE]" {
                finished = true;
                return Ok(true);
            }
            let v: Value = serde_json::from_str(data).map_err(|_| {
                ProviderError::new("bad_response", "provider sent an unreadable stream", true)
            })?;
            if v.get("error").is_some() {
                return Err(ProviderError::new("server_error", "provider failed", true));
            }
            finished |= v["choices"][0]["finish_reason"].is_string();
            let delta = &v["choices"][0]["delta"];
            if let Some(t) = delta["content"].as_str().filter(|t| !t.is_empty()) {
                full.push_str(t);
                emit(t);
            }
            for c in delta["tool_calls"].as_array().into_iter().flatten() {
                acc.push(
                    c["index"].as_u64().unwrap_or(0) as usize,
                    c["id"].as_str(),
                    c["function"]["name"].as_str(),
                    c["function"]["arguments"].as_str().unwrap_or(""),
                );
            }
            Ok(false)
        })?;
        let calls = if cancel.load(std::sync::atomic::Ordering::SeqCst) {
            Vec::new()
        } else {
            // A dropped connection must not pass a half answer off as complete.
            if !finished {
                return Err(ProviderError::new("stream_incomplete", "provider stream ended early", true));
            }
            acc.finish()?
        };
        Ok(TurnOutput { text: full, calls })
    }
}
