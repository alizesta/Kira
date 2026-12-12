//! Bounded tool-call loop over `ModelGateway::run_turn` (KRP-018). The model asks for tools, a
//! `ToolPort` runs them (authorization, approvals and execution live behind that port), and the
//! results are replayed on the next round. Rounds, calls per round and result size are bounded;
//! cancellation is checked before every round and every call.
use crate::gateway::{
    ModelGateway, ModelRequest, Outcome, ToolCall, ToolExchange, ToolSpec, TurnOutcome,
};
use crate::retry::ProviderError;
use crate::route::Route;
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
                    let result = if index >= config.max_calls_per_round {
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
