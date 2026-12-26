use kira_app::brain::{BrainSettings, UserNameLookupUnavailable, UserNameReader};
use kira_app::brain_runtime::BrainRuntimeService;
use kira_app::brain_state_store::BrainStateRepository;
use kira_app::cancel::RequestRegistry;
use kira_app::character_profiles::*;
use kira_app::events::{Delivery, EventHub, Subscription};
use kira_app::session::*;
use kira_chat::context::{ContextRequest, Message, PromptPort};
use kira_chat::gateway::*;
use kira_chat::retry::ProviderError;
use kira_chat::route::{Kind, Route};
use kira_chat::state::ProviderRuntimeState;
use kira_core::kernel::{RequestId, SystemMonotonic};
use kira_host::character_profile_store::{
    FileSystemProfileDataCleaner, JsonFileCharacterProfileRepository,
};
use kira_host::chat::*;
use kira_ipc::dispatch::Dispatcher;
use kira_ipc::schema::Registry;
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

#[derive(Default)]
struct Mem(
    Mutex<Vec<(String, String, String, String)>>,
    Mutex<Vec<String>>,
    AtomicBool,
);
impl ChatStore for Mem {
    fn append_turn(
        &self,
        c: &str,
        conv: &str,
        role: &str,
        text: &str,
        turn: &str,
    ) -> Result<u64, String> {
        let id = self.append(c, conv, role, text)?;
        self.1.lock().unwrap().push(turn.into());
        Ok(id)
    }
    fn rewind_turn(&self, c: &str, conv: &str, turn: &str) -> Result<Option<String>, String> {
        let mut g = self.0.lock().unwrap();
        let mut t = self.1.lock().unwrap();
        t.resize(g.len(), String::new());
        let first = (0..g.len())
            .find(|i| t[*i] == turn && g[*i].0 == c && g[*i].1 == conv)
            .ok_or("unknown turn")?;
        let text = (g[first].2 == "user").then(|| g[first].3.clone());
        g.truncate(first);
        t.truncate(first);
        Ok(text)
    }
    fn append(&self, c: &str, conv: &str, role: &str, text: &str) -> Result<u64, String> {
        let mut g = self.0.lock().unwrap();
        g.push((c.into(), conv.into(), role.into(), text.into()));
        Ok(g.len() as u64)
    }
    fn recent(&self, c: &str, conv: &str, n: usize) -> Result<Vec<Message>, String> {
        if self.2.load(Ordering::SeqCst) {
            return Err("history read failed".into());
        }
        let g = self.0.lock().unwrap();
        let v: Vec<Message> = g
            .iter()
            .filter(|x| x.0 == c && x.1 == conv)
            .map(|x| Message::new(&x.2, &x.3))
            .collect();
        Ok(v[v.len().saturating_sub(n)..].to_vec())
    }
}

struct P;
impl PromptPort for P {
    fn base_prompt(&self, r: &ContextRequest, _: &str, _: &str) -> String {
        format!("You are {}", r.character_id)
    }
    fn design_guidance(&self, _: &str) -> String {
        String::new()
    }
}

/// Echoes the last user message; "block" waits for cancellation; "fail" errors.
struct Echo;
impl ModelProvider for Echo {
    fn stream(
        &self,
        _: &Route,
        q: &ModelRequest,
        cancel: &AtomicBool,
        emit: &mut dyn FnMut(&str),
    ) -> Result<String, ProviderError> {
        let last = q
            .messages
            .last()
            .map(|m| m.content.clone())
            .unwrap_or_default();
        if last.starts_with("img") {
            let imgs = &q
                .messages
                .last()
                .map(|m| m.images.clone())
                .unwrap_or_default();
            let t = format!(
                "imgs:{}:{}",
                imgs.len(),
                imgs.first().map(|i| &i[..21.min(i.len())]).unwrap_or("")
            );
            emit(&t);
            return Ok(t);
        }
        if last.starts_with("panic") {
            panic!("injected provider panic");
        }
        if last.starts_with("fail") {
            return Err(ProviderError::new("auth", "x", false));
        }
        if last.starts_with("claim-name") {
            emit("Your name is Alex.");
            return Ok("Your name is Alex.".into());
        }
        if last.contains("emote") {
            let t = "I am so glad and happy for you.";
            emit(t);
            return Ok(t.into());
        }
        emit("echo:");
        if last.starts_with("block") {
            let t = Instant::now();
            while !cancel.load(Ordering::SeqCst) && t.elapsed() < Duration::from_secs(5) {
                // The provider port only exposes an AtomicBool cancellation flag.
                std::thread::sleep(Duration::from_millis(5));
            }
            return Ok(String::new());
        }
        emit(&last);
        Ok(format!("echo:{last}"))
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
        if let Some(out) = self.tool_turn(q, tools, history, emit) {
            return Ok(out);
        }
        let text = self.stream(route, q, cancel, emit)?;
        Ok(TurnOutput {
            text,
            calls: vec![],
        })
    }
}

impl Echo {
    fn tool_turn(
        &self,
        q: &ModelRequest,
        tools: &[ToolSpec],
        history: &[ToolExchange],
        emit: &mut dyn FnMut(&str),
    ) -> Option<TurnOutput> {
        let last = q
            .messages
            .last()
            .map(|m| m.content.clone())
            .unwrap_or_default();
        if last.contains("How long did your previous answer actually take?")
            && q.system_prompt.contains("do not depend on trigger words")
            && tools.iter().any(|tool| tool.name == "kira_telemetry_logs")
        {
            if let Some(exchange) = history
                .iter()
                .find(|exchange| exchange.call.name == "kira_telemetry_logs")
            {
                let text = format!(
                    "The previous answer took 4321 ms according to telemetry evidence: {}",
                    exchange.result
                );
                emit(&text);
                return Some(TurnOutput {
                    text,
                    calls: vec![],
                });
            }
            return Some(TurnOutput {
                text: String::new(),
                calls: vec![ToolCall {
                    id: "semantic-telemetry-1".into(),
                    name: "kira_telemetry_logs".into(),
                    arguments: json!({"limit": 10}),
                }],
            });
        }
        if !last.starts_with("usetool") || tools.is_empty() {
            return None;
        }
        if let Some(h) = history.first() {
            let t = format!("tool said:{}", h.result);
            emit(&t);
            return Some(TurnOutput {
                text: t,
                calls: vec![],
            });
        }
        Some(TurnOutput {
            text: String::new(),
            calls: vec![ToolCall {
                id: "1".into(),
                name: "ask".into(),
                arguments: json!({}),
            }],
        })
    }
}

