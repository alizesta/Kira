#![cfg(feature = "capability")]
use kira_capability::authorize::{AuthContext, Authorizer, Decision};
use kira_capability::broker::{ExecutionBroker, Status};
use kira_capability::catalogue::Catalogue;
use kira_core::kernel::SystemMonotonic;
use kira_research::fetch::{BodyStream, ChunkEvent, HopRequest, HopResponse, HttpTransport, TransportError};
use kira_research::privacy::KnownSecrets;
use kira_research::resolver::{HostResolver, PeerEvidence, ResolveError};
use kira_research::web_fetch::{register, WebFetchAdapter, BACKEND};
use std::net::IpAddr;
use std::sync::atomic::AtomicBool;
use std::sync::Arc;
use std::time::Duration;

struct Body(Option<Vec<u8>>);
impl BodyStream for Body {
    fn next_chunk(&mut self, _: Duration) -> Result<ChunkEvent, TransportError> {
        Ok(self.0.take().map_or(ChunkEvent::End, ChunkEvent::Data))
    }
    fn close(&mut self) {}
}
struct Net;
impl HttpTransport for Net {
    fn get(&self, _: &HopRequest) -> Result<HopResponse, TransportError> {
        Ok(HopResponse {
            status: 200,
            location: None,
            content_type: Some("text/html".into()),
            content_length: None,
            encoding: Some("utf-8".into()),
            peer: PeerEvidence::Direct("93.184.216.34".parse().unwrap()),
            body: Box::new(Body(Some(b"<p>hello page</p>".to_vec()))),
        })
    }
}
struct Dns;
impl HostResolver for Dns {
    fn resolve(&self, _: &str, _: u16) -> Result<Vec<IpAddr>, ResolveError> {
        Ok(vec!["93.184.216.34".parse().unwrap()])
    }
}

#[test]
fn only_user_or_session_urls_are_fetched_and_the_result_taints_the_turn() {
    let mut cat = Catalogue::new();
    register(&mut cat).unwrap();
    let auth = Authorizer::new(cat, 1);
    let adapter = Arc::new(WebFetchAdapter::new(
        Arc::new(Net),
        Arc::new(Dns),
        Arc::new(SystemMonotonic::new()),
        KnownSecrets::new(["sk-secret-value-123"]),
    ));
    let mut broker = ExecutionBroker::new(Arc::new(SystemMonotonic::new()));
    assert!(broker.register(BACKEND, adapter.clone()));
    let ctx = AuthContext {
        character_id: "kira".into(),
        session_id: "s".into(),
        run_id: "r".into(),
        workspace: None,
        user_text: "read https://example.com/a".into(),
    };
    adapter.begin_turn(&ctx.user_text);
    let cancel = AtomicBool::new(false);
    let run = |url: &str| {
        let args = serde_json::json!({ "url": url }).as_object().cloned().unwrap();
        match auth.authorize(&ctx, "web.fetch", &args) {
            Decision::Allow(a) => {
                let r = broker.execute(&a, &cancel);
                auth.record_result(&a, r.status == Status::Ok);
                r
            }
            other => panic!("{other:?}"),
        }
    };
    let ok = run("https://example.com/a");
    assert_eq!(ok.status, Status::Ok, "{}", ok.text);
    assert!(ok.text.contains("hello page"));
    assert!(auth.is_tainted("s"));
    // an address the page or model invented is refused; so is a secret-bearing one
    assert_eq!(run("https://evil.example/x").status, Status::Error);
    adapter.note_known(["https://example.org/found"]);
    assert_eq!(run("https://example.org/found").status, Status::Ok);
    assert_eq!(run("https://example.com/a?k=sk-secret-value-123").status, Status::Error);
}
