//! OpenAI-compatible chat completions (OpenAI, OpenRouter, custom endpoints), streamed as SSE.
use crate::common::*;
use crate::gemini::KeySource;
use kira_chat::gateway::{ModelProvider, ModelRequest, ToolExchange, ToolSpec, TurnOutput};
use kira_chat::tools::split_image;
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

fn tool_history_messages(history: &[ToolExchange]) -> Vec<Value> {
    let mut messages = Vec::with_capacity(history.len().saturating_add(1));
    let mut image_content = Vec::new();
    for exchange in history {
        let (body, image) = split_image(&exchange.result);
        messages.push(json!({
            "role": "tool",
            "tool_call_id": exchange.call.id,
            "content": body
        }));
        if !exchange.is_error {
            if let Some((mime, data)) = image {
                image_content.push(json!({
                    "type": "text",
                    "text": format!("Image returned by tool {}:", exchange.call.name)
                }));
                image_content.push(json!({
                    "type": "image_url",
                    "image_url": {
                        "url": format!("data:{mime};base64,{data}")
                    }
                }));
            }
        }
    }
    // Keep all tool responses contiguous for Chat Completions, then attach returned
    // visual evidence as a user multimodal message before the next model turn.
    if !image_content.is_empty() {
        messages.push(json!({"role": "user", "content": image_content}));
    }
    messages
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
            msgs.extend(tool_history_messages(history));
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
            acc.finish()?
        };
        Ok(TurnOutput { text: full, calls })
    }
}

#[cfg(test)]
mod tool_image_history_tests {
    use super::*;
    use kira_chat::gateway::ToolCall;
    use kira_chat::tools::with_image;
    use serde_json::json;

    fn exchange(result: String, is_error: bool, name: &str) -> ToolExchange {
        ToolExchange {
            call: ToolCall {
                id: format!("{name}-call"),
                name: name.to_owned(),
                arguments: json!({}),
            },
            result,
            is_error,
        }
    }

    #[test]
    fn tool_images_are_forwarded_as_a_user_multimodal_message_after_tool_results() {
        let history = [exchange(with_image("fresh frame", "image/png", "AQID"), false, "desktop_live_frame")];
        let messages = tool_history_messages(&history);
        assert_eq!(messages.len(), 2);
        assert_eq!(messages[0]["role"], "tool");
        assert_eq!(messages[0]["content"], "fresh frame");
        assert_eq!(messages[1]["role"], "user");
        assert_eq!(messages[1]["content"][1]["type"], "image_url");
        assert_eq!(
            messages[1]["content"][1]["image_url"]["url"],
            "data:image/png;base64,AQID"
        );
    }

    #[test]
    fn failed_tool_results_never_forward_image_pixels() {
        let history = [exchange(with_image("capture refused", "image/png", "AQID"), true, "desktop_live_frame")];
        let messages = tool_history_messages(&history);
        assert_eq!(messages.len(), 1);
        assert_eq!(messages[0]["content"], "capture refused");
    }
}

