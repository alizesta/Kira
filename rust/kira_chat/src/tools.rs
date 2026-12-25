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

/// A tool may attach one screenshot to its result. The image rides at the end of the result text
/// after this marker (`\u{1}` never appears in normal text) as `image/<kind>;<base64>`; it is
/// never clipped, never shown to observers, and only a permitted vision-capable route turns it into pixels.
pub const IMAGE_MARKER: &str = "\u{1}kira-image:";
/// Largest attached image (base64 characters) the loop will carry.
pub const MAX_IMAGE_B64_CHARS: usize = 8 * 1024 * 1024;

pub fn with_image(text: &str, mime: &str, b64: &str) -> String {
    format!("{text}{IMAGE_MARKER}{mime};{b64}")
}

/// Split a result into its text and optional `(mime, base64)` image. Malformed or oversized
/// attachments are dropped from the image half and never reach the model as text.
pub fn split_image(result: &str) -> (&str, Option<(&str, &str)>) {
    let Some(at) = result.find(IMAGE_MARKER) else {
        return (result, None);
    };
    let text = &result[..at];
    let tail = &result[at + IMAGE_MARKER.len()..];
    let image = tail.split_once(';').filter(|(mime, data)| {
        mime.starts_with("image/")
            && mime.len() <= 32
            && !data.is_empty()
            && data.len() <= MAX_IMAGE_B64_CHARS
            && data.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'+' | b'/' | b'='))
    });
    (text, image)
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
            max_rounds: 12,
            max_calls_per_round: 4,
            max_result_chars: 20_000,
        }
    }
}

