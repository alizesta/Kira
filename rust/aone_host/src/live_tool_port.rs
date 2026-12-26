//! Live voice tools (OPT-081): lets the Gemini Live model call the AOne desktop tools through
//! the same `ToolFactory`/`ToolPort`, Capability Authorizer and owner-approval path chat uses.
//! `desktop_*` and `aone_remember` are declared directly. AOne's other chat tools (logs, source,
//! MCP) stay out of the session until needed: the model looks them up and runs them through two
//! small gateway tools, with the same approval path.
use crate::chat::{ApprovalBoard, HostEvent};
use crate::chat_tools::{Approver, ToolContext, ToolFactory};
use crate::voice_live::LiveToolExecutor;
use aone_app::events::EventHub;
use aone_chat::gateway::{ToolCall, ToolSpec};
use aone_chat::tools::split_image;
use aone_ipc::envelope::Scope;
use serde_json::{json, Map, Value};
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

const TOOL_PREFIX: &str = "desktop_";
/// Voice must be able to save lasting facts, as chat does.
const MEMORY_TOOL: &str = "aone_remember";
const FIND_TOOL: &str = "aone_find_tool";
const USE_TOOL: &str = "aone_use_tool";
/// Logs and service replies can be huge; a voice turn only needs the head.
const MAX_EXTRA_OUTPUT_CHARS: usize = 12_000;
const AONE: &str = "kira";
const APPROVAL_WAIT: Duration = Duration::from_secs(120);
const MAX_GUIDANCE_CHARS: usize = 4_000;
static RUN_SEQ: AtomicU64 = AtomicU64::new(1);

/// Finds visible text on screen and returns its island marker; the image never leaves the PC.
pub type TextFinder = Arc<dyn Fn(&str) -> Result<String, String> + Send + Sync>;

/// Saves one spoken turn: `(role, text)`.
pub type TurnRecorder = Arc<dyn Fn(&str, &str) + Send + Sync>;

const LIVE_GUIDANCE: &str = "You can control the owner's computer with the desktop_* tools while you watch the screen through live video. Look at the video and call desktop_screen or desktop_scan before any click, drag, mouse move or scroll (they are refused without a fresh look, and again after you change focus or windows), then act with one tool call, then check the next frames to confirm the effect before claiming success. If an action is refused or the screen did not change, say so plainly and do not repeat it blindly. Do the actions yourself, including games; call desktop_task only when you cannot hit the target yourself, because it is slower and has a small quota. When you tell the owner where something is, or point something out on the screen, call desktop_mark_screen so they see the spot while you speak; for a button, field or link pass its name as `target` and the exact position is found for you. The owner may speak Persian about an English screen (\"ستینگ\" means Settings): every name you pass to a tool (target, element name) must be written exactly as it appears on screen, never transliterated or translated into the owner's language. Read the whole screen before acting: a number in a request is the amount wanted, so use one button that does it at once (for example a x10 button) when there is one. When the owner tells you something lasting about themselves or asks you to remember it, call aone_remember; never say you will remember it unless that call succeeded, and never store passwords, keys or account numbers. You have more tools than are declared: your own logs and health, your own source (read-only) and the services the owner connected. When a request needs one of them, call aone_find_tool, then aone_use_tool, without asking the owner to switch to chat.";

/// Keys Gemini accepts in a function parameter schema.
const SCHEMA_KEYS: &[&str] = &[
    "type", "properties", "required", "description", "enum", "items", "format", "nullable",
    "minimum", "maximum", "minItems", "maxItems",
];

fn clean_schema(schema: &Value) -> Value {
    match schema {
        Value::Object(map) => {
            let mut out = Map::new();
            for (key, value) in map {
                if !SCHEMA_KEYS.contains(&key.as_str()) {
                    continue;
                }
                out.insert(
                    key.clone(),
                    match key.as_str() {
                        "properties" => Value::Object(
                            value.as_object().into_iter().flatten()
                                .map(|(name, prop)| (name.clone(), clean_schema(prop)))
                                .collect(),
                        ),
                        "items" => clean_schema(value),
                        _ => value.clone(),
                    },
                );
            }
            Value::Object(out)
        }
        other => other.clone(),
    }
}

