//! Cancellation is the shared flag of a kira_app `CancelToken` (`token.flag()`).
//! The single provider execution path: policy-ordered routes, cooldown/quota gates, bounded
//! same-target retry, alternate-route failover, cancellation and late-chunk suppression.
//! A stream interrupted after text was already shown is resumed on the next route (the shown
//! text is passed on as a continuation request) instead of failing the turn.
//! Provider drivers are adapters behind `ModelProvider`; they own no route manager.
use crate::context::Message;
use crate::retry::{decide_with_policy, ProviderError, ReplayPolicy, RetryDecision};
use crate::route::Route;
use crate::state::{ProviderRuntimeState, QuotaBlock};
use kira_core::kernel::MonotonicClock;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;

#[derive(Clone, Debug)]
pub struct ModelRequest {
    pub system_prompt: String,
    pub messages: Vec<Message>,
    /// True only when the caller guarantees a replay cannot double-apply effects.
    pub replay_policy: ReplayPolicy,
    pub timeout: Duration,
    /// Per-request minimal thinking flag for action turns.
    pub minimal_thinking: bool,
}

/// A function the model may call. `schema` is a JSON-Schema object for the arguments.
#[derive(Clone, Debug, PartialEq)]
pub struct ToolSpec {
    pub name: String,
    pub description: String,
    pub schema: serde_json::Value,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ToolCall {
    /// Provider-issued id; drivers whose protocol has none synthesize a stable one.
    pub id: String,
    pub name: String,
    pub arguments: serde_json::Value,
}

/// One finished tool call and what the caller's tool returned, replayed on the next turn.
#[derive(Clone, Debug, PartialEq)]
pub struct ToolExchange {
    pub call: ToolCall,
    pub result: String,
    pub is_error: bool,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct TurnOutput {
    pub text: String,
    /// Non-empty when the model stopped to ask for tools; the caller runs them and calls again.
    pub calls: Vec<ToolCall>,
}

pub trait ModelProvider: Send + Sync {
    /// Stream chunks through `emit`; return the final text when the stream completes.
    fn stream(
        &self,
        route: &Route,
        request: &ModelRequest,
        cancel: &AtomicBool,
        emit: &mut dyn FnMut(&str),
    ) -> Result<String, ProviderError>;

