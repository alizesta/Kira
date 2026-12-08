//! Cancellation is the shared flag of a kira_app `CancelToken` (`token.flag()`).
//! The single provider execution path: policy-ordered routes, cooldown/quota gates, bounded
//! same-target retry, alternate-route failover, cancellation and late-chunk suppression.
//! Provider drivers are adapters behind `ModelProvider`; they own no route manager.
use crate::context::Message;
use crate::retry::{decide, ProviderError};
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
    pub repeatable: bool,
    pub timeout: Duration,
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
}

#[derive(Clone, Debug)]
pub struct GatewayConfig {
    pub cooldown: Duration,
    pub quota_backoff: Duration,
    pub same_target_retries: u32,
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

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Attempt {
    pub route_id: String,
    pub result: String,
}

pub struct ModelGateway {
    provider: Arc<dyn ModelProvider>,
    state: Arc<ProviderRuntimeState>,
    clock: Arc<dyn MonotonicClock>,
    config: GatewayConfig,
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
        }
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
        let mut attempts = Vec::new();
        let mut partial = String::new();
        let mut last: Option<ProviderError> = None;
        for route in plan {
            if cancel.load(Ordering::SeqCst) {
                return (Outcome::Cancelled { partial }, attempts);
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
                let mut sink = |chunk: &str| {
                    if !cancel.load(Ordering::SeqCst) {
                        partial.push_str(chunk);
                        emit(chunk);
                    }
                };
                let result = self.provider.stream(route, request, cancel, &mut sink);
                if cancel.load(Ordering::SeqCst) {
                    attempts.push(Attempt {
                        route_id: route.id.clone(),
                        result: "cancelled".into(),
                    });
                    return (Outcome::Cancelled { partial }, attempts);
                }
                match result {
                    Ok(text) => {
                        let ms = self.clock.now().saturating_sub(started).as_secs_f64() * 1000.0;
                        self.state.record_success(&route.id, ms);
                        attempts.push(Attempt {
                            route_id: route.id.clone(),
                            result: "ok".into(),
                        });
                        let text = if text.is_empty() { partial } else { text };
                        return (
                            Outcome::Completed {
                                route_id: route.id.clone(),
                                text,
                            },
                            attempts,
                        );
                    }
                    Err(err) => {
                        let verdict = decide(&err, request.repeatable, !partial.is_empty(), false);
                        attempts.push(Attempt {
                            route_id: route.id.clone(),
                            result: verdict.reason.clone(),
                        });
                        self.state
                            .record_failure(&route.id, &err.kind, !err.retryable);
                        if !verdict.continue_with_alternative {
                            return (
                                Outcome::Failed {
                                    error: err,
                                    partial,
                                },
                                attempts,
                            );
                        }
                        if verdict.retry_same_target && tries < self.config.same_target_retries {
                            tries += 1;
                            continue;
                        }
                        let now = self.clock.now();
                        if err.kind == "quota" {
                            self.state.set_quota_block(
                                Self::scope(route),
                                QuotaBlock {
                                    reason: err.kind.clone(),
                                    expires_at: Some(now + self.config.quota_backoff),
                                },
                            );
                        } else {
                            self.state
                                .set_cooldown(&route.id, now + self.config.cooldown);
                        }
                        last = Some(err);
                        break;
                    }
                }
            }
        }
        let error = last
            .unwrap_or_else(|| ProviderError::new("no_route", "No usable provider route", false));
        (Outcome::Failed { error, partial }, attempts)
    }
}