/// One Gemini function declaration; zero-argument tools omit `parameters`.
pub fn live_declaration(spec: &ToolSpec) -> Value {
    let mut declaration = json!({"name": spec.name, "description": spec.description});
    let schema = clean_schema(&spec.schema);
    let has_properties = schema.get("properties").and_then(Value::as_object).is_some_and(|p| !p.is_empty());
    if has_properties {
        declaration["parameters"] = schema;
    }
    declaration
}

/// Find a control by name in a `desktop_scan` result (`role|name|cx,cy|WxH`, front window
/// first): an exact name wins over a partial one. Returns the island marker, or names to pick from.
fn find_in_scan(scan: &str, target: &str) -> Result<String, Vec<String>> {
    let target = target.trim().to_lowercase();
    let rows: Vec<(&str, String)> = scan
        .lines()
        .filter_map(|line| {
            let mut parts = line.rsplitn(3, '|');
            let (size, centre, head) = (parts.next()?, parts.next()?, parts.next()?);
            let name = head.split_once('|')?.1.trim();
            let (x, y) = centre.split_once(',')?;
            let (w, h) = size.split_once('x')?;
            let number = |s: &str| s.trim().parse::<i64>().ok();
            let marker = format!("[[px:{},{},{},{}]]", number(x)?, number(y)?, number(w)?, number(h)?);
            (!name.is_empty()).then_some((name, marker))
        })
        .collect();
    rows.iter()
        .find(|(name, _)| name.to_lowercase() == target)
        .or_else(|| rows.iter().find(|(name, _)| !target.is_empty() && name.to_lowercase().contains(&target)))
        .map(|(_, marker)| marker.clone())
        .ok_or_else(|| rows.iter().take(30).map(|(name, _)| (*name).to_owned()).collect())
}

fn allowed(name: &str) -> bool {
    name.starts_with(TOOL_PREFIX) || name == MEMORY_TOOL
}

/// Approver for Live tool calls. The owner answers the scoped `chat.tool_approval` event
/// through `chat.approve_tool`; without an active AOne session, the action is refused.
pub fn live_approver(
    hub: Arc<EventHub<HostEvent>>,
    board: Arc<ApprovalBoard>,
    aone_session: Arc<dyn Fn() -> Option<String> + Send + Sync>,
) -> Approver {
    Arc::new(move |summary: &str| {
        let Some(session) = aone_session() else {
            return false;
        };
        let run_id = format!("live-{}", RUN_SEQ.fetch_add(1, Ordering::Relaxed));
        let rx = board.open(&run_id, &session);
        hub.publish(HostEvent {
            event_type: "chat.tool_approval",
            scope: Scope { character_id: Some(AONE.into()), session_id: Some(session.clone()) },
            payload: json!({"run_id": run_id, "kind": "approval", "text": summary}),
        });
        let start = Instant::now();
        let answer = loop {
            if start.elapsed() >= APPROVAL_WAIT {
                break false;
            }
            match rx.recv_timeout(Duration::from_millis(200)) {
                Ok(value) => break value,
                Err(std::sync::mpsc::RecvTimeoutError::Timeout) => continue,
                Err(_) => break false,
            }
        };
        board.close(&run_id);
        answer
    })
}

pub struct PortLiveExecutor {
    factory: Arc<dyn ToolFactory>,
    approve: Approver,
    active_character: Arc<dyn Fn() -> Option<String> + Send + Sync>,
    cancels: Mutex<HashMap<String, Arc<AtomicBool>>>,
    frames_active: Option<Arc<dyn Fn() -> bool + Send + Sync>>,
    observed_at: Mutex<Option<Instant>>,
    /// Focused window at the last look; a coordinate action is refused once it differs.
    observed_focus: Mutex<Option<String>>,
    find_text: Option<TextFinder>,
    record: Option<TurnRecorder>,
}