struct Rig {
    d: Dispatcher,
    sub: Subscription<HostEvent>,
    store: Arc<Mem>,
    chat: Arc<ChatService>,
    reg: Arc<RequestRegistry>,
    sessions: SessionHandle,
    _rt: kira_app::Runtime,
    _dir: tempfile::TempDir,
}

struct NoCancel;
impl SessionRequestCanceller for NoCancel {
    fn cancel_requests(&self, _: &[RequestId]) {}
}

struct KnownNameMemory;
impl UserNameReader for KnownNameMemory {
    fn current_user_name(
        &self,
        character_id: &kira_core::CharacterId,
    ) -> Result<Option<String>, UserNameLookupUnavailable> {
        if character_id.as_str() == "kira" {
            Ok(Some("Ali".into()))
        } else {
            Ok(None)
        }
    }
}

fn rig(max_pending: usize) -> Rig {
    let dir = tempfile::tempdir().unwrap();
    let svc = CharacterProfileRuntimeService::new(
        JsonFileCharacterProfileRepository::new(
            dir.path().join("characters").join("profiles.json"),
        ),
        FileSystemProfileDataCleaner::new(dir.path()),
        CharacterProfile {
            id: "kira".into(),
            name: "AOne".into(),
            description: "d".into(),
            notes: String::new(),
            system_prompt: "p".into(),
            traits: BTreeMap::new(),
            built_in: true,
            extra: BTreeMap::new(),
        },
        None,
    );
    let profiles = svc.handle();
    let ssvc = SessionRuntimeService::new(profiles.clone(), Arc::new(NoCancel));
    let sessions = ssvc.handle();
    let brain_service = BrainRuntimeService::new(dir.path());
    let brain_handle = brain_service.handle();
    let mut rt = kira_app::RuntimeBuilder::new()
        .register(ssvc)
        .register(svc)
        .register(brain_service)
        .build()
        .unwrap();
    rt.start().unwrap();
    let reg = Arc::new(RequestRegistry::new(16));
    let hub = Arc::new(EventHub::new(512));
    let sub = hub.subscribe();
    let store = Arc::new(Mem::default());
    let gw = Arc::new(ModelGateway::new(
        Arc::new(Echo),
        Arc::new(ProviderRuntimeState::new()),
        Arc::new(SystemMonotonic::default()),
        GatewayConfig::default(),
    ));
    let planner: Arc<Planner> = Arc::new(|_| {
        vec![Route {
            minimal_thinking: false,
            id: "r".into(),
            provider: "ollama".into(),
            model: "m".into(),
            kind: Kind::Local,
            is_google: false,
            supports_vision: false,
            vision_enabled: false,
        }]
    });
    let chat = ChatService::new(
        sessions.clone(),
        reg.clone(),
        hub,
        store.clone(),
        Arc::new(P),
        gw,
        planner,
        max_pending,
    );
    let chat_handle = Arc::clone(&chat);
    chat.attach_brain(BrainChatConfig {
        handle: brain_handle,
        settings_for_character: Arc::new(|_| BrainSettings::default()),
        memory: Arc::new(KnownNameMemory),
    })
    .unwrap();
    let mut d = Dispatcher::new(Registry::load().unwrap());
    kira_host::identity::register(&mut d, profiles, sessions.clone(), reg.clone()).unwrap();
    register(&mut d, chat).unwrap();
    Rig {
        chat: chat_handle,
        d,
        sub,
        store,
        reg,
        sessions,
        _rt: rt,
        _dir: dir,
    }
}

fn call(r: &Rig, cmd: &str, scope: Option<&str>, payload: Value) -> Value {
    let mut v =
        json!({"protocol_version": 1, "request_id": "q", "command": cmd, "payload": payload});
    if let Some(s) = scope {
        v["character_id"] = json!(s);
    }
    r.d.dispatch_value(&v.to_string())
}

fn open(r: &Rig) -> String {
    let s = call(r, "session.create", None, json!({"character_id": "kira"}));
    let sid = s["payload"]["session_id"].as_str().unwrap().to_string();
    let a = call(
        r,
        "session.activate",
        None,
        json!({"session_id": sid, "character_id": "kira", "conversation_id": "c1"}),
    );
    assert_eq!(a["ok"], json!(true), "{a}");
    sid
}

fn submit(r: &Rig, sid: &str, text: &str) -> Value {
    call(
        r,
        "chat.submit_message",
        None,
        json!({"session_id": sid, "character_id": "kira", "text": text}),
    )
}

fn submit_voice(r: &Rig, sid: &str, transcript: &str) -> Value {
    call(
        r,
        "chat.submit_message",
        None,
        json!({
            "session_id": sid,
            "character_id": "kira",
            "text": transcript,
            "voice": true
        }),
    )
}

fn events_until(r: &Rig, terminals: usize) -> Vec<(&'static str, Value)> {
    let mut got = Vec::new();
    let mut seen = 0;
    let deadline = Instant::now() + Duration::from_secs(10);
    while seen < terminals {
        let remaining = deadline.saturating_duration_since(Instant::now());
        assert!(
            !remaining.is_zero(),
            "timed out waiting for {terminals} terminal events; saw {}",
            got.len()
        );
        for delivery in r.sub.drain_wait(remaining.min(Duration::from_millis(250))) {
            match delivery {
                Delivery::Event { event, .. } => {
                    if matches!(
                        event.event_type,
                        "request_completed" | "request_failed" | "request_cancelled"
                    ) {
                        seen += 1;
                    }
                    got.push((event.event_type, event.payload));
                }
                Delivery::Lagged { .. } => panic!("lagged"),
            }
        }
    }
    got
}