/// Observer for UI progress; all methods default to no-ops.
pub trait ToolObserver {
    fn call_started(&mut self, _call: &ToolCall) {}
    fn call_finished(&mut self, _call: &ToolCall, _result: &ToolResult) {}
    /// Optional binary attachment channel, separate from the clipped, model-safe text result.
    /// The payload is the validated internal image marker plus MIME/base64 and must never be
    /// copied into ordinary progress text or telemetry.
    fn call_finished_with_attachment(
        &mut self,
        call: &ToolCall,
        result: &ToolResult,
        _attachment: Option<&str>,
    ) {
        self.call_finished(call, result);
    }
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
/// Without this a model tends to answer after the first action of a multi-part request.
const TASK_GUIDANCE: &str = "When the request holds several tasks or steps, first tell the user your \
short numbered plan in their language, then carry the steps out one at a time in the order they depend \
on. Read each tool result before the next step, and if a step fails, try another way or say so. Do not \
give the final answer until every step is done or reported as failed, then list what was actually done. \
To answer fast, \
call independent tools together in one turn. A successful click, key or typing only means the input was \
sent: look at the screen only when the next step depends on it or the outcome is doubtful.";

/// Actions whose success result only confirms that input was dispatched, not that it had an effect.
const INPUT_ACTIONS: &[&str] = &[
    "desktop_open_app", "desktop_open_and_type", "desktop_launch_discovered_app", "desktop_click",
    "desktop_mouse_click", "desktop_type", "desktop_type_text", "desktop_key", "desktop_key_combo",
    "desktop_drag", "desktop_mouse_drag",
];

fn is_observation(name: &str) -> bool {
    ["snapshot", "scan", "screen", "windows", "processes"].iter().any(|word| name.contains(word))
}

/// What the runtime itself knows about this turn's actions, added under the model's answer so a
/// failed or unchecked action can never read as done. Empty when everything is accounted for.
fn evidence_note(exchanges: &[ToolExchange], answer: &str) -> String {
    let mut failed: Vec<&str> = Vec::new();
    let mut unchecked: Vec<&str> = Vec::new();
    for (index, done) in exchanges.iter().enumerate() {
        let name = done.call.name.as_str();
        let later = &exchanges[index + 1..];
        let list = if done.is_error {
            // A later success of the same tool means the retry worked.
            let retried = later.iter().any(|next| next.call.name == name && !next.is_error);
            if retried || is_observation(name) { continue; }
            &mut failed
        } else {
            let checked = done.result.contains(AUTO_CHECK)
                || later.iter().any(|next| !next.is_error && is_observation(&next.call.name));
            if checked || !INPUT_ACTIONS.contains(&name) { continue; }
            &mut unchecked
        };
        if !list.contains(&name) {
            list.push(name);
        }
    }
    let persian = answer.chars().any(|c| ('\u{0600}'..='\u{06FF}').contains(&c));
    let mut note = String::new();
    if !failed.is_empty() {
        let label = if persian { "⚠️ انجام نشد" } else { "⚠️ Not done" };
        note.push_str(&format!("\n\n{label}: {}", failed.join(", ")));
    }
    if !unchecked.is_empty() {
        let label = if persian { "ℹ️ فرستاده شد ولی نتیجه‌اش بررسی نشد" } else { "ℹ️ Sent but not verified" };
        note.push_str(&format!("\n\n{label}: {}", unchecked.join(", ")));
    }
    note
}

const LAUNCH_ACTIONS: &[&str] = &["desktop_open_app", "desktop_launch_discovered_app"];
const WINDOW_LIST: &str = "desktop_windows";
const AUTO_CHECK: &str = "\n[Open windows right after the launch; a slow app may not show yet]\n";
/// Time a launched app gets to create its window before the list is read.
const LAUNCH_SETTLE: std::time::Duration = std::time::Duration::from_millis(1000);

/// Verify a launch without spending a model round on it: the runtime reads the window list itself
/// (a read-only tool that needs no approval) and returns it together with the launch result.
fn launch_check(tools: &dyn ToolPort, call: &ToolCall, limit: usize, cancel: &AtomicBool) -> Option<String> {
    if !LAUNCH_ACTIONS.contains(&call.name.as_str()) || !tools.specs().iter().any(|s| s.name == WINDOW_LIST) {
        return None;
    }
    std::thread::sleep(LAUNCH_SETTLE);
    if cancel.load(Ordering::SeqCst) {
        return None;
    }
    let check = ToolCall {
        id: format!("check-{}", call.name),
        name: WINDOW_LIST.to_owned(),
        arguments: serde_json::json!({}),
    };
    let seen = tools.execute(&check, cancel);
    (!seen.is_error).then(|| format!("{AUTO_CHECK}{}", clip(&seen.text, limit)))
}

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
    let mut request = request.clone();
    if !specs.is_empty() {
        request.system_prompt.push_str("\n\n");
        request.system_prompt.push_str(TASK_GUIDANCE);
    }
    let request = &request;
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
                    let mut text = if streamed.is_empty() {
                        output.text
                    } else {
                        streamed
                    };
                    let note = evidence_note(&exchanges, &text);
                    if !note.is_empty() {
                        emit(&note);
                        text.push_str(&note);
                    }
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
                    let mut attached: Option<String> = None;
                    let result = if !valid_call_id(&call.id) {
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
                        let (body, found) = split_image(&r.text);
                        let tail = found.map(|(mime, data)| format!("{IMAGE_MARKER}{mime};{data}"));
                        let body = clip(body, config.max_result_chars);
                        attached = tail;
                        r.text = body;
                        r
                    };
                    observer.call_finished_with_attachment(call, &result, attached.as_deref());
                    let seen = (!result.is_error)
                        .then(|| launch_check(tools, call, config.max_result_chars, cancel))
                        .flatten()
                        .unwrap_or_default();
                    let stored = match attached.take() {
                        Some(tail) => format!("{}{seen}{tail}", result.text),
                        None => format!("{}{seen}", result.text),
                    };
                    exchanges.push(ToolExchange {
                        call: call.clone(),
                        result: stored,
                        is_error: result.is_error,
                    });
                }
            }
        }
    }
}

/// A provider may append its own opaque token after `|` (Gemini's thought signature, often
/// hundreds of characters). Only the id itself is bounded; the token is capped generously.
pub(crate) fn valid_call_id(id: &str) -> bool {
    let (name, token) = id.split_once('|').unwrap_or((id, ""));
    !name.trim().is_empty() && name.chars().count() <= 256 && token.len() <= 32 * 1024
}

