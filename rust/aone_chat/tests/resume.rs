//! A stream cut after text was already shown is continued on the next route, not failed.
use aone_chat::context::Message;
use aone_chat::gateway::*;
use aone_chat::retry::*;
use aone_chat::route::*;
use aone_chat::state::*;
use aone_core::kernel::ManualClock;
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};
use std::time::Duration;

fn route(id: &str, provider: &str) -> Route {
    Route {
        minimal_thinking: false,
        id: id.into(),
        provider: provider.into(),
        model: "m".into(),
        kind: Kind::Cloud,
        is_google: provider == "google",
        supports_vision: false,
        vision_enabled: false,
    }
}

fn plan() -> Vec<Route> {
    vec![route("a", "google"), route("b", "openai")]
}

fn request(messages: Vec<Message>) -> ModelRequest {
    ModelRequest {
        minimal_thinking: false,
        system_prompt: "s".into(),
        messages,
        replay_policy: ReplayPolicy::Never,
        timeout: Duration::from_secs(5),
    }
}

fn gateway(p: Arc<dyn ModelProvider>) -> ModelGateway {
    ModelGateway::new(
        p,
        Arc::new(ProviderRuntimeState::new()),
        Arc::new(ManualClock::new(0)),
        GatewayConfig::default(),
    )
}

/// Route "a" emits "par" and is cut; route "b" records what it was asked and emits "tial".
struct CutThenFinish {
    seen: Mutex<Vec<String>>,
    b_cut_too: bool,
}

impl ModelProvider for CutThenFinish {
    fn stream(
        &self,
        route: &Route,
        q: &ModelRequest,
        _: &AtomicBool,
        emit: &mut dyn FnMut(&str),
    ) -> Result<String, ProviderError> {
        if route.id == "a" {
            emit("par");
            return Err(ProviderError::new("stream_incomplete", "cut", true));
        }
        let last = q.messages.last().map(|m| m.content.clone()).unwrap_or_default();
        self.seen.lock().unwrap().push(last);
        emit("tial");
        if self.b_cut_too {
            return Err(ProviderError::new("stream_broken", "cut again", true));
        }
        Ok("tial".into())
    }
}

#[test]
fn interrupted_stream_continues_on_the_next_route_without_losing_text() {
    let p = Arc::new(CutThenFinish {
        seen: Mutex::new(vec![]),
        b_cut_too: false,
    });
    let mut got = String::new();
    let (o, att) = gateway(p.clone()).run(
        &plan(),
        &request(vec![Message::new("user", "hi")]),
        &AtomicBool::new(false),
        &mut |c| got.push_str(c),
    );
    assert_eq!(
        o,
        Outcome::Completed {
            route_id: "b".into(),
            text: "partial".into()
        }
    );
    assert_eq!(got, "partial");
    assert_eq!(att[0].result, "resume_after_partial_output");
    let seen = p.seen.lock().unwrap();
    assert!(seen[0].starts_with("hi"));
    assert!(seen[0].contains("<partial_reply>par</partial_reply>"));
}

#[test]
fn continuation_note_becomes_a_user_message_when_there_is_none() {
    let p = Arc::new(CutThenFinish {
        seen: Mutex::new(vec![]),
        b_cut_too: false,
    });
    let (o, _) = gateway(p.clone()).run(
        &plan(),
        &request(vec![]),
        &AtomicBool::new(false),
        &mut |_| {},
    );
    assert!(matches!(o, Outcome::Completed { ref text, .. } if text == "partial"));
    assert!(p.seen.lock().unwrap()[0].contains("<partial_reply>par</partial_reply>"));
}

#[test]
fn when_every_route_is_cut_the_shown_text_is_kept_in_the_failure() {
    let p = Arc::new(CutThenFinish {
        seen: Mutex::new(vec![]),
        b_cut_too: true,
    });
    let mut got = String::new();
    let (o, att) = gateway(p).run(
        &plan(),
        &request(vec![Message::new("user", "hi")]),
        &AtomicBool::new(false),
        &mut |c| got.push_str(c),
    );
    match o {
        Outcome::Failed { error, partial } => {
            assert_eq!(error.kind, "stream_broken");
            assert_eq!(partial, "partial");
        }
        other => panic!("unexpected {other:?}"),
    }
    assert_eq!(got, "partial");
    assert_eq!(att.len(), 2);
}

#[test]
fn permanent_failures_after_partial_text_still_end_the_turn() {
    struct Blocked;
    impl ModelProvider for Blocked {
        fn stream(
            &self,
            _: &Route,
            _: &ModelRequest,
            _: &AtomicBool,
            emit: &mut dyn FnMut(&str),
        ) -> Result<String, ProviderError> {
            emit("par");
            Err(ProviderError::new("blocked", "policy", false))
        }
    }
    let (o, att) = gateway(Arc::new(Blocked)).run(
        &plan(),
        &request(vec![Message::new("user", "hi")]),
        &AtomicBool::new(false),
        &mut |_| {},
    );
    assert!(matches!(o, Outcome::Failed { ref partial, .. } if partial == "par"));
    assert_eq!(att.len(), 1);
}