/// Blocks on the subscription condvar until a matching event arrives or the deadline expires.
fn wait_for_event(r: &Rig, mut matches: impl FnMut(&HostEvent) -> bool) -> HostEvent {
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        let remaining = deadline.saturating_duration_since(Instant::now());
        assert!(!remaining.is_zero(), "timed out waiting for matching event");
        for delivery in r.sub.drain_wait(remaining.min(Duration::from_millis(250))) {
            match delivery {
                Delivery::Event { event, .. } => {
                    if matches(&event) {
                        return event;
                    }
                }
                Delivery::Lagged { .. } => panic!("lagged"),
            }
        }
    }
}

fn kinds(e: &[(&'static str, Value)]) -> Vec<&'static str> {
    e.iter().map(|x| x.0).collect()
}

#[test]
fn manual_compaction_emits_scoped_terminal_event_and_keeps_transcript() {
    let r = rig(4);
    let sid = open(&r);
    let submitted = submit(&r, &sid, "preserve this compaction detail");
    assert_eq!(
        submitted["payload"]["status"],
        json!("dispatched"),
        "{submitted}"
    );
    let _ = events_until(&r, 1);

    let before = r.store.0.lock().unwrap().clone();
    let response = call(
        &r,
        "chat.compact_session",
        Some("kira"),
        json!({
            "session_id": sid,
            "character_id": "kira",
            "conversation_id": "c1"
        }),
    );
    assert_eq!(response["ok"], json!(true), "{response}");
    assert_eq!(response["payload"]["accepted"], json!(true), "{response}");
    let compaction_id = response["payload"]["compaction_id"]
        .as_str()
        .expect("accepted compaction id")
        .to_owned();

    let mut started = None;
    let completed = wait_for_event(&r, |event| {
        if event.payload["compaction_id"] != compaction_id {
            return false;
        }
        if event.event_type == "session_compaction_started" {
            started = Some(event.clone());
        }
        event.event_type == "session_compacted"
    });
    let started = started.expect("compaction start is announced before it completes");

    assert_eq!(started.scope.character_id.as_deref(), Some("kira"));
    assert_eq!(started.scope.session_id.as_deref(), Some(sid.as_str()));
    assert_eq!(started.payload["conversation_id"], json!("c1"));
    assert_eq!(completed.scope.character_id.as_deref(), Some("kira"));
    assert_eq!(completed.scope.session_id.as_deref(), Some(sid.as_str()));
    assert_eq!(completed.payload["conversation_id"], json!("c1"));
    assert_eq!(completed.payload["automatic"], json!(false));
    assert!(completed.payload["message_id"].is_number());

    let after = r.store.0.lock().unwrap().clone();
    assert!(
        after.len() > before.len(),
        "compaction appends a checkpoint"
    );
    assert!(
        after.iter().any(|entry| {
            entry.0 == "kira"
                && entry.1 == "c1"
                && entry.2 == "user"
                && entry.3 == "preserve this compaction detail"
        }),
        "original transcript must remain intact"
    );
    assert!(
        after.iter().any(|entry| {
            entry.0 == "kira"
                && entry.1 == "c1"
                && entry.2 == "system"
                && entry.3.starts_with("[KIRA_SESSION_COMPACTED ")
        }),
        "successful compaction must append a tagged checkpoint"
    );
}

#[test]
fn a_turn_streams_persists_and_ends_exactly_once() {
    let r = rig(4);
    let sid = open(&r);
    let sub = submit(&r, &sid, "hello");
    assert_eq!(sub["payload"]["status"], json!("dispatched"), "{sub}");
    let ev = events_until(&r, 1);
    assert_eq!(
        kinds(&ev),
        [
            "request_submitted",
            "message_saved",
            "request_started",
            "stream_chunk_received",
            "stream_chunk_received",
            "message_saved",
            "request_completed"
        ]
    );
    assert_eq!(ev.last().unwrap().1["content"], json!("echo:hello"));
    let saved = r.store.0.lock().unwrap().clone();
    assert_eq!(
        (
            saved[0].2.as_str(),
            saved[1].2.as_str(),
            saved[1].3.as_str()
        ),
        ("user", "assistant", "echo:hello")
    );
    assert!(
        r.sub.drain_wait(Duration::from_millis(50)).is_empty(),
        "no event after the terminal"
    );
}

#[test]
fn rust_chat_persists_character_scoped_brain_review_after_assistant_message() {
    let r = rig(2);
    let sid = open(&r);
    let response = submit(&r, &sid, "claim-name please");
    assert_eq!(
        response["payload"]["status"],
        json!("dispatched"),
        "{response}"
    );
    let events = events_until(&r, 1);
    assert_eq!(events.last().unwrap().0, "request_completed");
    assert_eq!(
        events.last().unwrap().1["content"],
        json!("Your name is Alex.")
    );

    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|duration| duration.as_secs_f64())
        .unwrap_or(0.0);
    let state = BrainStateRepository::new_shadow(r._dir.path())
        .load(
            kira_core::CharacterId::new("kira".to_string()).unwrap(),
            now,
        )
        .unwrap()
        .state;
    assert_eq!(
        state.hint.as_ref().map(|hint| hint.signature.as_str()),
        Some("name:ali")
    );
    let saved = r.store.0.lock().unwrap().clone();
    assert_eq!(saved.last().unwrap().3, "Your name is Alex.");
}

#[test]
fn provider_failure_is_a_typed_terminal_and_keeps_the_user_message() {
    let r = rig(4);
    let sid = open(&r);
    submit(&r, &sid, "fail now");
    let ev = events_until(&r, 1);
    let last = ev.last().unwrap();
    assert_eq!(
        (last.0, last.1["code"].clone()),
        ("request_failed", json!("auth"))
    );
    assert_eq!(r.store.0.lock().unwrap().len(), 1);
}

#[test]
fn history_read_failure_is_a_single_typed_terminal_not_an_empty_context() {
    let r = rig(4);
    let sid = open(&r);
    r.store.2.store(true, Ordering::SeqCst);
    submit(&r, &sid, "hello");
    let ev = events_until(&r, 1);
    let terminals: Vec<_> = ev
        .iter()
        .filter(|e| {
            matches!(
                e.0,
                "request_completed" | "request_failed" | "request_cancelled"
            )
        })
        .collect();
    assert_eq!(terminals.len(), 1, "{ev:?}");
    assert_eq!(
        (terminals[0].0, terminals[0].1["code"].clone()),
        ("request_failed", json!("history_unavailable"))
    );
    assert!(!kinds(&ev).contains(&"token"), "{ev:?}");
}

#[test]
fn per_session_fifo_queues_and_bounds() {
    let r = rig(1);
    let sid = open(&r);
    let blocking = submit(&r, &sid, "block");
    assert_eq!(blocking["payload"]["status"], json!("dispatched"));
    let queued = submit(&r, &sid, "second");
    assert_eq!(queued["payload"]["status"], json!("queued"));
    assert_eq!(
        submit(&r, &sid, "third")["error"]["code"],
        json!("rate_limited")
    );
    let first = RequestId::new(
        blocking["payload"]["request_id"]
            .as_str()
            .unwrap()
            .to_string(),
    )
    .unwrap();
    assert_eq!(
        wait_for_event(&r, |event| event.event_type == "request_started").event_type,
        "request_started"
    );
    assert!(r.reg.cancel(&first).unwrap());
    let ev = events_until(&r, 2);
    let terms: Vec<&str> = ev
        .iter()
        .filter(|e| e.0.starts_with("request_c"))
        .map(|e| e.0)
        .collect();
    assert_eq!(terms, ["request_cancelled", "request_completed"]);
}

#[test]
fn cancel_through_ipc_stops_the_turn() {
    let r = rig(2);
    let sid = open(&r);
    let rid = submit(&r, &sid, "block")["payload"]["request_id"]
        .as_str()
        .unwrap()
        .to_string();
    assert_eq!(
        wait_for_event(&r, |event| event.event_type == "request_started").event_type,
        "request_started"
    );
    let c = call(
        &r,
        "chat.cancel_request",
        Some("kira"),
        json!({"request_id": rid}),
    );
    assert_eq!(c["payload"]["cancel_requested"], json!(true), "{c}");
    let ev = events_until(&r, 1);
    assert_eq!(ev.last().unwrap().0, "request_cancelled");
}

#[test]
fn scope_and_conversation_ownership_are_enforced() {
    let r = rig(2);
    let sid = open(&r);
    let wrong = call(
        &r,
        "chat.submit_message",
        None,
        json!({"session_id": sid, "character_id": "ghost", "text": "x"}),
    );
    assert_eq!(wrong["error"]["code"], json!("invalid_argument"));
    let foreign = call(
        &r,
        "chat.submit_message",
        None,
        json!({"session_id": sid, "character_id": "kira", "conversation_id": "someone-elses", "text": "x"}),
    );
    assert_eq!(foreign["error"]["code"], json!("invalid_argument"));
    assert_eq!(
        submit(&r, &sid, "   ")["error"]["code"],
        json!("invalid_argument")
    );
    assert!(r.store.0.lock().unwrap().is_empty());
    // a session without a bound conversation cannot submit
    r.sessions
        .close(&SessionContext {
            character: kira_core::CharacterId::new("kira".to_string()).unwrap(),
            session: kira_core::kernel::SessionId::new(sid.clone()).unwrap(),
            conversation: None,
        })
        .unwrap();
    let s2 = call(&r, "session.create", None, json!({"character_id": "kira"}));
    let sid2 = s2["payload"]["session_id"].as_str().unwrap().to_string();
    assert_eq!(
        submit(&r, &sid2, "hi")["error"]["code"],
        json!("invalid_argument")
    );
}

// ---- image parts, edit/regenerate, tool turns (KRP-018) ----
const PNG_B64: &str = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR4nGP4z8DwHwAFAAH/q842iQAAAABJRU5ErkJggg==";

fn submit_with(r: &Rig, sid: &str, text: &str, extra: Value) -> Value {
    let mut p = json!({"session_id": sid, "character_id": "kira", "text": text});
    for (k, v) in extra.as_object().unwrap() {
        p[k] = v.clone();
    }
    call(r, "chat.submit_message", None, p)
}

fn saved(r: &Rig) -> Vec<(String, String)> {
    r.store
        .0
        .lock()
        .unwrap()
        .iter()
        .map(|x| (x.2.clone(), x.3.clone()))
        .collect()
}

#[test]
fn image_bytes_reach_the_provider_and_bad_images_are_refused() {
    let r = rig(4);
    let sid = open(&r);
    let ok = submit_with(
        &r,
        &sid,
        "img",
        json!({"attachments": [{"kind": "image", "name": "a.png", "b64": PNG_B64}]}),
    );
    assert_eq!(ok["payload"]["status"], json!("dispatched"), "{ok}");
    let ev = events_until(&r, 1);
    assert_eq!(
        ev.last().unwrap().1["content"],
        json!("imgs:1:data:image/png;base64")
    );
    // client-claimed mime is irrelevant; non-image bytes are refused
    let text_b64 = base64_of(b"hello world, not an image");
    let bad = submit_with(
        &r,
        &sid,
        "img",
        json!({"attachments": [{"kind": "image", "name": "x.png", "b64": text_b64}]}),
    );
    assert_eq!(bad["error"]["code"], json!("invalid_argument"), "{bad}");
    assert!(kira_host::chat::image_data_uri("!!!").is_err());
    assert!(kira_host::chat::image_data_uri(&format!("data:image/png;base64,{PNG_B64}")).is_ok());
    // OPT-029: a name-only image is refused rather than silently attaching a filename
    let legacy = submit_with(
        &r,
        &sid,
        "img",
        json!({"attachments": [{"kind": "image", "name": "n.png"}]}),
    );
    assert_eq!(
        legacy["error"]["code"],
        json!("invalid_argument"),
        "{legacy}"
    );
}

fn base64_of(b: &[u8]) -> String {
    use base64::Engine as _;
    base64::engine::general_purpose::STANDARD.encode(b)
}

#[test]
fn regenerate_and_edit_rewind_history_then_answer_again() {
    let accepted = |reply: &Value| {
        matches!(
            reply["payload"]["status"].as_str(),
            Some("dispatched" | "queued")
        )
    };
    let r = rig(4);
    let sid = open(&r);
    let first = submit(&r, &sid, "hello");
    let t1 = first["payload"]["request_id"].as_str().unwrap().to_string();
    events_until(&r, 1);
    let second = submit(&r, &sid, "later");
    let t2 = second["payload"]["request_id"]
        .as_str()
        .unwrap()
        .to_string();
    events_until(&r, 1);
    assert_eq!(saved(&r).len(), 4);
    // regenerate turn 1: text omitted, original text reused, later turns are rewound
    let regen = submit_with(
        &r,
        &sid,
        "",
        json!({"metadata": {"action": "regenerate", "replaces_turn_id": t1}}),
    );
    assert!(accepted(&regen), "{regen}");
    let ev = events_until(&r, 1);
    assert_eq!(ev.last().unwrap().1["content"], json!("echo:hello"));
    assert_eq!(
        saved(&r),
        vec![
            ("user".into(), "hello".into()),
            ("assistant".into(), "echo:hello".into())
        ]
    );
    // edit the (new) latest turn
    let t3 = ev[0].1["request_id"].as_str().unwrap().to_string();
    let edit = submit_with(
        &r,
        &sid,
        "bye",
        json!({"metadata": {"action": "edit", "replaces_turn_id": t3}}),
    );
    assert!(accepted(&edit), "{edit}");
    events_until(&r, 1);
    assert_eq!(
        saved(&r),
        vec![
            ("user".into(), "bye".into()),
            ("assistant".into(), "echo:bye".into())
        ]
    );
    // the earlier turn id is gone: typed failure, history untouched
    let gone = submit_with(
        &r,
        &sid,
        "x",
        json!({"metadata": {"action": "edit", "replaces_turn_id": t2}}),
    );
    assert!(accepted(&gone), "{gone}");
    let ev = events_until(&r, 1);
    assert_eq!(ev.last().unwrap().1["code"], json!("unknown_turn"));
    assert_eq!(saved(&r).len(), 2);
    // malformed metadata is rejected up front
    let bad = submit_with(&r, &sid, "x", json!({"metadata": {"action": "edit"}}));
    assert_eq!(bad["error"]["code"], json!("invalid_argument"), "{bad}");
}

struct AskFactory;
impl kira_host::chat_tools::ToolFactory for AskFactory {
    fn open(
        &self,
        _: kira_host::chat_tools::ToolContext,
        approve: kira_host::chat_tools::Approver,
    ) -> Option<Box<dyn kira_chat::tools::ToolPort>> {
        struct Port(kira_host::chat_tools::Approver);
        impl kira_chat::tools::ToolPort for Port {
            fn specs(&self) -> Vec<ToolSpec> {
                vec![ToolSpec {
                    name: "ask".into(),
                    description: "d".into(),
                    schema: json!({"type": "object"}),
                }]
            }
            fn execute(&self, _: &ToolCall, _: &AtomicBool) -> kira_chat::tools::ToolResult {
                let yes = (self.0)("do the thing");
                kira_chat::tools::ToolResult {
                    text: if yes {
                        "approved".into()
                    } else {
                        "declined".into()
                    },
                    is_error: !yes,
                }
            }
        }
        Some(Box::new(Port(approve)))
    }
}

struct RuntimeEvidenceFactory(Arc<std::sync::Mutex<Vec<String>>>);
impl kira_host::chat_tools::ToolFactory for RuntimeEvidenceFactory {
    fn system_guidance(&self, _: &kira_host::chat_tools::ToolContext) -> Option<String> {
        Some("Decide from meaning; do not depend on trigger words.".into())
    }

    fn open(
        &self,
        _: kira_host::chat_tools::ToolContext,
        _: kira_host::chat_tools::Approver,
    ) -> Option<Box<dyn kira_chat::tools::ToolPort>> {
        struct Port(Arc<std::sync::Mutex<Vec<String>>>);
        impl kira_chat::tools::ToolPort for Port {
            fn specs(&self) -> Vec<ToolSpec> {
                vec![
                    ToolSpec {
                        name: "kira_telemetry_logs".into(),
                        description: "Read recent turn timing telemetry".into(),
                        schema: json!({"type": "object", "properties": {"limit": {"type": "integer"}}}),
                    },
                    ToolSpec {
                        name: "kira_windows_event_logs".into(),
                        description: "Read Windows Event Viewer diagnostics".into(),
                        schema: json!({"type": "object"}),
                    },
                ]
            }
            fn execute(&self, call: &ToolCall, _: &AtomicBool) -> kira_chat::tools::ToolResult {
                self.0.lock().unwrap().push(call.name.clone());
                kira_chat::tools::ToolResult {
                    text: json!({"source": "runtime_telemetry", "done_ms": 4321}).to_string(),
                    is_error: false,
                }
            }
        }
        Some(Box::new(Port(self.0.clone())))
    }
}

struct FastDesktopFactory(Arc<std::sync::Mutex<Vec<String>>>);
impl kira_host::chat_tools::ToolFactory for FastDesktopFactory {
    fn open(
        &self,
        _: kira_host::chat_tools::ToolContext,
        _: kira_host::chat_tools::Approver,
    ) -> Option<Box<dyn kira_chat::tools::ToolPort>> {
        struct Port(Arc<std::sync::Mutex<Vec<String>>>);
        impl kira_chat::tools::ToolPort for Port {
            fn specs(&self) -> Vec<ToolSpec> {
                vec![
                    ToolSpec {
                        name: "desktop_scroll".into(),
                        description: "d".into(),
                        schema: json!({"type": "object"}),
                    },
                    ToolSpec {
                        name: "desktop_open_app".into(),
                        description: "d".into(),
                        schema: json!({"type": "object"}),
                    },
                    ToolSpec {
                        name: "desktop_type_text".into(),
                        description: "d".into(),
                        schema: json!({"type": "object"}),
                    },
                ]
            }
            fn execute(&self, c: &ToolCall, _: &AtomicBool) -> kira_chat::tools::ToolResult {
                self.0
                    .lock()
                    .unwrap()
                    .push(format!("{} {}", c.name, c.arguments));
                kira_chat::tools::ToolResult {
                    text: format!("fast-path:{}", c.name),
                    is_error: false,
                }
            }
        }
        Some(Box::new(Port(self.0.clone())))
    }
}

#[test]
fn spoken_scroll_repeats_and_quoted_typing_stay_on_the_fast_path() {
    let r = rig(4);
    let calls = Arc::new(std::sync::Mutex::new(Vec::new()));
    r.chat
        .set_tools(Arc::new(FastDesktopFactory(calls.clone())));
    let sid = open(&r);

    submit_voice(&r, &sid, "اسکرول پایین");
    events_until(&r, 1);
    assert_eq!(calls.lock().unwrap().len(), 1);
    assert!(calls.lock().unwrap()[0].contains("\"direction\":\"down\""));

    submit_voice(&r, &sid, "again");
    events_until(&r, 1);
    assert_eq!(calls.lock().unwrap().len(), 2);
    assert!(calls.lock().unwrap()[1].contains("\"amount\":3"));

    submit_voice(&r, &sid, "a little more");
    events_until(&r, 1);
    assert_eq!(calls.lock().unwrap().len(), 3);
    assert!(calls.lock().unwrap()[2].contains("\"amount\":1"));

    submit_voice(&r, &sid, "scroll up 2");
    events_until(&r, 1);
    assert_eq!(calls.lock().unwrap().len(), 4);
    assert!(calls.lock().unwrap()[3].contains("\"direction\":\"up\""));

    submit_voice(&r, &sid, r#"type "Hello, AOne!" "#);
    events_until(&r, 1);
    assert_eq!(calls.lock().unwrap().len(), 5);
    assert!(calls.lock().unwrap()[4].starts_with("desktop_type_text"));
    assert!(calls.lock().unwrap()[4].contains("Hello, AOne!"));

    let compound = r#"type "hello" and scroll down"#;
    submit_voice(&r, &sid, compound);
    events_until(&r, 1);
    assert_eq!(
        calls.lock().unwrap().len(),
        5,
        "compound text must not dispatch locally"
    );
    assert_eq!(saved(&r).last().unwrap().1, format!("echo:{compound}"));
}

#[test]
fn spoken_desktop_phrases_run_only_the_parsed_action_and_compounds_reach_the_model() {
    let r = rig(4);
    let calls = Arc::new(std::sync::Mutex::new(Vec::new()));
    r.chat
        .set_tools(Arc::new(FastDesktopFactory(calls.clone())));
    let sid = open(&r);
    let clock_calls = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let clock_counter = Arc::clone(&clock_calls);
    r.chat.set_voice_turn_clock(Arc::new(move || {
        clock_counter.fetch_add(1, Ordering::SeqCst);
        let now = Instant::now();
        Some((now, now))
    }));

    // Persian spoken transcript: exactly one local scroll action, no model round.
    let response = submit_voice(&r, &sid, "اسکرول پایین");
    assert_eq!(response["ok"], json!(true), "{response}");
    events_until(&r, 1);
    assert_eq!(calls.lock().unwrap().len(), 1);
    assert!(calls.lock().unwrap()[0].starts_with("desktop_scroll"));
    assert!(calls.lock().unwrap()[0].contains("\"direction\":\"down\""));
    assert!(saved(&r)
        .last()
        .unwrap()
        .1
        .starts_with("fast-path:desktop_scroll"));
    assert!(!saved(&r).last().unwrap().1.starts_with("echo:"));

    // English spoken transcript: exactly one bounded app action, not a model-selected tool.
    let response = submit_voice(&r, &sid, "open notepad");
    assert_eq!(response["ok"], json!(true), "{response}");
    events_until(&r, 1);
    assert_eq!(calls.lock().unwrap().len(), 2);
    assert!(calls.lock().unwrap()[1].starts_with("desktop_open_app"));
    assert!(calls.lock().unwrap()[1].contains("\"app\":\"notepad\""));
    assert_eq!(saved(&r).last().unwrap().1, "fast-path:desktop_open_app");

    // The fixed Downloads shortcut maps to the same allowlisted launcher, never to a shell.
    let response = submit_voice(&r, &sid, "باز کن دانلود ها");
    assert_eq!(response["ok"], json!(true), "{response}");
    events_until(&r, 1);
    assert_eq!(calls.lock().unwrap().len(), 3);
    assert!(calls.lock().unwrap()[2].starts_with("desktop_open_app"));
    assert!(calls.lock().unwrap()[2].contains("\"app\":\"downloads\""));
    assert_eq!(saved(&r).last().unwrap().1, "fast-path:desktop_open_app");

    // Compound speech is not fast-matched: Gemini sees the unchanged transcript.
    let compound = "scroll down and click save";
    let response = submit_voice(&r, &sid, compound);
    assert_eq!(response["ok"], json!(true), "{response}");
    events_until(&r, 1);
    assert_eq!(
        calls.lock().unwrap().len(),
        3,
        "no chained/model-selected desktop action"
    );
    assert_eq!(saved(&r).last().unwrap().1, format!("echo:{compound}"));
    assert_eq!(
        clock_calls.load(Ordering::SeqCst),
        4,
        "all submissions exercised voice:true"
    );
}

#[test]
fn tool_loop_executes_semantically_selected_runtime_telemetry_for_indirect_timing_question() {
    let r = rig(4);
    let calls = Arc::new(std::sync::Mutex::new(Vec::new()));
    r.chat
        .set_tools(Arc::new(RuntimeEvidenceFactory(calls.clone())));
    let sid = open(&r);

    submit(&r, &sid, "How long did your previous answer actually take?");
    let events = events_until(&r, 1);
    assert_eq!(events.last().unwrap().0, "request_completed", "{events:?}");
    assert_eq!(
        calls.lock().unwrap().as_slice(),
        ["kira_telemetry_logs"],
        "the model must select telemetry from the question's meaning"
    );
    assert!(saved(&r).last().unwrap().1.contains("4321 ms"));
    assert!(saved(&r).last().unwrap().1.contains("runtime_telemetry"));

    submit(&r, &sid, "Hello there");
    let events = events_until(&r, 1);
    assert_eq!(events.last().unwrap().0, "request_completed", "{events:?}");
    assert_eq!(
        calls.lock().unwrap().len(),
        1,
        "unrelated conversation must not trigger diagnostics"
    );
}

#[test]
fn chat_turn_runs_a_tool_after_owner_approval() {
    let r = rig(4);
    r.chat.set_tools(Arc::new(AskFactory));
    let sid = open(&r);
    let sub = submit(&r, &sid, "usetool please");
    let rid = sub["payload"]["request_id"].as_str().unwrap().to_string();
    let approval = wait_for_event(&r, |event| {
        event.event_type == "chat.tool_approval" && event.payload["kind"] == json!("approval")
    });
    assert_eq!(approval.payload["kind"], json!("approval"));
    assert!(
        !r.chat.approvals().answer("some-other-session", &rid, true),
        "other sessions cannot approve"
    );
    assert!(r.chat.approvals().answer(&sid, &rid, true));
    let ev = events_until(&r, 1);
    assert_eq!(ev.last().unwrap().1["content"], json!("tool said:approved"));
    assert_eq!(saved(&r).last().unwrap().1, "tool said:approved");
}

#[test]
fn cancel_while_waiting_for_approval_declines_the_tool() {
    let r = rig(4);
    r.chat.set_tools(Arc::new(AskFactory));
    let sid = open(&r);
    let sub = submit(&r, &sid, "usetool please");
    let rid = sub["payload"]["request_id"].as_str().unwrap().to_string();
    let approval = wait_for_event(&r, |event| {
        event.event_type == "chat.tool_approval" && event.payload["kind"] == json!("approval")
    });
    assert_eq!(approval.payload["kind"], json!("approval"));
    let c = call(
        &r,
        "chat.cancel_request",
        Some("kira"),
        json!({"request_id": rid}),
    );
    assert!(c.get("error").is_none() || c["payload"].is_object(), "{c}");
    let ev = events_until(&r, 1);
    assert_eq!(ev.last().unwrap().0, "request_cancelled");
}

#[test]
fn provider_panic_is_one_terminal_and_the_session_queue_keeps_working() {
    let r = rig(4);
    let sid = open(&r);
    submit(&r, &sid, "panic now");
    let first = events_until(&r, 1);
    let terminals: Vec<_> = first
        .iter()
        .filter(|e| {
            matches!(
                e.0,
                "request_completed" | "request_failed" | "request_cancelled"
            )
        })
        .collect();
    assert_eq!(terminals.len(), 1, "{first:?}");
    assert_eq!(terminals[0].0, "request_failed", "{first:?}");
    // The Runtime is still usable and the session is not wedged.
    submit(&r, &sid, "after");
    let second = events_until(&r, 1);
    assert_eq!(
        second.iter().filter(|e| e.0 == "request_completed").count(),
        1,
        "{second:?}"
    );
}

#[test]
fn many_queued_turns_each_end_in_exactly_one_terminal_in_order() {
    let r = rig(8);
    let sid = open(&r);
    for i in 0..6 {
        let ack = submit(&r, &sid, &format!("turn{i}"));
        assert_eq!(ack["ok"], json!(true), "{ack}");
    }
    let ev = events_until(&r, 6);
    let terms: Vec<_> = ev
        .iter()
        .filter(|e| {
            matches!(
                e.0,
                "request_completed" | "request_failed" | "request_cancelled"
            )
        })
        .collect();
    assert_eq!(terms.len(), 6, "{ev:?}");
    assert!(terms.iter().all(|e| e.0 == "request_completed"), "{ev:?}");
    let ids: std::collections::HashSet<_> = terms
        .iter()
        .map(|e| e.1["request_id"].to_string())
        .collect();
    assert_eq!(ids.len(), 6, "duplicate terminal for one request");
}

#[test]
fn rapid_back_to_back_submits_never_strand_a_queued_turn() {
    // BUG-051: a fast first turn can finish between queue registration and job insertion of the
    // second. Every submitted request must still reach exactly one terminal event.
    for round in 0..25 {
        let r = rig(8);
        let sid = open(&r);
        for i in 0..3 {
            let ack = submit(&r, &sid, &format!("r{round}-t{i}"));
            assert_eq!(ack["ok"], json!(true), "{ack}");
        }
        let ev = events_until(&r, 3);
        let terms = ev
            .iter()
            .filter(|e| {
                matches!(
                    e.0,
                    "request_completed" | "request_failed" | "request_cancelled"
                )
            })
            .count();
        assert_eq!(terms, 3, "round {round}: {ev:?}");
    }
}

#[test]
fn bug_051_job_is_findable_the_instant_the_queue_registers_a_request() {
    // Deterministic form of the race: the hook runs exactly in the old window (after the queue
    // accepted the request, before the job was inserted) and checks a worker could find the job.
    let r = rig(8);
    let sid = open(&r);
    let seen = Arc::new(std::sync::Mutex::new(Vec::new()));
    let log = seen.clone();
    r.chat.set_after_submit_hook(Some(Arc::new(move |svc, rid| {
        log.lock().unwrap().push(svc.has_parked_job(rid));
    })));
    for i in 0..3 {
        let ack = submit(&r, &sid, &format!("det-{i}"));
        assert_eq!(ack["ok"], json!(true), "{ack}");
    }
    r.chat.set_after_submit_hook(None);
    assert_eq!(*seen.lock().unwrap(), vec![true, true, true]);
    let ev = events_until(&r, 3);
    let terms = ev
        .iter()
        .filter(|e| {
            matches!(
                e.0,
                "request_completed" | "request_failed" | "request_cancelled"
            )
        })
        .count();
    assert_eq!(terms, 3, "{ev:?}");
}

#[test]
fn tool_outcomes_of_a_chat_turn_reach_the_self_model() {
    use kira_app::memory_emotion::MemoryEmotionServices;
    use kira_emotional_engine::CharacterProfile as EmotionProfile;
    let r = rig(4);
    let root = tempfile::tempdir().unwrap();
    let kira = kira_core::CharacterId::new("kira").unwrap();
    let emotion_directory = root.path().join("emotion");
    let checkpoint_store = Arc::new(
        kira_host::emotion_sqlite_store::EmotionSqliteCheckpointStore::new(
            emotion_directory.clone(),
        ),
    );
    let services = MemoryEmotionServices::new(
        checkpoint_store,
        emotion_directory,
        root.path().join("memory"),
        vec![EmotionProfile {
            id: kira.clone(),
            display_name: "AOne".to_owned(),
            identity_version: 1,
            baseline_traits: kira_emotional_engine::learning::DEFAULT_BASELINE
                .iter()
                .map(|(name, value)| ((*name).to_owned(), *value))
                .collect(),
        }],
        Arc::new(kira_core::kernel::ManualClock::new(1_800_000_000)),
    )
    .unwrap();
    let (builder, emotion, _memory) = services.register_into(kira_app::RuntimeBuilder::new());
    let mut emotion_runtime = builder.build().unwrap();
    emotion_runtime.start().unwrap();
    r.chat.attach_emotion(emotion.clone()).unwrap();
    assert!(
        r.chat.attach_emotion(emotion.clone()).is_err(),
        "attached once"
    );

    let before = emotion.view(&kira).unwrap();
    let before_seen = format!(
        "{:?}{:?}{:?}",
        before.verified_capabilities, before.inferred_capabilities, before.unknown_capabilities
    );
    assert!(!before_seen.contains("\"ask\""), "{before_seen}");
    r.chat.set_tools(Arc::new(AskFactory));
    let sid = open(&r);
    let sub = submit(&r, &sid, "usetool please");
    let rid = sub["payload"]["request_id"].as_str().unwrap().to_string();
    wait_for_event(&r, |event| {
        event.event_type == "chat.tool_approval" && event.payload["kind"] == json!("approval")
    });
    assert!(r.chat.approvals().answer(&sid, &rid, true));
    events_until(&r, 1);

    let view = emotion.view(&kira).unwrap();
    let seen = format!(
        "{:?}{:?}{:?}",
        view.verified_capabilities, view.inferred_capabilities, view.unknown_capabilities
    );
    assert!(
        seen.contains("\"ask\""),
        "tool outcome missing from the Self-Model: {seen}"
    );
    emotion_runtime.shutdown();
}

#[test]
fn chat_turn_records_user_and_reply_emotions_in_the_self_model() {
    use kira_app::memory_emotion::MemoryEmotionServices;
    use kira_emotional_engine::CharacterProfile as EmotionProfile;
    let r = rig(4);
    let root = tempfile::tempdir().unwrap();
    let kira = kira_core::CharacterId::new("kira").unwrap();
    let emotion_directory = root.path().join("emotion");
    let checkpoint_store = Arc::new(
        kira_host::emotion_sqlite_store::EmotionSqliteCheckpointStore::new(
            emotion_directory.clone(),
        ),
    );
    let services = MemoryEmotionServices::new(
        checkpoint_store,
        emotion_directory,
        root.path().join("memory"),
        vec![EmotionProfile {
            id: kira.clone(),
            display_name: "AOne".to_owned(),
            identity_version: 1,
            baseline_traits: kira_emotional_engine::learning::DEFAULT_BASELINE
                .iter()
                .map(|(name, value)| ((*name).to_owned(), *value))
                .collect(),
        }],
        Arc::new(kira_core::kernel::ManualClock::new(1_800_000_000)),
    )
    .unwrap();
    let (builder, emotion, _memory) = services.register_into(kira_app::RuntimeBuilder::new());
    let mut emotion_runtime = builder.build().unwrap();
    emotion_runtime.start().unwrap();
    r.chat.attach_emotion(emotion.clone()).unwrap();

    let happy_level = |view: &kira_emotional_engine::SelfAwarenessView| -> f64 {
        let state: Value = serde_json::from_str(&view.emotional_state_json).unwrap();
        state
            .get("emotions")
            .and_then(|emotions| emotions.get("happy"))
            .and_then(Value::as_f64)
            .unwrap_or(0.0)
    };
    let before = emotion.view(&kira).unwrap();
    let sid = open(&r);
    let sub = submit(&r, &sid, "I am so stressed right now, emote please");
    assert_eq!(sub["ok"], true, "{sub}");
    let events = events_until(&r, 1);
    assert!(
        events.iter().any(|(kind, _)| *kind == "request_completed"),
        "{events:?}"
    );
    let after = emotion.view(&kira).unwrap();
    assert!(
        after.memory_count > before.memory_count,
        "user interaction memory was not recorded: {} -> {}",
        before.memory_count,
        after.memory_count
    );
    assert!(
        happy_level(&after) > happy_level(&before),
        "reply emotion was not recorded: {} -> {}",
        before.emotional_state_json,
        after.emotional_state_json
    );
    emotion_runtime.shutdown();
}

#[test]
fn only_voice_submissions_claim_the_voice_turn_clock() {
    let r = rig(2);
    let sid = open(&r);
    let claims = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let counter = Arc::clone(&claims);
    r.chat.set_voice_turn_clock(Arc::new(move || {
        counter.fetch_add(1, Ordering::SeqCst);
        let now = Instant::now();
        Some((now, now))
    }));
    submit(&r, &sid, "typed");
    events_until(&r, 1);
    assert_eq!(claims.load(Ordering::SeqCst), 0);
    let response = call(
        &r,
        "chat.submit_message",
        None,
        json!({"session_id": sid, "character_id": "kira", "text": "spoken", "voice": true}),
    );
    assert_eq!(response["ok"], json!(true), "{response}");
    events_until(&r, 1);
    assert_eq!(claims.load(Ordering::SeqCst), 1);
}
