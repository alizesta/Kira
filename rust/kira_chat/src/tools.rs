//! Bounded tool-call loop over `ModelGateway::run_turn` (KRP-018). The model asks for tools, a
//! `ToolPort` runs them (authorization, approvals and execution live behind that port), and the
//! results are replayed on the next round. Rounds, calls per round and result size are bounded;
//! cancellation is checked before every round and every call.
use crate::gateway::{
    ModelGateway, ModelRequest, Outcome, ToolCall, ToolExchange, ToolSpec, TurnOutcome,
};
use crate::retry::ProviderError;
use crate::route::Route;
use std::collections::HashSet;
use std::sync::atomic::{AtomicBool, Ordering};

/// What one tool call produced. `text` is already safe to show the model.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ToolResult {
    pub text: String,
    pub is_error: bool,
}

pub trait ToolPort {
    /// Tools the model may call this turn (may be empty).
    fn specs(&self) -> Vec<ToolSpec>;
    /// Run one call. Authorization and owner approval happen inside; a refusal is an error result.
    fn execute(&self, call: &ToolCall, cancel: &AtomicBool) -> ToolResult;
}

#[derive(Clone, Debug)]
pub struct LoopConfig {
    pub max_rounds: u32,
    pub max_calls_per_round: usize,
    pub max_result_chars: usize,
}

impl Default for LoopConfig {
    fn default() -> Self {
        Self {
            max_rounds: 6,
            max_calls_per_round: 4,
            max_result_chars: 20_000,
        }
    }
}

/// Observer for UI progress; all methods default to no-ops.
pub trait ToolObserver {
    fn call_started(&mut self, _call: &ToolCall) {}
    fn call_finished(&mut self, _call: &ToolCall, _result: &ToolResult) {}
}

pub struct NoObserver;
impl ToolObserver for NoObserver {}

fn clip(text: &str, max: usize) -> String {
    if text.chars().count() <= max {
        return text.to_owned();
    }
    let mut out: String = text.chars().take(max).collect();
    out.push_str("\n[truncated]");
    out
}