/// A coordinate action must follow an observation at most this old.
const OBSERVATION_TTL: Duration = Duration::from_secs(20);

fn gateway_declarations() -> [Value; 2] {
    [
        json!({"name": FIND_TOOL, "description": "Find extra tools that are not declared: logs, diagnostics, own source, connected services. Returns names and parameters.",
            "parameters": {"type": "object", "properties": {"query": {"type": "string", "description": "English keywords; omit to list everything."}}}}),
        json!({"name": USE_TOOL, "description": "Run a tool returned by aone_find_tool.",
            "parameters": {"type": "object", "properties": {
                "name": {"type": "string"},
                "arguments_json": {"type": "string", "description": "The tool arguments as a JSON object."}}, "required": ["name"]}}),
    ]
}

/// Tools matching any query word; with no match, every tool, so nothing is hidden by wording.
fn find_extra(specs: &[ToolSpec], query: &str) -> Value {
    let words: Vec<String> = query.to_lowercase().split_whitespace().map(str::to_owned).collect();
    let extra: Vec<&ToolSpec> = specs.iter().filter(|spec| !allowed(&spec.name)).collect();
    let mut found: Vec<&ToolSpec> = extra
        .iter()
        .copied()
        .filter(|spec| {
            let text = format!("{} {}", spec.name, spec.description).to_lowercase();
            words.iter().any(|word| text.contains(word.as_str()))
        })
        .collect();
    if found.is_empty() {
        found = extra;
    }
    let tools: Vec<Value> = found
        .iter()
        .map(|spec| {
            let short: String = spec.description.chars().take(300).collect();
            json!({"name": spec.name, "description": short, "parameters": clean_schema(&spec.schema)})
        })
        .collect();
    json!({"tools": tools})
}

fn is_observation(name: &str) -> bool {
    matches!(name, "desktop_screen" | "desktop_scan" | "desktop_snapshot")
}

/// Tools that can change focus, windows or layout, so earlier observations no longer hold.
fn invalidates_observation(name: &str) -> bool {
    matches!(
        name,
        "desktop_open_app" | "desktop_activate_window" | "desktop_close_window"
            | "desktop_close_process" | "desktop_key" | "desktop_key_combo"
    )
}

/// The `focus=hwnd:pid` field of a `desktop_screen` result.
fn focus_of(text: &str) -> Option<String> {
    text.split_whitespace().find_map(|part| part.strip_prefix("focus=")).map(str::to_owned)
}

/// Tools that act on screen coordinates: they must not run blind.
fn needs_frames(name: &str) -> bool {
    matches!(
        name,
        "desktop_click" | "desktop_mouse_click" | "desktop_drag" | "desktop_mouse_drag"
            | "desktop_mouse_path" | "desktop_mouse_move" | "desktop_scroll"
    )
}

impl PortLiveExecutor {
    /// Coordinate actions are refused while the owner-consented screen stream is off.
    pub fn with_frames_active(mut self, active: Arc<dyn Fn() -> bool + Send + Sync>) -> Self {
        self.frames_active = Some(active);
        self
    }

    pub fn new(
        factory: Arc<dyn ToolFactory>,
        approve: Approver,
        active_character: Arc<dyn Fn() -> Option<String> + Send + Sync>,
    ) -> Self {
        Self { factory, approve, active_character, cancels: Mutex::new(HashMap::new()), frames_active: None, observed_at: Mutex::new(None), observed_focus: Mutex::new(None), find_text: None, record: None }
    }

    pub fn with_recorder(mut self, recorder: TurnRecorder) -> Self {
        self.record = Some(recorder);
        self
    }

    pub fn with_text_finder(mut self, finder: TextFinder) -> Self {
        self.find_text = Some(finder);
        self
    }