#[cfg(test)]
mod call_id_tests {
    #[test]
    fn a_long_provider_token_does_not_reject_the_call() {
        assert!(super::valid_call_id(&format!("call-1|{}", "A".repeat(2000))));
        assert!(!super::valid_call_id(&"a".repeat(300)));
        assert!(!super::valid_call_id(" |sig"));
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

    #[test]
    fn split_image_accepts_only_wellformed_image_attachments() {
        let ok = with_image("seen", "image/png", "QUJD");
        assert_eq!(split_image(&ok), ("seen", Some(("image/png", "QUJD"))));
        assert_eq!(split_image("plain"), ("plain", None));
        for bad in [
            with_image("t", "text/html", "QUJD"),
            with_image("t", "image/png", "not base64!"),
            with_image("t", "image/png", ""),
        ] {
            assert!(split_image(&bad).1.is_none(), "{bad:?}");
        }
        let huge = "A".repeat(MAX_IMAGE_B64_CHARS + 1);
        assert!(split_image(&with_image("t", "image/png", &huge)).1.is_none());
    }

    struct ShotTool;
    impl ToolPort for ShotTool {
        fn specs(&self) -> Vec<ToolSpec> {
            vec![ToolSpec {
                name: "side_effect".into(),
                description: "shot".into(),
                schema: json!({"type": "object"}),
            }]
        }
        fn execute(&self, _call: &ToolCall, _cancel: &AtomicBool) -> ToolResult {
            let long = "x".repeat(30_000);
            ToolResult { text: with_image(&long, "image/png", "QUJD"), is_error: false }
        }
    }

    struct Watcher {
        text: Vec<String>,
        attachments: Vec<Option<String>>,
    }
    impl ToolObserver for Watcher {
        fn call_finished(&mut self, _call: &ToolCall, result: &ToolResult) {
            self.text.push(result.text.clone());
        }

        fn call_finished_with_attachment(
            &mut self,
            _call: &ToolCall,
            result: &ToolResult,
            attachment: Option<&str>,
        ) {
            self.text.push(result.text.clone());
            self.attachments.push(attachment.map(str::to_owned));
        }
    }

    struct Recorder {
        turns: Mutex<VecDeque<TurnOutput>>,
        seen: Mutex<Vec<String>>,
        images: Mutex<Vec<String>>,
    }
    impl ModelProvider for Recorder {
        fn stream(
            &self,
            _r: &Route,
            _q: &ModelRequest,
            _c: &AtomicBool,
            _e: &mut dyn FnMut(&str),
        ) -> Result<String, ProviderError> {
            Ok(String::new())
        }
        fn stream_turn(
            &self,
            _r: &Route,
            q: &ModelRequest,
            _t: &[ToolSpec],
            history: &[ToolExchange],
            _c: &AtomicBool,
            _e: &mut dyn FnMut(&str),
        ) -> Result<TurnOutput, ProviderError> {
            if let Some(user) = q.messages.iter().rev().find(|m| m.role == "user") {
                self.images.lock().unwrap().extend(user.images.clone());
            }
            self.seen.lock().unwrap().extend(history.iter().map(|h| h.result.clone()));
            self.turns.lock().unwrap().pop_front().ok_or_else(|| ProviderError::new("x", "empty", false))
        }
    }

    fn run_shot(supports_vision: bool) -> (
        Outcome,
        Vec<ToolExchange>,
        Vec<String>,
        Vec<String>,
        Vec<String>,
        Vec<Option<String>>,
    ) {
        let provider = Arc::new(Recorder {
            turns: Mutex::new(VecDeque::from([
                TurnOutput { text: String::new(), calls: vec![call("shot-1")] },
                TurnOutput { text: "ok".into(), calls: Vec::new() },
            ])),
            seen: Mutex::new(Vec::new()),
            images: Mutex::new(Vec::new()),
        });
        let gateway = ModelGateway::new(
            provider.clone(),
            Arc::new(ProviderRuntimeState::new()),
            Arc::new(SystemMonotonic::default()),
            GatewayConfig::default(),
        );
        let request = ModelRequest {
            minimal_thinking: false,
            system_prompt: String::new(),
            messages: vec![crate::context::Message::new("user", "look at my screen")],
            replay_policy: crate::retry::ReplayPolicy::Never,
            timeout: Duration::from_secs(10),
        };
        let mut plan = vec![route()];
        if supports_vision {
            // The chat's ordinary route can be text-only. Image-bearing tool turns must
            // be retried only through an already-planned, explicitly enabled vision route.
            let mut vision_route = route();
            vision_route.id = "vision-capable".into();
            vision_route.supports_vision = true;
            vision_route.vision_enabled = true;
            plan.push(vision_route);
        }
        let mut watcher = Watcher { text: Vec::new(), attachments: Vec::new() };
        let mut emit = |_: &str| {};
        let (outcome, exchanges) = run_tool_loop(
            &gateway,
            &plan,
            &request,
            &ShotTool,
            &LoopConfig::default(),
            &AtomicBool::new(false),
            &mut watcher,
            &mut emit,
        );
        let seen = provider.seen.lock().unwrap().clone();
        let images = provider.images.lock().unwrap().clone();
        (outcome, exchanges, watcher.text, seen, images, watcher.attachments)
    }

    #[test]
    fn vision_capable_routes_receive_tool_images_and_keep_observer_attachment_separate() {
        let (outcome, exchanges, observed, seen, images, attachments) = run_shot(true);
        assert!(matches!(outcome, Outcome::Completed { .. }));
        let (text, image) = split_image(&exchanges[0].result);
        assert!(text.ends_with("[truncated]"), "text is clipped, the image is not");
        assert_eq!(image, Some(("image/png", "QUJD")));
        assert!(observed.iter().all(|text| !text.contains(IMAGE_MARKER) && !text.contains("QUJD")), "ordinary observer text never contains pixels");
        assert_eq!(
            attachments,
            [Some(with_image("", "image/png", "QUJD"))],
            "the observer gets the validated image only through the separate attachment channel"
        );
        assert!(seen.iter().all(|r| !r.contains(IMAGE_MARKER) && !r.contains("QUJD")), "pixels never travel as text");
        assert_eq!(images, ["data:image/png;base64,QUJD"], "the vision fallback gets the image on the user message");
    }

    #[test]
    fn non_vision_routes_fail_closed_and_keep_the_separate_owner_attachment() {
        let (outcome, _, _, seen, images, attachments) = run_shot(false);
        assert!(matches!(outcome, Outcome::Failed { error, .. } if error.kind == "no_vision_route"));
        assert!(seen.is_empty(), "no tool result ever reaches a text-only route");
        assert!(images.is_empty());
        assert_eq!(attachments, [Some(with_image("", "image/png", "QUJD"))]);
    }
}

#[cfg(test)]
mod evidence_tests {
    use super::*;

