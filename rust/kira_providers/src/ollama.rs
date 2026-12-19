use crate::common::*;
use kira_chat::gateway::{
    ModelProvider, ModelRequest, ToolCall, ToolExchange, ToolSpec, TurnOutput,
};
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
        let mut msgs = vec![json!({"role": "system", "content": q.system_prompt})];
        msgs.extend(non_empty(&q.messages).map(|m| {
            let role = role_for(&m.role, "assistant");
            let mut v = json!({"role": role, "content": m.content});
            let imgs = image_parts(m);
            if role == "user" && !imgs.is_empty() {
                // Ollama takes raw base64, no data-URL prefix
                v["images"] = imgs.iter().map(|i| json!(i.data)).collect();
            }
            v
        }));
        if !history.is_empty() {
            let calls: Vec<Value> = history
                .iter()
                .map(|h| json!({"function": {"name": h.call.name, "arguments": h.call.arguments}}))
                .collect();
            msgs.push(json!({"role": "assistant", "content": "", "tool_calls": calls}));
            msgs.extend(
                history.iter().map(
                    |h| json!({"role": "tool", "tool_name": h.call.name, "content": h.result}),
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
        let endpoint = format!("{}/api/chat", self.base_url);
        let agent = guarded_agent(
            &endpoint,
            q.timeout.min(std::time::Duration::from_secs(3)),
            q.timeout,
            true,
            false,
            cancel,
        )?;
        let resp = agent
            .post(&endpoint)
            .send_json(body)
            .map_err(map_error)?;
        let mut full = String::new();
        let mut calls: Vec<ToolCall> = Vec::new();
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
            for c in v["message"]["tool_calls"].as_array().into_iter().flatten() {
                if let Some(name) = c["function"]["name"].as_str() {
                    let args = &c["function"]["arguments"];
                    calls.push(ToolCall {
                        id: crate::common::synthetic_call_id(),
                        name: name.to_string(),
                        arguments: if args.is_null() {
                            json!({})
                        } else {
                            args.clone()
                        },
                    });
                }
            }
            Ok(v["done"].as_bool().unwrap_or(false))
        })?;
        if cancel.load(std::sync::atomic::Ordering::SeqCst) {
            calls.clear();
        }
        Ok(TurnOutput { text: full, calls })
    }
}