    fn aone_is_active(&self) -> bool {
        (self.active_character)().is_some_and(|id| id == AONE)
    }

    /// `hwnd:pid` of the focused window, read through the read-only `desktop_screen` tool.
    fn focus_now(&self) -> Option<String> {
        let run_id = format!("live-focus-{}", RUN_SEQ.fetch_add(1, Ordering::Relaxed));
        let cancel = Arc::new(AtomicBool::new(false));
        let port = self.factory.open(self.context(&run_id, Arc::clone(&cancel)), Arc::clone(&self.approve))?;
        if !port.specs().iter().any(|spec| spec.name == "desktop_screen") {
            return None;
        }
        let call = ToolCall { id: run_id, name: "desktop_screen".to_owned(), arguments: json!({}) };
        let result = port.execute(&call, &cancel);
        if result.is_error {
            return None;
        }
        focus_of(&result.text)
    }

    /// Mark a control by its name: the position comes from Windows, not from the model.
    fn mark_by_name(&self, target: &str, label: &str) -> Value {
        let run_id = format!("live-mark-{}", RUN_SEQ.fetch_add(1, Ordering::Relaxed));
        let cancel = Arc::new(AtomicBool::new(false));
        let Some(port) = self.factory.open(self.context(&run_id, Arc::clone(&cancel)), Arc::clone(&self.approve)) else {
            return json!({"error": "this tool is not available in live voice"});
        };
        let call = ToolCall { id: run_id, name: "desktop_scan".to_owned(), arguments: json!({}) };
        let scan = port.execute(&call, &cancel);
        if scan.is_error {
            return json!({"error": scan.text});
        }
        match find_in_scan(&scan.text, target) {
            Ok(mark) => json!({"output": "Marked on the screen.", "mark": mark, "label": label}),
            // Not a control: it may still be text on screen (a game, a picture, a custom app).
            Err(names) => match self.find_text.as_ref().map(|find| find(target)) {
                Some(Ok(mark)) => json!({"output": "Marked on the screen.", "mark": mark, "label": label}),
                _ => json!({"error": "no control with that name; use one of these names, or give coordinates for something that is not a control", "names": names}),
            },
        }
    }

    fn context(&self, run_id: &str, cancel: Arc<AtomicBool>) -> ToolContext {
        ToolContext::new(AONE.into(), "live".into(), run_id.into(), String::new(), cancel)
    }
}

impl LiveToolExecutor for PortLiveExecutor {
    fn declarations(&self) -> Vec<Value> {
        if !self.aone_is_active() {
            return Vec::new();
        }
        let ctx = self.context("live-declare", Arc::new(AtomicBool::new(false)));
        let Some(port) = self.factory.open(ctx, Arc::clone(&self.approve)) else {
            return Vec::new();
        };
        let specs = port.specs();
        let mut declared: Vec<Value> = specs.iter().filter(|spec| allowed(&spec.name)).map(live_declaration).collect();
        if specs.iter().any(|spec| !allowed(&spec.name)) {
            declared.extend(gateway_declarations());
        }
        declared
    }

    fn guidance(&self) -> Option<String> {
        if !self.aone_is_active() {
            return None;
        }
        let ctx = self.context("live-guidance", Arc::new(AtomicBool::new(false)));
        let mut text = LIVE_GUIDANCE.to_owned();
        text.push_str("\n\n");
        text.push_str(crate::desktop::DESKTOP_TOOL_ORDER);
        // Pushed before the factory guidance, which is truncated, so it always reaches Live.
        text.push_str("\n\n");
        text.push_str(crate::capability_guidance::LIVE);
        if let Some(extra) = self.factory.system_guidance(&ctx) {
            text.push_str("\n\n");
            text.extend(extra.chars().take(MAX_GUIDANCE_CHARS));
        }
        Some(text)
    }

