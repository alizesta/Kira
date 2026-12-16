use kira_app::cancel::RequestRegistry;
use kira_app::character_profiles::*;
use kira_host::character_profile_store::{FileSystemProfileDataCleaner, JsonFileCharacterProfileRepository};
use kira_app::session::*;
use kira_core::kernel::RequestId;
use kira_host::identity::register;
use kira_ipc::dispatch::Dispatcher;
use kira_ipc::schema::Registry;
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::sync::Arc;

struct NoCancel;
impl SessionRequestCanceller for NoCancel {
    fn cancel_requests(&self, _: &[RequestId]) {}
}

struct Rig {
    d: Dispatcher,
    sessions: SessionHandle,
    reg: Arc<RequestRegistry>,
    _rt: kira_app::Runtime,
    _dir: tempfile::TempDir,
}

fn rig() -> Rig {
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
            extra: BTreeMap::new(),
        },
        None,
    );
    let profiles = svc.handle();
    let ssvc = SessionRuntimeService::new(profiles.clone(), Arc::new(NoCancel));
    let sessions = ssvc.handle();
    let mut rt = kira_app::RuntimeBuilder::new()
        .register(ssvc)
        .register(svc)
        .build()
        .unwrap();
    rt.start().unwrap();
    profiles.with(|p| p.create("Ren", "custom")).unwrap();
    // sessions registered the new profile only at recovery; reopen via coordinator-less path
    let reg = Arc::new(RequestRegistry::new(8));
    let mut d = Dispatcher::new(Registry::load().unwrap());
    register(&mut d, profiles, sessions.clone(), reg.clone()).unwrap();
    Rig {
        d,
        sessions,
        reg,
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

fn ok(v: &Value) -> &Value {
    assert_eq!(v["ok"], json!(true), "{v}");
    &v["payload"]
}

#[test]
fn character_list_get_and_set_active() {
    let r = rig();
    let list = call(&r, "character.list", None, json!({}));
    let names: Vec<&str> = ok(&list)["characters"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|c| c["name"].as_str())
        .collect();
    assert!(names.contains(&"Kira") && names.contains(&"Ren"));
    let got = call(&r, "character.get", None, json!({"character_id": "kira"}));
    assert_eq!(ok(&got)["built_in"], json!(true));
    assert_eq!(
        call(&r, "character.get", None, json!({"character_id": "ghost"}))["error"]["code"],
        json!("invalid_argument")
    );
    let ren_id = ok(&list)["characters"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["name"] == "Ren")
        .unwrap()["id"]
        .as_str()
        .unwrap()
        .to_string();
    let set = call(
        &r,
        "character.set_active",
        None,
        json!({"character_id": ren_id}),
    );
    assert_eq!(ok(&set)["active"], json!(true));
}

#[test]
fn session_lifecycle_and_one_session_per_character() {
    let r = rig();
    let made = call(&r, "session.create", None, json!({"character_id": "kira"}));
    let sid = ok(&made)["session_id"].as_str().unwrap().to_string();
    assert_eq!(
        call(&r, "session.create", None, json!({"character_id": "kira"}))["error"]["code"],
        json!("invalid_argument")
    );
    assert_eq!(
        call(&r, "session.create", None, json!({"character_id": "ghost"}))["ok"],
        json!(false)
    );
    let list = call(&r, "session.list", None, json!({}));
    assert_eq!(ok(&list)["sessions"].as_array().unwrap().len(), 1);
    let act = call(
        &r,
        "session.activate",
        None,
        json!({"session_id": sid, "character_id": "kira", "conversation_id": "c1"}),
    );
    assert_eq!(ok(&act)["conversation_id"], json!("c1"));
    assert_eq!(
        ok(&call(&r, "session.list", None, json!({})))["focused"],
        json!(sid)
    );
    // another character cannot touch this session
    assert_eq!(
        call(
            &r,
            "session.activate",
            None,
            json!({"session_id": sid, "character_id": "ghost"})
        )["ok"],
        json!(false)
    );
    assert_eq!(
        call(
            &r,
            "session.close",
            None,
            json!({"session_id": sid, "character_id": "ghost"})
        )["ok"],
        json!(false)
    );
    let closed = call(
        &r,
        "session.close",
        None,
        json!({"session_id": sid, "character_id": "kira"}),
    );
    assert_eq!(ok(&closed)["closed"], json!(true));
    assert_eq!(
        ok(&call(&r, "session.list", None, json!({})))["sessions"]
            .as_array()
            .unwrap()
            .len(),
        0
    );
}

#[test]
fn closing_a_session_cancels_only_its_requests() {
    let r = rig();
    let made = call(&r, "session.create", None, json!({"character_id": "kira"}));
    let sid = ok(&made)["session_id"].as_str().unwrap().to_string();
    let scope = r
        .sessions
        .authorize(&SessionContext {
            character: kira_core::CharacterId::new("kira".to_string()).unwrap(),
            session: kira_core::kernel::SessionId::new(sid.clone()).unwrap(),
            conversation: None,
        })
        .unwrap();
    let mine = RequestId::new("req-mine".to_string()).unwrap();
    let other = RequestId::new("req-other".to_string()).unwrap();
    let t_mine = r.reg.begin(mine.clone(), None).unwrap();
    let t_other = r.reg.begin(other, None).unwrap();
    r.sessions.track_request(&scope, mine).unwrap();
    let closed = call(
        &r,
        "session.close",
        None,
        json!({"session_id": sid, "character_id": "kira"}),
    );
    assert_eq!(ok(&closed)["cancelled_requests"], json!(1));
    assert!(t_mine.is_cancelled() && !t_other.is_cancelled());
}

#[test]
fn cancel_request_needs_scope_and_ownership() {
    let r = rig();
    let made = call(&r, "session.create", None, json!({"character_id": "kira"}));
    let sid = ok(&made)["session_id"].as_str().unwrap().to_string();
    let scope = SessionContext {
        character: kira_core::CharacterId::new("kira".to_string()).unwrap(),
        session: kira_core::kernel::SessionId::new(sid).unwrap(),
        conversation: None,
    };
    let rid = RequestId::new("req-1".to_string()).unwrap();
    let token = r.reg.begin(rid.clone(), None).unwrap();
    r.sessions.track_request(&scope, rid).unwrap();
    // no scope → rejected; wrong scope → indistinguishable from unknown
    assert_eq!(
        call(
            &r,
            "chat.cancel_request",
            None,
            json!({"request_id": "req-1"})
        )["ok"],
        json!(false)
    );
    assert_eq!(
        call(
            &r,
            "chat.cancel_request",
            Some("ren"),
            json!({"request_id": "req-1"})
        )["error"]["code"],
        json!("invalid_argument")
    );
    assert!(!token.is_cancelled());
    let done = call(
        &r,
        "chat.cancel_request",
        Some("kira"),
        json!({"request_id": "req-1"}),
    );
    assert_eq!(ok(&done)["cancel_requested"], json!(true));
    assert!(token.is_cancelled());
    assert_eq!(
        call(
            &r,
            "chat.cancel_request",
            Some("kira"),
            json!({"request_id": "nope"})
        )["ok"],
        json!(false)
    );
}

#[test]
fn registering_outside_the_contract_still_fails() {
    let r = rig();
    assert_eq!(r.d.unimplemented().len(), Registry::load().unwrap().command_names().count() - 14);
}