    /// One tool-aware turn: `history` are exchanges already executed this turn. Drivers without
    /// tool support refuse (permanent, so failover moves on) instead of silently dropping tools.
    fn stream_turn(
        &self,
        route: &Route,
        request: &ModelRequest,
        tools: &[ToolSpec],
        history: &[ToolExchange],
        cancel: &AtomicBool,
        emit: &mut dyn FnMut(&str),
    ) -> Result<TurnOutput, ProviderError> {
        if !tools.is_empty() || !history.is_empty() {
            return Err(ProviderError::new(
                "tools_unsupported",
                "provider does not support tool calls",
                false,
            ));
        }
        let text = self.stream(route, request, cancel, emit)?;
        Ok(TurnOutput {
            text,
            calls: Vec::new(),
        })
    }
}

#[derive(Clone, Debug)]
pub struct GatewayConfig {
    pub cooldown: Duration,
    pub quota_backoff: Duration,
    pub same_target_retries: u32,
}

/// Wall-clock seconds for the provider's daily-reset calendar; monotonic time cannot know it.
fn unix_now_secs() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

impl Default for GatewayConfig {
    fn default() -> Self {
        Self {
            cooldown: Duration::from_secs(30),
            quota_backoff: Duration::from_secs(300),
            same_target_retries: 1,
        }
    }
}

/// Per-route overrides of the gateway defaults (from the user's route settings).
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct RouteLimits {
    pub timeout: Option<Duration>,
    pub cooldown: Option<Duration>,
}

pub type RouteLimitsFn = Arc<dyn Fn(&str) -> RouteLimits + Send + Sync>;

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Outcome {
    Completed {
        route_id: String,
        text: String,
    },
    Failed {
        error: ProviderError,
        partial: String,
    },
    Cancelled {
        partial: String,
    },
}

/// Result of one tool-aware turn; `output.calls` non-empty means the model wants tools run.
#[derive(Clone, Debug, PartialEq)]
pub enum TurnOutcome {
    Completed {
        route_id: String,
        output: TurnOutput,
    },
    Failed {
        error: ProviderError,
        partial: String,
    },
    Cancelled {
        partial: String,
    },
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Attempt {
    pub route_id: String,
    pub result: String,
}

/// Transport-level interruptions of an otherwise healthy generation. Only these may be resumed
/// on another route after text was already shown; permanent failures (blocked, truncated,
/// credentials) still end the turn.
fn is_stream_interruption(kind: &str) -> bool {
    matches!(
        kind,
        "stream_incomplete" | "stream_broken" | "timeout" | "server_error" | "bad_response"
    )
}

/// The request with the already-shown text attached so the next route continues the reply
/// instead of starting over. The note goes into the last user message, which keeps the role
/// order valid for every provider even when tool exchanges follow the messages.
fn resume_request(request: &ModelRequest, shown: &str) -> ModelRequest {
    let mut resumed = request.clone();
    let note = format!(
        "[Your previous reply to this message was interrupted by a connection error after the \
         text below had already been shown to the user. Continue it from exactly where it stops: \
         do not repeat, restate, summarize or apologise, and output only the continuation. If the \
         text ends in the middle of a word or sentence, continue in the middle of it.]\n\
         <partial_reply>{shown}</partial_reply>"
    );
    match resumed.messages.iter_mut().rev().find(|m| m.role == "user") {
        Some(last) => {
            last.content.push_str("\n\n");
            last.content.push_str(&note);
        }
        None => resumed.messages.push(Message::new("user", &note)),
    }
    resumed
}

pub struct ModelGateway {
    provider: Arc<dyn ModelProvider>,
    state: Arc<ProviderRuntimeState>,
    clock: Arc<dyn MonotonicClock>,
    config: GatewayConfig,
    limits: Option<RouteLimitsFn>,
    recovery_notice: Option<Arc<dyn Fn(&str) + Send + Sync>>,
}

impl ModelGateway {
    pub fn new(
        provider: Arc<dyn ModelProvider>,
        state: Arc<ProviderRuntimeState>,
        clock: Arc<dyn MonotonicClock>,
        config: GatewayConfig,
    ) -> Self {
        Self {
            provider,
            state,
            clock,
            config,
            limits: None,
            recovery_notice: None,
        }
    }

    /// Receives the one brief recovery notice per turn (OPT-092). It is a status line, never
    /// part of the answer text, and is sent only before any answer text was shown.
    pub fn with_recovery_notice(mut self, notice: Arc<dyn Fn(&str) + Send + Sync>) -> Self {
        self.recovery_notice = Some(notice);
        self
    }

    /// Applies per-route timeout/cooldown; routes without an override keep the defaults.
    pub fn with_route_limits(mut self, limits: RouteLimitsFn) -> Self {
        self.limits = Some(limits);
        self
    }

    fn limits_for(&self, route_id: &str) -> RouteLimits {
        self.limits.as_ref().map(|f| f(route_id)).unwrap_or_default()
    }

    /// The request with this route's timeout override applied.
    fn request_for(&self, route: &Route, request: &ModelRequest) -> ModelRequest {
        let mut routed = request.clone();
        if let Some(timeout) = self.limits_for(&route.id).timeout {
            routed.timeout = timeout;
        }
        // `request.minimal_thinking` marks a bounded question, which the Google driver serves with a
        // cheaper model. The owner's effort setting stays on the route so it never swaps the model.
        routed
    }

    pub fn state(&self) -> &ProviderRuntimeState {
        &self.state
    }

    fn scope(r: &Route) -> (String, String) {
        (r.provider.clone(), r.model.clone())
    }

    fn gated(&self, r: &Route) -> Option<&'static str> {
        let c = &*self.clock;
        if !self.state.cooldown_remaining(&r.id, c).is_zero() {
            Some("route_cooldown")
        } else if !self
            .state
            .model_cooldown_remaining(&Self::scope(r), c)
            .is_zero()
        {
            Some("model_cooldown")
        } else if self.state.quota_status(&Self::scope(r), c).is_some() {
            Some("quota_blocked")
        } else {
            None
        }
    }