    fn call(&self, id: &str, name: &str, args: &Value) -> Value {
        if !self.aone_is_active() {
            return json!({"error": "this tool is not available in live voice"});
        }
        if name == FIND_TOOL {
            let ctx = self.context("live-find", Arc::new(AtomicBool::new(false)));
            return match self.factory.open(ctx, Arc::clone(&self.approve)) {
                Some(port) => find_extra(&port.specs(), args["query"].as_str().unwrap_or("")),
                None => json!({"error": "no extra tools are available"}),
            };
        }
        if name == USE_TOOL {
            // Desktop tools are refused here so they cannot skip the fresh-look checks.
            let Some(real) = args["name"].as_str().filter(|n| !allowed(n) && *n != FIND_TOOL && *n != USE_TOOL) else {
                return json!({"error": "name must be a tool returned by aone_find_tool"});
            };
            let text = args["arguments_json"].as_str().map(str::trim).filter(|t| !t.is_empty()).unwrap_or("{}");
            let Ok(parsed @ Value::Object(_)) = serde_json::from_str::<Value>(text) else {
                return json!({"error": "arguments_json must be a JSON object"});
            };
            let mut reply = self.run(id, real, &parsed);
            for key in ["output", "error"] {
                if let Some(long) = reply[key].as_str().filter(|t| t.chars().count() > MAX_EXTRA_OUTPUT_CHARS) {
                    let head: String = long.chars().take(MAX_EXTRA_OUTPUT_CHARS).collect();
                    reply[key] = Value::String(head + "\n(truncated)");
                }
            }
            return reply;
        }
        if !allowed(name) {
            return json!({"error": "call this tool through aone_use_tool"});
        }
        self.run(id, name, args)
    }

    fn record_turn(&self, role: &str, text: &str) {
        let text = text.trim();
        if let Some(record) = &self.record {
            if !text.is_empty() && matches!(role, "user" | "assistant") && self.aone_is_active() {
                record(role, text);
            }
        }
    }

    fn cancel(&self, ids: &[String]) {
        let cancels = self.cancels.lock().unwrap_or_else(|p| p.into_inner());
        for id in ids {
            if let Some(flag) = cancels.get(id) {
                flag.store(true, Ordering::Release);
            }
        }
    }
}