    fn exchange(name: &str, is_error: bool) -> ToolExchange {
        ToolExchange {
            call: ToolCall { id: name.into(), name: name.into(), arguments: Default::default() },
            result: String::new(),
            is_error,
        }
    }

    #[test]
    fn a_launch_is_checked_by_the_runtime() {
        struct Port;
        impl ToolPort for Port {
            fn specs(&self) -> Vec<ToolSpec> {
                vec![ToolSpec { name: WINDOW_LIST.into(), description: String::new(), schema: Default::default() }]
            }
            fn execute(&self, _: &ToolCall, _: &AtomicBool) -> ToolResult {
                ToolResult { text: "Notepad".into(), is_error: false }
            }
        }
        let mut done = exchange("desktop_open_app", false);
        done.result = launch_check(&Port, &done.call, 100, &AtomicBool::new(false)).expect("checked");
        assert!(done.result.ends_with("Notepad"));
        assert!(launch_check(&Port, &exchange("desktop_click", false).call, 100, &AtomicBool::new(false)).is_none());
        assert!(evidence_note(&[done], "done").is_empty());
    }

    #[test]
    fn reports_failed_and_unchecked_actions_only() {
        let note = |list: &[(&str, bool)]| {
            let all: Vec<_> = list.iter().map(|(n, e)| exchange(n, *e)).collect();
            evidence_note(&all, "done")
        };
        assert!(note(&[("desktop_open_app", true)]).contains("Not done: desktop_open_app"));
        assert!(note(&[("desktop_click", false)]).contains("not verified: desktop_click"));
        assert!(note(&[("desktop_click", false), ("desktop_snapshot", false)]).is_empty());
        assert!(note(&[("desktop_click", true), ("desktop_click", false), ("desktop_scan", false)]).is_empty());
        assert!(note(&[("web_search", false)]).is_empty());
        assert!(evidence_note(&[exchange("desktop_type", true)], "شد").contains("انجام نشد"));
    }
}
