use aone_chat::gateway::*;
use aone_chat::retry::ProviderError;
use aone_chat::route::{Kind, Route};
use aone_chat::state::ProviderRuntimeState;
use aone_core::kernel::ManualClock;
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};
use std::time::Duration;

struct Recorder {
    timeouts: Mutex<Vec<Duration>>,
    fail: bool,
}

impl ModelProvider for Recorder {
    fn stream(
        &self,
        _route: &Route,
        request: &ModelRequest,
        _cancel: &AtomicBool,
        _emit: &mut dyn FnMut(&str),
    ) -> Result<String, ProviderError> {
        self.timeouts.lock().unwrap().push(request.timeout);
        if self.fail {
            Err(ProviderError::new("server_error", "boom", true))
        } else {
            Ok("ok".into())
        }
    }
}

fn route(id: &str) -> Route {
    Route {
            minimal_thinking: false,
        id: id.into(),
        provider: "p".into(),
        model: id.into(),
        kind: Kind::Cloud,
        is_google: false,
        supports_vision: false,
        vision_enabled: false,
    }
}

fn request() -> ModelRequest {
    ModelRequest {
            minimal_thinking: false,
        system_prompt: "s".into(),
        messages: vec![],
        replay_policy: aone_chat::retry::ReplayPolicy::Never,
        timeout: Duration::from_secs(120),
    }
}

fn limits_for_custom(id: &str) -> RouteLimits {
    if id == "custom" {
        RouteLimits {
            timeout: Some(Duration::from_secs(7)),
            cooldown: Some(Duration::from_secs(900)),
        }
    } else {
        RouteLimits::default()
    }
}

#[test]
fn route_timeout_overrides_the_request_timeout_only_for_that_route() {
    let provider = Arc::new(Recorder { timeouts: Mutex::new(vec![]), fail: false });
    let gateway = ModelGateway::new(
        provider.clone(),
        Arc::new(ProviderRuntimeState::new()),
        Arc::new(ManualClock::new(0)),
        GatewayConfig::default(),
    )
    .with_route_limits(Arc::new(limits_for_custom));
    let cancel = AtomicBool::new(false);
    gateway.run(&[route("custom")], &request(), &cancel, &mut |_| {});
    gateway.run(&[route("builtin")], &request(), &cancel, &mut |_| {});
    assert_eq!(
        provider.timeouts.lock().unwrap().as_slice(),
        [Duration::from_secs(7), Duration::from_secs(120)]
    );
}

#[test]
fn route_cooldown_overrides_the_gateway_default_after_a_failure() {
    let provider = Arc::new(Recorder { timeouts: Mutex::new(vec![]), fail: true });
    let state = Arc::new(ProviderRuntimeState::new());
    let clock = Arc::new(ManualClock::new(0));
    let gateway = ModelGateway::new(
        provider,
        state.clone(),
        clock.clone(),
        GatewayConfig::default(),
    )
    .with_route_limits(Arc::new(limits_for_custom));
    let cancel = AtomicBool::new(false);
    gateway.run(&[route("custom"), route("builtin")], &request(), &cancel, &mut |_| {});
    let custom = state.cooldown_remaining("custom", &*clock);
    let builtin = state.cooldown_remaining("builtin", &*clock);
    assert!(custom > Duration::from_secs(800), "custom cooldown was {custom:?}");
    assert!(builtin <= Duration::from_secs(30), "default cooldown was {builtin:?}");
}