impl PortLiveExecutor {
    fn run(&self, id: &str, name: &str, args: &Value) -> Value {
        if name == "desktop_mark_screen" {
            if let Some(target) = args["target"].as_str().filter(|t| !t.trim().is_empty()) {
                return self.mark_by_name(target, args["label"].as_str().unwrap_or(target));
            }
        }
        if needs_frames(name) && self.frames_active.as_ref().is_some_and(|active| !active()) {
            return json!({"error": "screen sharing is off, so I cannot see the screen; ask the owner to turn on live screen sharing, then try again"});
        }
        if needs_frames(name) {
            let fresh = self
                .observed_at
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .is_some_and(|at| at.elapsed() <= OBSERVATION_TTL);
            if !fresh {
                return json!({"error": "no fresh look at the screen: call desktop_screen or desktop_scan first, pick the target from what it shows, then act"});
            }
            let seen = self.observed_focus.lock().unwrap_or_else(|p| p.into_inner()).clone();
            if seen.is_some() && self.focus_now() != seen {
                return json!({"error": "the focused window changed since you last looked: call desktop_screen or desktop_scan again, then act"});
            }
        }
        let cancel = Arc::new(AtomicBool::new(false));
        self.cancels.lock().unwrap_or_else(|p| p.into_inner()).insert(id.to_owned(), Arc::clone(&cancel));
        let run_id = format!("live-call-{id}");
        let result = match self.factory.open(self.context(&run_id, Arc::clone(&cancel)), Arc::clone(&self.approve)) {
            Some(port) if port.specs().iter().any(|spec| spec.name == name) => {
                let call = ToolCall { id: id.to_owned(), name: name.to_owned(), arguments: args.clone() };
                // Timed per tool, so slow voice actions show in aone_telemetry_logs.
                let timed: Result<_, ()> = aone_app::telemetry_runtime::measure_result("live_tool", name, None, Vec::new(), || {
                    let result = port.execute(&call, &cancel);
                    Ok(result)
                });
                timed.ok()
            }
            _ => None,
        };
        self.cancels.lock().unwrap_or_else(|p| p.into_inner()).remove(id);
        match result {
            None => json!({"error": "this tool is not available in live voice"}),
            Some(result) => {
                if is_observation(name) && !result.is_error {
                    let focus = if name == "desktop_screen" { focus_of(&result.text) } else { self.focus_now() };
                    *self.observed_focus.lock().unwrap_or_else(|p| p.into_inner()) = focus;
                }
                {
                    // Any attempt at a focus-changing tool drops the observation, even a failed one.
                    let mut seen = self.observed_at.lock().unwrap_or_else(|p| p.into_inner());
                    if is_observation(name) && !result.is_error {
                        *seen = Some(Instant::now());
                    } else if invalidates_observation(name) {
                        *seen = None;
                    }
                }
                let (text, image) = split_image(&result.text);
                let mut text = text.to_owned();
                if image.is_some() {
                    text.push_str("\n(screenshot not attached here; use the live video to see the screen)");
                }
                if !result.is_error && needs_frames(name) {
                    text.push_str("\n(check the next video frames to confirm the effect before saying it worked)");
                }
                if result.is_error {
                    json!({"error": text})
                } else {
                    json!({"output": text})
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::chat_tools::ToolFactory;
    use aone_chat::tools::{with_image, ToolPort, ToolResult};

    struct FakePort {
        seen: Arc<Mutex<Vec<String>>>,
    }

    impl ToolPort for FakePort {
        fn specs(&self) -> Vec<ToolSpec> {
            vec![
                ToolSpec {
                    name: "desktop_click".into(),
                    description: "click".into(),
                    schema: json!({"type": "object", "additionalProperties": false, "$schema": "x",
                        "properties": {"x": {"type": "integer", "minimum": 0, "title": "X"}}, "required": ["x"]}),
                },
                ToolSpec { name: "desktop_screen".into(), description: "look".into(), schema: json!({"type": "object"}) },
                ToolSpec { name: "desktop_key".into(), description: "key".into(), schema: json!({"type": "object"}) },
                ToolSpec { name: "kode_agent_run".into(), description: "code".into(), schema: json!({"type": "object"}) },
            ]
        }
        fn execute(&self, call: &ToolCall, _cancel: &AtomicBool) -> ToolResult {
            self.seen.lock().unwrap().push(format!("{}:{}", call.name, call.arguments));
            match call.name.as_str() {
                "desktop_screen" => ToolResult { text: with_image("looked", "image/png", "AAAA"), is_error: false },
                _ => ToolResult { text: "refused by owner".into(), is_error: true },
            }
        }
    }

    struct FakeFactory {
        seen: Arc<Mutex<Vec<String>>>,
    }

    impl ToolFactory for FakeFactory {
        fn open(&self, ctx: ToolContext, _approve: Approver) -> Option<Box<dyn ToolPort>> {
            assert_eq!(ctx.character, "kira");
            Some(Box::new(FakePort { seen: Arc::clone(&self.seen) }))
        }
        fn system_guidance(&self, _ctx: &ToolContext) -> Option<String> {
            Some("coordinates are absolute".into())
        }
    }

    fn executor(character: &'static str) -> (PortLiveExecutor, Arc<Mutex<Vec<String>>>) {
        let seen = Arc::new(Mutex::new(Vec::new()));
        let exec = PortLiveExecutor::new(
            Arc::new(FakeFactory { seen: Arc::clone(&seen) }),
            Arc::new(|_| true),
            Arc::new(move || Some(character.to_owned())),
        );
        (exec, seen)
    }

    #[test]
    fn extra_tools_are_reached_through_the_gateway_only() {
        let (exec, seen) = executor("kira");
        assert!(exec.declarations().iter().any(|d| d["name"] == "aone_use_tool"));
        assert_eq!(exec.call("1", "aone_find_tool", &json!({"query": "code"}))["tools"][0]["name"], "kode_agent_run");
        assert!(exec.call("2", "kode_agent_run", &json!({}))["error"].is_string());
        assert!(exec.call("3", "aone_use_tool", &json!({"name": "desktop_click"}))["error"].is_string());
        assert!(seen.lock().unwrap().is_empty());
        exec.call("4", "aone_use_tool", &json!({"name": "kode_agent_run", "arguments_json": "{\"a\":1}"}));
        assert_eq!(seen.lock().unwrap().as_slice(), ["kode_agent_run:{\"a\":1}"]);
    }

    #[test]
    fn only_desktop_tools_are_declared_with_a_clean_gemini_schema() {
        let (exec, _) = executor("kira");
        let decls = exec.declarations();
        let names: Vec<_> = decls.iter().map(|d| d["name"].as_str().unwrap()).collect();
        assert_eq!(names, vec!["desktop_click", "desktop_screen", "desktop_key", "aone_find_tool", "aone_use_tool"]);
        let params = &decls[0]["parameters"];
        assert_eq!(params["properties"]["x"], json!({"type": "integer", "minimum": 0}));
        assert!(params.get("additionalProperties").is_none() && params.get("$schema").is_none());
        assert!(decls[1].get("parameters").is_none());
        assert!(exec.guidance().unwrap().contains("coordinates are absolute"));
    }

    #[test]
    fn spoken_turns_are_recorded_for_aone_only() {
        for (character, expected) in [("kira", 1), ("mika", 0)] {
            let turns = Arc::new(Mutex::new(Vec::new()));
            let sink = Arc::clone(&turns);
            let exec = executor(character).0.with_recorder(Arc::new(move |role: &str, text: &str| {
                sink.lock().unwrap().push(format!("{role}:{text}"));
            }));
            exec.record_turn("user", " hi ");
            exec.record_turn("system", "x");
            exec.record_turn("assistant", "  ");
            assert_eq!(turns.lock().unwrap().len(), expected);
        }
    }

    #[test]
    fn other_characters_get_no_tools_guidance_or_execution() {
        let (exec, seen) = executor("mika");
        assert!(exec.declarations().is_empty());
        assert!(exec.guidance().is_none());
        assert!(exec.call("1", "desktop_click", &json!({"x": 1}))["error"].as_str().is_some());
        assert!(seen.lock().unwrap().is_empty());
    }

    #[test]
    fn calls_run_through_the_port_and_map_results_without_pixels() {
        let (exec, seen) = executor("kira");
        let looked = exec.call("b", "desktop_screen", &json!({}));
        let refused = exec.call("a", "desktop_click", &json!({"x": 5}));
        assert_eq!(refused, json!({"error": "refused by owner"}));
        let output = looked["output"].as_str().unwrap();
        assert!(output.starts_with("looked") && !output.contains("AAAA") && output.contains("live video"));
        assert_eq!(seen.lock().unwrap().len(), 2);
        // Non-desktop tools are refused before any port is opened.
        let before = seen.lock().unwrap().len();
        assert!(exec.call("c", "kode_agent_run", &json!({}))["error"].as_str().is_some());
        assert_eq!(seen.lock().unwrap().len(), before);
    }

    #[test]
    fn coordinate_actions_need_the_screen_stream() {
        let (exec, seen) = executor("kira");
        let exec = exec.with_frames_active(Arc::new(|| false));
        assert!(exec.call("0", "desktop_screen", &json!({}))["output"].is_string());
        let blocked = exec.call("a", "desktop_mouse_path", &json!({}));
        assert!(blocked["error"].as_str().unwrap().contains("screen sharing"));
        assert_eq!(seen.lock().unwrap().len(), 1, "only the observation ran");
    }

    #[test]
    fn coordinate_actions_need_a_fresh_observation_and_focus_changes_invalidate_it() {
        let (exec, seen) = executor("kira");
        let blind = exec.call("a", "desktop_click", &json!({"x": 1}));
        assert!(blind["error"].as_str().unwrap().contains("desktop_screen"));
        assert!(seen.lock().unwrap().is_empty());
        assert!(exec.call("b", "desktop_screen", &json!({}))["output"].is_string());
        // Observed: the click now reaches the port (the fake port refuses it, which is fine).
        assert_eq!(exec.call("c", "desktop_click", &json!({"x": 1})), json!({"error": "refused by owner"}));
        // A stale observation is refused again.
        *exec.observed_at.lock().unwrap() = Some(Instant::now() - OBSERVATION_TTL - Duration::from_secs(1));
        assert!(exec.call("d", "desktop_click", &json!({"x": 1}))["error"].as_str().unwrap().contains("fresh look"));
        // A focus-changing tool clears it.
        assert!(exec.call("e", "desktop_screen", &json!({}))["output"].is_string());
        exec.call("f", "desktop_key", &json!({}));
        assert!(exec.call("g", "desktop_click", &json!({"x": 1}))["error"].as_str().unwrap().contains("fresh look"));
    }

    #[test]
    fn a_coordinate_action_is_refused_after_the_focused_window_changes() {
        let (exec, seen) = executor("kira");
        assert!(exec.call("a", "desktop_screen", &json!({}))["output"].is_string());
        *exec.observed_focus.lock().unwrap() = Some("7:9".to_owned());
        let blocked = exec.call("b", "desktop_click", &json!({"x": 1}));
        assert!(blocked["error"].as_str().unwrap().contains("focused window changed"));
        assert!(!seen.lock().unwrap().iter().any(|c| c.starts_with("desktop_click")));
        assert_eq!(focus_of("screen left=0 cursor=1,2 focus=7:9").as_deref(), Some("7:9"));
    }

    #[test]
    fn cancel_flags_the_running_call_only() {
        let (exec, _) = executor("kira");
        let flag = Arc::new(AtomicBool::new(false));
        exec.cancels.lock().unwrap().insert("x".into(), Arc::clone(&flag));
        exec.cancel(&["other".to_owned()]);
        assert!(!flag.load(Ordering::Acquire));
        exec.cancel(&["x".to_owned()]);
        assert!(flag.load(Ordering::Acquire));
    }

    #[test]
    fn live_approvals_are_answered_for_the_named_session_and_refuse_without_one() {
        let hub = Arc::new(EventHub::new(16));
        let board = Arc::new(ApprovalBoard::default());
        let none = live_approver(Arc::clone(&hub), Arc::clone(&board), Arc::new(|| None));
        assert!(!none("click"));

        let approve = live_approver(Arc::clone(&hub), Arc::clone(&board), Arc::new(|| Some("s1".to_owned())));
        let worker = std::thread::spawn(move || approve("click the button"));
        let mut answered = false;
        for _ in 0..300 {
            // Another session cannot answer; the named one can.
            for n in 1..50 {
                let id = format!("live-{n}");
                assert!(!board.answer("other", &id, true));
                if board.answer("s1", &id, true) {
                    answered = true;
                }
            }
            if answered {
                break;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        assert!(answered);
        assert!(worker.join().unwrap());
    }
}

#[cfg(test)]
mod mark_tests {
    use super::find_in_scan;

    #[test]
    fn a_named_control_is_found_at_its_scanned_position() {
        let scan = "window|Editor\nbutton|Save as|10,20|30x40\nbutton|Save|50,60|7x8\n";
        assert_eq!(find_in_scan(scan, "save").unwrap(), "[[px:50,60,7,8]]");
        assert_eq!(find_in_scan(scan, "as").unwrap(), "[[px:10,20,30,40]]");
        assert_eq!(find_in_scan(scan, "Print").unwrap_err(), ["Save as", "Save"]);
    }
}
