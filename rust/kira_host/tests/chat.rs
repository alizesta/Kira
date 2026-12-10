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
use kira_host::chat::*;
use kira_ipc::dispatch::Dispatcher;
use kira_ipc::schema::Registry;
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

#[derive(Default)]
struct Mem(Mutex<Vec<(String, String, String, String)>>);
impl ChatStore for Mem {
    fn append(&self, c: &str, conv: &str, role: &str, text: &str) -> Result<u64, String> {
        let mut g = self.0.lock().unwrap();
        g.push((c.into(), conv.into(), role.into(), text.into()));
        Ok(g.len() as u64)
    }
    fn recent(&self, c: &str, conv: &str, n: usize) -> Result<Vec<Message>, String> {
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
        if last.starts_with("fail") {
            return Err(ProviderError::new("auth", "x", false));
        }
        if last.starts_with("claim-name") {
            emit("Your name is Alex.");
            return Ok("Your name is Alex.".into());
        }
        emit("echo:");
        if last.starts_with("block") {
            let t = Instant::now();
            while !cancel.load(Ordering::SeqCst) && t.elapsed() < Duration::from_secs(5) {
                std::thread::sleep(Duration::from_millis(5));
            }
            return Ok(String::new());
        }
        emit(&last);
        Ok(format!("echo:{last}"))
    }
}

struct Rig {
    d: Dispatcher,
    sub: Subscription<HostEvent>,
    store: Arc<Mem>,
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
            name: "Kira".into(),
            description: "d".into(),
            notes: String::new(),
            system_prompt: "p".into(),
            traits: BTreeMap::new(),
            built_in: true,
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

fn events_until(r: &Rig, terminals: usize) -> Vec<(&'static str, Value)> {
    let mut got = Vec::new();
    let mut seen = 0;
    let t = Instant::now();
    while seen < terminals && t.elapsed() < Duration::from_secs(10) {
        match r.sub.try_next() {
            Some(Delivery::Event { event, .. }) => {
                if matches!(
                    event.event_type,
                    "request_completed" | "request_failed" | "request_cancelled"
                ) {
                    seen += 1;
                }
                got.push((event.event_type, event.payload));
            }
            Some(Delivery::Lagged { .. }) => panic!("lagged"),
            None => std::thread::sleep(Duration::from_millis(5)),
        }
    }
    got
}

fn kinds(e: &[(&'static str, Value)]) -> Vec<&'static str> {
    e.iter().map(|x| x.0).collect()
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
    std::thread::sleep(Duration::from_millis(50));
    assert!(r.sub.try_next().is_none(), "no event after the terminal");
}


#[test]
fn rust_chat_persists_character_scoped_brain_review_after_assistant_message() {
    let r = rig(2);
    let sid = open(&r);
    let response = submit(&r, &sid, "claim-name please");
    assert_eq!(response["payload"]["status"], json!("dispatched"), "{response}");
    let events = events_until(&r, 1);
    assert_eq!(events.last().unwrap().0, "request_completed");
    assert_eq!(events.last().unwrap().1["content"], json!("Your name is Alex."));

    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|duration| duration.as_secs_f64())
        .unwrap_or(0.0);
    let state = BrainStateRepository::new_shadow(r._dir.path())
        .load(kira_core::CharacterId::new("kira".to_string()).unwrap(), now)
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
fn per_session_fifo_queues_and_bounds() {
    let r = rig(1);
    let sid = open(&r);
    assert_eq!(
        submit(&r, &sid, "block")["payload"]["status"],
        json!("dispatched")
    );
    let queued = submit(&r, &sid, "second");
    assert_eq!(queued["payload"]["status"], json!("queued"));
    assert_eq!(
        submit(&r, &sid, "third")["error"]["code"],
        json!("rate_limited")
    );
    let first = RequestId::new("req-1".to_string()).unwrap();
    std::thread::sleep(Duration::from_millis(50));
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
    std::thread::sleep(Duration::from_millis(50));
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