    /// Run the plan. `emit` receives only chunks that arrive while the turn is still live.
    pub fn run(
        &self,
        plan: &[Route],
        request: &ModelRequest,
        cancel: &AtomicBool,
        emit: &mut dyn FnMut(&str),
    ) -> (Outcome, Vec<Attempt>) {
        let (outcome, attempts) = self.drive(
            plan,
            request.replay_policy,
            cancel,
            emit,
            &mut |route, shown, sink| {
                let mut routed = self.request_for(route, request);
                if !shown.is_empty() {
                    routed = resume_request(&routed, shown);
                }
                self.provider
                    .stream(route, &routed, cancel, sink)
                    .map(|text| TurnOutput {
                        text,
                        calls: Vec::new(),
                    })
            },
        );
        let outcome = match outcome {
            TurnOutcome::Completed { route_id, output } => Outcome::Completed {
                route_id,
                text: output.text,
            },
            TurnOutcome::Failed { error, partial } => Outcome::Failed { error, partial },
            TurnOutcome::Cancelled { partial } => Outcome::Cancelled { partial },
        };
        (outcome, attempts)
    }

    /// One tool-aware turn over the same route/cooldown/retry/cancel machinery as `run`.
    pub fn run_turn(
        &self,
        plan: &[Route],
        request: &ModelRequest,
        tools: &[ToolSpec],
        history: &[ToolExchange],
        cancel: &AtomicBool,
        emit: &mut dyn FnMut(&str),
    ) -> (TurnOutcome, Vec<Attempt>) {
        let has_tool_image = history.iter().any(|exchange| {
            exchange.result.contains(crate::tools::IMAGE_MARKER)
        });
        let visual_plan: Vec<Route> = if has_tool_image {
            plan.iter()
                .filter(|route| route.supports_vision && (route.is_google || route.vision_enabled))
                .cloned()
                .collect()
        } else {
            plan.to_vec()
        };
        if has_tool_image && visual_plan.is_empty() {
            return (
                TurnOutcome::Failed {
                    error: ProviderError::new(
                        "no_vision_route",
                        "No permitted provider route supports image input for this turn",
                        false,
                    ),
                    partial: String::new(),
                },
                Vec::new(),
            );
        }
        self.drive(
            &visual_plan,
            request.replay_policy,
            cancel,
            emit,
            &mut |route, shown, sink| {
                let mut routed = self.request_for(route, request);
                if !shown.is_empty() {
                    routed = resume_request(&routed, shown);
                }
                if !history.iter().any(|h| h.result.contains(crate::tools::IMAGE_MARKER)) {
                    return self.provider.stream_turn(route, &routed, tools, history, cancel, sink);
                }
                // A tool image never travels as base64 text. Any route explicitly marked
                // vision-capable receives it on the user message that started the turn.
                let mut pictures: Vec<String> = Vec::new();
                let text_only: Vec<ToolExchange> = history
                    .iter()
                    .map(|h| {
                        let (text, image) = crate::tools::split_image(&h.result);
                        let mut copy = h.clone();
                        if let Some((mime, data)) = image {
                            if route.supports_vision {
                                pictures.push(format!("data:{mime};base64,{data}"));
                                copy.result = format!("{text}[screenshot attached to the conversation as an image]");
                            } else {
                                copy.result = format!("{text}[screenshot not shown: this model route cannot see images]");
                            }
                        }
                        copy
                    })
                    .collect();
                if !pictures.is_empty() {
                    let keep = pictures.len().saturating_sub(2);
                    if let Some(user) = routed.messages.iter_mut().rev().find(|m| m.role == "user") {
                        user.images.extend(pictures.drain(keep..));
                    }
                }
                self.provider
                    .stream_turn(route, &routed, tools, &text_only, cancel, sink)
            },
        )
    }