/// Run until the model answers without asking for tools. Returns the outcome and every exchange.
/// `text` of a completed run is all text streamed across rounds, so it equals the streamed content.
#[allow(clippy::too_many_arguments)]
pub fn run_tool_loop(
    gateway: &ModelGateway,
    plan: &[Route],
    request: &ModelRequest,
    tools: &dyn ToolPort,
    config: &LoopConfig,
    cancel: &AtomicBool,
    observer: &mut dyn ToolObserver,
    emit: &mut dyn FnMut(&str),
) -> (Outcome, Vec<ToolExchange>) {
    let specs = tools.specs();
    let mut exchanges: Vec<ToolExchange> = Vec::new();
    let mut streamed = String::new();
    // Provider tool-call IDs are idempotency keys for this user turn. A replayed ID must
    // never execute the same side effect twice, even if the model repeats it in a later round.
    let mut executed_call_ids = HashSet::new();
    let mut rounds = 0u32;
    loop {
        if cancel.load(Ordering::SeqCst) {
            return (Outcome::Cancelled { partial: streamed }, exchanges);
        }
        let mut sink = |chunk: &str| {
            streamed.push_str(chunk);
            emit(chunk);
        };
        let (outcome, _) = gateway.run_turn(plan, request, &specs, &exchanges, cancel, &mut sink);
        match outcome {
            TurnOutcome::Cancelled { .. } => {
                return (Outcome::Cancelled { partial: streamed }, exchanges)
            }
            TurnOutcome::Failed { error, .. } => {
                return (
                    Outcome::Failed {
                        error,
                        partial: streamed,
                    },
                    exchanges,
                )
            }
            TurnOutcome::Completed { route_id, output } => {
                if output.calls.is_empty() {
                    let text = if streamed.is_empty() {
                        output.text
                    } else {
                        streamed
                    };
                    return (Outcome::Completed { route_id, text }, exchanges);
                }
                rounds += 1;
                if rounds >= config.max_rounds {
                    return (
                        Outcome::Failed {
                            error: ProviderError::new(
                                "tool_rounds_exceeded",
                                "The model kept asking for tools",
                                false,
                            ),
                            partial: streamed,
                        },
                        exchanges,
                    );
                }
                for (index, call) in output.calls.iter().enumerate() {
                    if cancel.load(Ordering::SeqCst) {
                        return (Outcome::Cancelled { partial: streamed }, exchanges);
                    }
                    let result = if call.id.trim().is_empty() || call.id.chars().count() > 256 {
                        ToolResult {
                            text: "rejected: invalid tool call id".into(),
                            is_error: true,
                        }
                    } else if !executed_call_ids.insert(call.id.clone()) {
                        ToolResult {
                            text: "rejected: duplicate tool call id; side effect was not repeated".into(),
                            is_error: true,
                        }
                    } else if index >= config.max_calls_per_round {
                        ToolResult {
                            text: "skipped: too many tool calls in one round".into(),
                            is_error: true,
                        }
                    } else {
                        observer.call_started(call);
                        let mut r = tools.execute(call, cancel);
                        r.text = clip(&r.text, config.max_result_chars);
                        r
                    };
                    observer.call_finished(call, &result);
                    exchanges.push(ToolExchange {
                        call: call.clone(),
                        result: result.text,
                        is_error: result.is_error,
                    });
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gateway::{
        GatewayConfig, ModelProvider, ModelRequest, ModelGateway, ToolCall,
        ToolExchange, ToolSpec, TurnOutput,
    };
    use crate::retry::ProviderError;
    use crate::route::{Kind, Route};
    use crate::state::ProviderRuntimeState;
    use kira_core::kernel::SystemMonotonic;
    use serde_json::json;
    use std::collections::VecDeque;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::{Arc, Mutex};
    use std::time::Duration;

    struct ScriptedProvider(Mutex<VecDeque<TurnOutput>>);

    impl ModelProvider for ScriptedProvider {
        fn stream(
            &self,
            _route: &Route,
            _request: &ModelRequest,
            _cancel: &AtomicBool,
            _emit: &mut dyn FnMut(&str),
        ) -> Result<String, ProviderError> {
            Ok(String::new())
        }

        fn stream_turn(
            &self,
            _route: &Route,
            _request: &ModelRequest,
            _tools: &[ToolSpec],
            _history: &[ToolExchange],
            _cancel: &AtomicBool,
            _emit: &mut dyn FnMut(&str),
        ) -> Result<TurnOutput, ProviderError> {
            self.0
                .lock()
                .unwrap()
                .pop_front()
                .ok_or_else(|| ProviderError::new("script_exhausted", "no scripted turn", false))
        }
    }

    struct CountingTool(Arc<AtomicUsize>);

    impl ToolPort for CountingTool {
        fn specs(&self) -> Vec<ToolSpec> {
            vec![ToolSpec {
                name: "side_effect".into(),
                description: "test side effect".into(),
                schema: json!({"type": "object"}),
            }]
        }

        fn execute(&self, _call: &ToolCall, _cancel: &AtomicBool) -> ToolResult {
            self.0.fetch_add(1, Ordering::SeqCst);
            ToolResult { text: "applied".into(), is_error: false }
        }
    }

    fn route() -> Route {
        Route {
                minimal_thinking: false,
            id: "local".into(),
            provider: "local".into(),
            model: "test".into(),
            kind: Kind::Local,
            is_google: false,
            supports_vision: false,
            vision_enabled: false,
        }
    }

    fn call(id: &str) -> ToolCall {
        ToolCall { id: id.into(), name: "side_effect".into(), arguments: json!({}) }
    }

    #[test]
    fn repeated_provider_call_id_never_repeats_a_tool_side_effect() {
        let provider = Arc::new(ScriptedProvider(Mutex::new(VecDeque::from([
            TurnOutput { text: String::new(), calls: vec![call("call-1")] },
            TurnOutput { text: String::new(), calls: vec![call("call-1")] },
            TurnOutput { text: "finished".into(), calls: Vec::new() },
        ]))));
        let gateway = ModelGateway::new(
            provider,
            Arc::new(ProviderRuntimeState::new()),
            Arc::new(SystemMonotonic::default()),
            GatewayConfig::default(),
        );
        let executed = Arc::new(AtomicUsize::new(0));
        let request = ModelRequest {
                minimal_thinking: false,
            system_prompt: String::new(),
            messages: Vec::new(),
            replay_policy: crate::retry::ReplayPolicy::Never,
            timeout: Duration::from_secs(10),
        };
        let mut emit = |_: &str| {};
        let (outcome, exchanges) = run_tool_loop(
            &gateway,
            &[route()],
            &request,
            &CountingTool(executed.clone()),
            &LoopConfig::default(),
            &AtomicBool::new(false),
            &mut NoObserver,
            &mut emit,
        );
        assert_eq!(executed.load(Ordering::SeqCst), 1);
        assert_eq!(exchanges.len(), 2);
        assert!(!exchanges[0].is_error);
        assert!(exchanges[1].is_error);
        assert!(exchanges[1].result.contains("duplicate tool call id"));
        assert!(matches!(outcome, Outcome::Completed { .. }));
    }

    #[test]
    fn empty_tool_call_ids_are_rejected_without_execution() {
        let provider = Arc::new(ScriptedProvider(Mutex::new(VecDeque::from([
            TurnOutput { text: String::new(), calls: vec![call("")] },
            TurnOutput { text: "finished".into(), calls: Vec::new() },
        ]))));
        let gateway = ModelGateway::new(
            provider,
            Arc::new(ProviderRuntimeState::new()),
            Arc::new(SystemMonotonic::default()),
            GatewayConfig::default(),
        );
        let executed = Arc::new(AtomicUsize::new(0));
        let request = ModelRequest {
                minimal_thinking: false,
            system_prompt: String::new(),
            messages: Vec::new(),
            replay_policy: crate::retry::ReplayPolicy::Never,
            timeout: Duration::from_secs(10),
        };
        let mut emit = |_: &str| {};
        let (_, exchanges) = run_tool_loop(
            &gateway,
            &[route()],
            &request,
            &CountingTool(executed.clone()),
            &LoopConfig::default(),
            &AtomicBool::new(false),
            &mut NoObserver,
            &mut emit,
        );
        assert_eq!(executed.load(Ordering::SeqCst), 0);
        assert_eq!(exchanges.len(), 1);
        assert!(exchanges[0].is_error);
        assert!(exchanges[0].result.contains("invalid tool call id"));
    }
}