    fn drive(
        &self,
        plan: &[Route],
        replay_policy: ReplayPolicy,
        cancel: &AtomicBool,
        emit: &mut dyn FnMut(&str),
        call: &mut dyn FnMut(
            &Route,
            &str,
            &mut dyn FnMut(&str),
        ) -> Result<TurnOutput, ProviderError>,
    ) -> (TurnOutcome, Vec<Attempt>) {
        let mut attempts = Vec::new();
        let mut partial = String::new();
        let mut last: Option<ProviderError> = None;
        let mut notified = false;
        for route in plan {
            if cancel.load(Ordering::SeqCst) {
                return (TurnOutcome::Cancelled { partial }, attempts);
            }
            if let Some(why) = self.gated(route) {
                attempts.push(Attempt {
                    route_id: route.id.clone(),
                    result: why.into(),
                });
                continue;
            }
            let mut tries = 0u32;
            loop {
                let started = self.clock.now();
                // Text already shown to the user by earlier attempts of this turn: the route
                // below continues it instead of starting a new reply.
                let shown = partial.clone();
                let mut sink = |chunk: &str| {
                    if !cancel.load(Ordering::SeqCst) {
                        partial.push_str(chunk);
                        emit(chunk);
                    }
                };
                let result = call(route, &shown, &mut sink);
                if cancel.load(Ordering::SeqCst) {
                    attempts.push(Attempt {
                        route_id: route.id.clone(),
                        result: "cancelled".into(),
                    });
                    return (TurnOutcome::Cancelled { partial }, attempts);
                }
                match result {
                    Ok(mut output) => {
                        let ms = self.clock.now().saturating_sub(started).as_secs_f64() * 1000.0;
                        self.state.record_success(&route.id, ms);
                        attempts.push(Attempt {
                            route_id: route.id.clone(),
                            result: "ok".into(),
                        });
                        if !shown.is_empty() {
                            // The route returned only the continuation; the turn's text is
                            // everything the user has seen.
                            output.text = format!("{shown}{}", output.text);
                        } else if output.text.is_empty() && output.calls.is_empty() {
                            output.text = partial;
                        }
                        return (
                            TurnOutcome::Completed {
                                route_id: route.id.clone(),
                                output,
                            },
                            attempts,
                        );
                    }
                    Err(err) => {
                        let resumable = !partial.is_empty()
                            && err.retryable
                            && is_stream_interruption(&err.kind);
                        let verdict = if resumable {
                            RetryDecision {
                                continue_with_alternative: true,
                                retry_same_target: false,
                                retryable: true,
                                reason: "resume_after_partial_output".into(),
                            }
                        } else {
                            decide_with_policy(&err, replay_policy, !partial.is_empty(), false)
                        };
                        attempts.push(Attempt {
                            route_id: route.id.clone(),
                            result: verdict.reason.clone(),
                        });
                        self.state
                            .record_failure(&route.id, &err.kind, !err.retryable);
                        if !verdict.continue_with_alternative {
                            return (
                                TurnOutcome::Failed {
                                    error: err,
                                    partial,
                                },
                                attempts,
                            );
                        }
                        // An exhausted quota answers the same way at once: retrying only spends
                        // another request and delays the next route.
                        if verdict.retry_same_target
                            && err.kind != "quota"
                            && tries < self.config.same_target_retries
                        {
                            tries += 1;
                            continue;
                        }
                        let now = self.clock.now();
                        if err.kind == "quota" {
                            self.state.set_quota_block(
                                Self::scope(route),
                                QuotaBlock {
                                    reason: err.kind.clone(),
                                    expires_at: Some(now + crate::quota::quota_block_duration(&err, self.config.quota_backoff, unix_now_secs())),
                                },
                            );
                        } else {
                            self.state.set_cooldown(
                                &route.id,
                                now + self.limits_for(&route.id).cooldown.unwrap_or(self.config.cooldown),
                            );
                        }
                        if !notified && partial.is_empty() {
                            if let Some(notice) = &self.recovery_notice {
                                notified = true;
                                notice(crate::failover::RECOVERY_NOTICE);
                            }
                        }
                        last = Some(err);
                        break;
                    }
                }
            }
        }
        let error = last
            .unwrap_or_else(|| ProviderError::new("no_route", "No usable provider route", false));
        (TurnOutcome::Failed { error, partial }, attempts)
    }
}
