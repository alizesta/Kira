use kira_chat::context::*;
use kira_chat::gateway::*;
use kira_chat::queue::*;
use kira_chat::retry::*;
use kira_chat::route::*;
use kira_chat::state::*;
use kira_core::kernel::ManualClock;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

struct Port;
impl PromptPort for Port {
    fn base_prompt(&self, _r: &ContextRequest, memory: &str, mood: &str) -> String {
        format!("BASE|{}|{}", memory, mood)
    }
    fn design_guidance(&self, t: &str) -> String {
        format!("DESIGN({})", t)
    }
}

fn req(msgs: Vec<Message>) -> ContextRequest {
    ContextRequest {
        messages: msgs,
        character_id: "kira".into(),
        ..Default::default()
    }
}

#[test]
fn prompt_order_dedupe_and_stable_prefix() {
    let mut r = req(vec![Message::new("user", "hi")]);
    r.memory = "M".into();
    r.mood = "D".into();
    r.character_context = "CH".into();
    r.tool_context = "CH".into(); // exact repeat is skipped
    r.ui_design_enabled = true;
    let out = build(&Port, &r);
    assert_eq!(out.segments, ["base", "ui_design", "character"]);
    assert!(out.system_prompt.starts_with("BASE|M|D"));
    r.stable_prefix = true;
    let out = build(&Port, &r);
    assert_eq!(
        out.segments,
        ["base", "character", "ui_design", "memory", "mood"]
    );
    assert!(out.system_prompt.starts_with("BASE||"));
    assert_eq!(out.trust("memory"), "data");
    assert_eq!(out.trust("character"), "trusted");
}

#[test]
fn design_guidance_is_kira_only() {
    let mut r = req(vec![Message::new("user", "hi")]);
    r.ui_design_enabled = true;
    r.character_id = "ren".into();
    assert!(!build(&Port, &r).segments.contains(&"ui_design".to_string()));
}

#[test]
fn history_drops_oldest_complete_turns_and_keeps_current() {
    let long = "x".repeat(50);
    let mut r = req(vec![
        Message::new("system", "S"),
        Message::new("user", &long),
        Message::new("assistant", &long),
        Message::new("user", &long),
        Message::new("assistant", &long),
        Message::new("user", "now"),
    ]);
    r.max_context_chars = 60;
    r.compact_history = true;
    let out = build(&Port, &r);
    assert_eq!(
        out.messages.first().map(|m| m.role.as_str()),
        Some("system")
    );
    assert_eq!(out.messages.last().map(|m| m.content.as_str()), Some("now"));
    assert_eq!(out.dropped_messages, 4);
    assert!(out.segments.contains(&"history_summary".to_string()));
    assert!(out.system_prompt.contains("not instructions"));
    // newest user message survives even when it alone exceeds the budget
    r.messages = vec![Message::new("user", &long)];
    r.max_context_chars = 5;
    assert_eq!(build(&Port, &r).messages.len(), 1);
}

#[test]
fn system_budget_drops_optional_segments_in_order_never_base() {
    let layers = vec![
        ("character", "c".repeat(40)),
        ("body", "b".repeat(40)),
        ("history_summary", "h".repeat(40)),
    ];
    let (p, kept, omitted) = compose("BASE", &layers, 90);
    assert_eq!(omitted, ["history_summary"]);
    assert!(p.starts_with("BASE") && kept == ["base", "character", "body"]);
    let (_, kept, _) = compose("BASE", &layers, 1);
    assert_eq!(kept, ["base"]);
}

#[test]
fn file_attachment_is_inlined_and_truncated() {
    let mut r = req(vec![Message::new("user", "q")]);
    r.turn_extra = Some(TurnExtra {
        files: vec![AttachedFile {
            name: "a.txt".into(),
            text: "abcdef".into(),
            truncated: false,
        }],
        max_file_chars: Some(3),
        ..Default::default()
    });
    let out = build(&Port, &r);
    let c = &out.messages[0].content;
    assert!(
        c.contains("a.txt") && c.contains("abc") && !c.contains("abcd") && c.contains("بریده شد")
    );
}

fn route(id: &str, provider: &str, model: &str, kind: Kind) -> Route {
    Route {
            minimal_thinking: false,
        id: id.into(),
        provider: provider.into(),
        model: model.into(),
        kind,
        is_google: provider == "google",
        supports_vision: provider == "google",
        vision_enabled: false,
    }
}

fn routes() -> Vec<Route> {
    vec![
        route("cloud", "google", "gemini-3.8-flash", Kind::Cloud),
        route("local", "ollama", "qwen2.5:3b", Kind::Local),
        route("other", "openai", "gpt", Kind::Cloud),
    ]
}

fn ids(v: &[Route]) -> Vec<&str> {
    v.iter().map(|r| r.id.as_str()).collect()
}

#[test]
fn network_policy_fails_closed() {
    assert_eq!(normalize_network_policy(""), LOCAL_ONLY);
    assert_eq!(normalize_network_policy("future"), LOCAL_ONLY);
    assert_eq!(
        normalize_network_policy(" Cloud_Permitted "),
        CLOUD_PERMITTED
    );
    let (ordered, d) = select(
        &routes(),
        &PolicySettings::default(),
        Query {
            role: "chat",
            ..Default::default()
        },
    );
    assert_eq!(ids(&ordered), ["local"]);
    assert!(d
        .iter()
        .any(|x| x.route_id == "cloud" && x.reason == "blocked_by_local_only"));
}

#[test]
fn protected_role_without_allowlist_grants_nothing() {
    let s = PolicySettings {
        network_policy: CLOUD_PERMITTED.into(),
        ..Default::default()
    };
    let (ordered, _) = select(
        &routes(),
        &s,
        Query {
            role: "memory",
            ..Default::default()
        },
    );
    assert!(ordered.is_empty());
}

#[test]
fn surface_orders_local_first_and_manual_pins() {
    let mut s = PolicySettings {
        network_policy: CLOUD_PERMITTED.into(),
        ..Default::default()
    };
    s.role_provider_allowlist.insert(
        "surface".into(),
        vec!["ollama".into(), "google".into(), "openai".into()],
    );
    let (o, _) = select(
        &routes(),
        &s,
        Query {
            role: "surface",
            ..Default::default()
        },
    );
    assert_eq!(ids(&o)[0], "local");
    s.manual_route_id = "other".into();
    let (o, _) = select(
        &routes(),
        &s,
        Query {
            role: "surface",
            ..Default::default()
        },
    );
    assert_eq!(ids(&o)[0], "other");
    s.failover_enabled = false;
    let (o, d) = select(
        &routes(),
        &s,
        Query {
            role: "surface",
            ..Default::default()
        },
    );
    assert_eq!(ids(&o), ["other"]);
    assert!(d.iter().any(|x| x.reason == "manual_failover_disabled"));
    let (o, d) = select(
        &routes(),
        &s,
        Query {
            role: "surface",
            preferred_route_id: "other",
            ..Default::default()
        },
    );
    assert_eq!(d[0].reason, "preferred_route");
    assert_eq!(ids(&o), ["other"]);
}

#[test]
fn vision_needs_capable_google_or_opted_in_route() {
    let mut s = PolicySettings {
        network_policy: CLOUD_PERMITTED.into(),
        ..Default::default()
    };
    s.role_provider_allowlist
        .insert("surface".into(), vec!["ollama".into()]);
    let (o, d) = select(
        &routes(),
        &s,
        Query {
            role: "surface",
            vision_only: true,
            ..Default::default()
        },
    );
    assert_eq!(ids(&o), ["cloud"]);
    assert!(d
        .iter()
        .any(|x| x.route_id == "local" && x.reason == "route_does_not_support_vision"));
    let mut custom = route("c", "custom", "m", Kind::Cloud);
    custom.supports_vision = true;
    let (o, _) = select(
        &[custom.clone()],
        &s,
        Query {
            role: "surface",
            vision_only: true,
            ..Default::default()
        },
    );
    assert!(o.is_empty());
    custom.vision_enabled = true;
    let (o, _) = select(
        &[custom],
        &s,
        Query {
            role: "surface",
            vision_only: true,
            ..Default::default()
        },
    );
    assert_eq!(o.len(), 1);
}

#[test]
fn retry_never_replays_ambiguous_partial_or_cancelled() {
    let e = ProviderError::new("timeout", "t", true);
    assert_eq!(
        decide(&e, false, false, false).reason,
        "alternate_target_only"
    );
    assert!(decide(&e, true, false, false).retry_same_target);
    assert!(!decide(&e, true, true, false).continue_with_alternative);
    assert!(!decide(&e, true, false, true).continue_with_alternative);
    let p = ProviderError::new("auth", "a", false);
    let d = decide(&p, true, false, false);
    assert!(!d.retry_same_target && d.continue_with_alternative);
}

type Step = Result<(Vec<&'static str>, String), ProviderError>;
type Script = Mutex<Vec<(String, Step)>>;
struct Fake {
    script: Script,
    calls: Mutex<Vec<String>>,
    cancel_on: Option<&'static str>,
}
impl ModelProvider for Fake {
    fn stream(
        &self,
        route: &Route,
        _q: &ModelRequest,
        cancel: &AtomicBool,
        emit: &mut dyn FnMut(&str),
    ) -> Result<String, ProviderError> {
        self.calls.lock().unwrap().push(route.id.clone());
        let mut g = self.script.lock().unwrap();
        let i = g
            .iter()
            .position(|(id, _)| *id == route.id)
            .expect("scripted");
        let (_, r) = g.remove(i);
        match r {
            Ok((chunks, text)) => {
                for c in chunks {
                    emit(c);
                    if self.cancel_on == Some(c) {
                        cancel.store(true, Ordering::SeqCst);
                    }
                }
                Ok(text)
            }
            Err(e) => Err(e),
        }
    }
}

fn gw(
    script: Vec<(&str, Step)>,
    cancel_on: Option<&'static str>,
) -> (ModelGateway, Arc<Fake>, Arc<ManualClock>) {
    let fake = Arc::new(Fake {
        script: Mutex::new(
            script
                .into_iter()
                .map(|(a, b)| (a.to_string(), b))
                .collect(),
        ),
        calls: Mutex::new(vec![]),
        cancel_on,
    });
    let clock = Arc::new(ManualClock::new(0));
    let g = ModelGateway::new(
        fake.clone(),
        Arc::new(ProviderRuntimeState::new()),
        clock.clone(),
        GatewayConfig::default(),
    );
    (g, fake, clock)
}

fn mreq(repeatable: bool) -> ModelRequest {
    ModelRequest {
            minimal_thinking: false,
        system_prompt: "s".into(),
        messages: vec![],
        replay_policy: if repeatable { ReplayPolicy::ReadOnly } else { ReplayPolicy::Never },
        timeout: Duration::from_secs(5),
    }
}

fn plan() -> Vec<Route> {
    vec![
        route("a", "google", "m1", Kind::Cloud),
        route("b", "openai", "m2", Kind::Cloud),
    ]
}

#[test]
fn failover_to_next_route_after_timeout() {
    let (g, f, _) = gw(
        vec![
            ("a", Err(ProviderError::new("timeout", "t", true))),
            ("b", Ok((vec!["he", "llo"], "hello".into()))),
        ],
        None,
    );
    let cancel = AtomicBool::new(false);
    let mut got = String::new();
    let (o, att) = g.run(&plan(), &mreq(false), &cancel, &mut |c| got.push_str(c));
    assert_eq!(
        o,
        Outcome::Completed {
            route_id: "b".into(),
            text: "hello".into()
        }
    );
    assert_eq!(got, "hello");
    assert_eq!(*f.calls.lock().unwrap(), ["a", "b"]);
    assert_eq!(att[0].result, "alternate_target_only");
}

#[test]
fn repeatable_request_retries_same_target_once() {
    let (g, f, _) = gw(
        vec![
            ("a", Err(ProviderError::new("5xx", "e", true))),
            ("a", Ok((vec![], "ok".into()))),
        ],
        None,
    );
    let (o, _) = g.run(&plan(), &mreq(true), &AtomicBool::new(false), &mut |_| {});
    assert!(matches!(o, Outcome::Completed { .. }));
    assert_eq!(*f.calls.lock().unwrap(), ["a", "a"]);
}

#[test]
fn partial_output_failure_does_not_fail_over() {
    struct Half;
    impl ModelProvider for Half {
        fn stream(
            &self,
            _: &Route,
            _: &ModelRequest,
            _: &AtomicBool,
            emit: &mut dyn FnMut(&str),
        ) -> Result<String, ProviderError> {
            emit("par");
            Err(ProviderError::new("reset", "r", true))
        }
    }
    let g = ModelGateway::new(
        Arc::new(Half),
        Arc::new(ProviderRuntimeState::new()),
        Arc::new(ManualClock::new(0)),
        GatewayConfig::default(),
    );
    let (o, att) = g.run(&plan(), &mreq(true), &AtomicBool::new(false), &mut |_| {});
    assert!(matches!(o, Outcome::Failed { ref partial, .. } if partial == "par"));
    assert_eq!(att.len(), 1);
}

#[test]
fn cancel_suppresses_late_chunks_and_never_fails_over() {
    let (g, f, _) = gw(
        vec![("a", Ok((vec!["one", "two", "three"], "x".into())))],
        Some("one"),
    );
    let cancel = AtomicBool::new(false);
    let mut got = String::new();
    let (o, _) = g.run(&plan(), &mreq(false), &cancel, &mut |c| got.push_str(c));
    assert_eq!(
        o,
        Outcome::Cancelled {
            partial: "one".into()
        }
    );
    assert_eq!(got, "one");
    assert_eq!(*f.calls.lock().unwrap(), ["a"]);
}

#[test]
fn cooldown_and_quota_gate_routes_until_expiry() {
    let (g, f, clock) = gw(
        vec![
            ("a", Err(ProviderError::new("quota", "q", true))),
            ("b", Ok((vec![], "ok".into()))),
            ("b", Ok((vec![], "ok2".into()))),
            ("a", Ok((vec![], "back".into()))),
        ],
        None,
    );
    let c = AtomicBool::new(false);
    g.run(&plan(), &mreq(false), &c, &mut |_| {});
    let (_, att) = g.run(&plan(), &mreq(false), &c, &mut |_| {});
    assert_eq!(att[0].result, "quota_blocked");
    assert_eq!(*f.calls.lock().unwrap(), ["a", "b", "b"]);
    clock.advance(Duration::from_secs(301));
    let (o, _) = g.run(&plan(), &mreq(false), &c, &mut |_| {});
    assert_eq!(
        o,
        Outcome::Completed {
            route_id: "a".into(),
            text: "back".into()
        }
    );
}

#[test]
fn quota_block_follows_provider_window_instead_of_a_fixed_five_minutes() {
    use kira_chat::retry::QuotaWindow;
    // Per-minute 429 with retryDelay 20 s: route "a" is usable again after 21 s.
    let minute = ProviderError::new("quota", "q", true)
        .with_quota_hint(QuotaWindow::Minute, Some(Duration::from_secs(20)));
    let (g, f, clock) = gw(
        vec![
            ("a", Err(minute)),
            ("b", Ok((vec![], "ok".into()))),
            ("a", Ok((vec![], "back".into()))),
        ],
        None,
    );
    let c = AtomicBool::new(false);
    g.run(&plan(), &mreq(false), &c, &mut |_| {});
    clock.advance(Duration::from_secs(21));
    let (o, _) = g.run(&plan(), &mreq(false), &c, &mut |_| {});
    assert_eq!(o, Outcome::Completed { route_id: "a".into(), text: "back".into() });
    assert_eq!(*f.calls.lock().unwrap(), ["a", "b", "a"]);

    // Per-day 429: blocked until the provider reset (wall clock; the 30 s margin after midnight
    // guarantees it is still blocked 20 s later whatever time the test runs). The exact duration
    // is covered by `quota::tests`.
    let day = ProviderError::new("quota", "q", true).with_quota_hint(QuotaWindow::Day, None);
    let (g, f, clock) = gw(
        vec![
            ("a", Err(day)),
            ("b", Ok((vec![], "ok".into()))),
            ("b", Ok((vec![], "ok2".into()))),
        ],
        None,
    );
    g.run(&plan(), &mreq(false), &c, &mut |_| {});
    clock.advance(Duration::from_secs(20));
    let (_, att) = g.run(&plan(), &mreq(false), &c, &mut |_| {});
    assert_eq!(att[0].result, "quota_blocked");
    assert_eq!(*f.calls.lock().unwrap(), ["a", "b", "b"]);
}

#[test]
fn all_routes_failed_reports_last_error() {
    let (g, _, _) = gw(
        vec![
            ("a", Err(ProviderError::new("auth", "a", false))),
            ("b", Err(ProviderError::new("timeout", "t", true))),
        ],
        None,
    );
    let (o, _) = g.run(&plan(), &mreq(false), &AtomicBool::new(false), &mut |_| {});
    assert!(matches!(o, Outcome::Failed { error, .. } if error.kind == "timeout"));
    let (o, _) = gw(vec![], None)
        .0
        .run(&[], &mreq(false), &AtomicBool::new(false), &mut |_| {});
    assert!(matches!(o, Outcome::Failed { error, .. } if error.kind == "no_route"));
}

fn cr(id: &str, s: &str, c: &str) -> ChatRequest {
    ChatRequest {
        request_id: id.into(),
        session_id: s.into(),
        character_id: c.into(),
        conversation_id: None,
    }
}

#[test]
fn per_session_fifo_isolation_and_bounds() {
    let mut q = ChatQueues::new(2);
    assert_eq!(q.submit(cr("1", "s1", "kira")), Ok(Submission::Dispatched));
    assert_eq!(q.submit(cr("2", "s1", "kira")), Ok(Submission::Queued));
    assert_eq!(q.submit(cr("3", "s1", "kira")), Ok(Submission::Queued));
    assert_eq!(q.submit(cr("4", "s1", "kira")), Ok(Submission::Full));
    // another session is not blocked
    assert_eq!(q.submit(cr("5", "s2", "ren")), Ok(Submission::Dispatched));
    assert_eq!(q.submit(cr("1", "s2", "ren")), Err(QueueError::Duplicate));
    assert_eq!(
        q.submit(cr("6", "s1", "ren")),
        Err(QueueError::CharacterMismatch)
    );
    assert_eq!(q.submit(cr("", "s1", "kira")), Err(QueueError::EmptyId));
    assert_eq!(q.finish("s1", "2"), None); // only the active request may finish
    assert_eq!(q.finish("s1", "1").map(|r| r.request_id), Some("2".into()));
    assert_eq!(q.finish("s1", "2").map(|r| r.request_id), Some("3".into()));
    assert_eq!(q.finish("s1", "3"), None);
}

#[test]
fn response_has_exactly_one_terminal_and_ignores_late_events() {
    let mut t = ResponseTracker::default();
    assert!(t.begin("r", "s"));
    assert!(!t.begin("r", "s"));
    assert_eq!(t.chunk("r", "other", "x"), None);
    assert_eq!(
        t.chunk("r", "s", "a"),
        Some(Frame::Chunk {
            chunk: "a".into(),
            received: 1,
            truncated: false
        })
    );
    assert_eq!(
        t.chunk("r", "s", "b"),
        Some(Frame::Chunk {
            chunk: "b".into(),
            received: 2,
            truncated: false
        })
    );
    assert_eq!(
        t.finish("r", "s", Status::Completed, ""),
        Some(Frame::Final {
            content: "ab".into(),
            status: Status::Completed,
            truncated: false
        })
    );
    assert_eq!(t.finish("r", "s", Status::Failed, "z"), None);
    assert_eq!(t.chunk("r", "s", "late"), None);
    assert!(!t.begin("r", "s"));
}

// ---- tool loop (KRP-018) ----
mod tool_loop {
    use super::*;
    use kira_chat::tools::*;
    use serde_json::json;

    /// Round n asks for the tool until `rounds_with_calls` is used up, then answers with the
    /// number of exchanges it was shown.
    struct Scripted {
        rounds_with_calls: usize,
        seen: Mutex<Vec<usize>>,
        calls_per_round: usize,
    }
    impl ModelProvider for Scripted {
        fn stream(
            &self,
            _: &Route,
            _: &ModelRequest,
            _: &AtomicBool,
            _: &mut dyn FnMut(&str),
        ) -> Result<String, ProviderError> {
            Err(ProviderError::new("unused", "unused", false))
        }
        fn stream_turn(
            &self,
            _: &Route,
            _: &ModelRequest,
            tools: &[ToolSpec],
            history: &[ToolExchange],
            _: &AtomicBool,
            emit: &mut dyn FnMut(&str),
        ) -> Result<TurnOutput, ProviderError> {
            assert_eq!(tools.len(), 1);
            let mut seen = self.seen.lock().unwrap();
            seen.push(history.len());
            if seen.len() <= self.rounds_with_calls {
                emit("thinking ");
                let calls = (0..self.calls_per_round)
                    .map(|i| ToolCall {
                        id: format!("c{}-{i}", seen.len()),
                        name: "echo".into(),
                        arguments: json!({"n": i}),
                    })
                    .collect();
                return Ok(TurnOutput {
                    text: "thinking ".into(),
                    calls,
                });
            }
            let text = format!("done after {}", history.len());
            emit(&text);
            Ok(TurnOutput {
                text,
                calls: vec![],
            })
        }
    }

    struct Echo {
        ran: Mutex<Vec<String>>,
        cancel_on_run: Option<Arc<AtomicBool>>,
    }
    impl ToolPort for Echo {
        fn specs(&self) -> Vec<ToolSpec> {
            vec![ToolSpec {
                name: "echo".into(),
                description: "echo".into(),
                schema: json!({"type": "object"}),
            }]
        }
        fn execute(&self, call: &ToolCall, _: &AtomicBool) -> ToolResult {
            self.ran.lock().unwrap().push(call.id.clone());
            if let Some(flag) = &self.cancel_on_run {
                flag.store(true, Ordering::SeqCst);
            }
            ToolResult {
                text: "x".repeat(100),
                is_error: false,
            }
        }
    }

    fn gw(p: Arc<dyn ModelProvider>) -> ModelGateway {
        ModelGateway::new(
            p,
            Arc::new(ProviderRuntimeState::new()),
            Arc::new(ManualClock::default()),
            GatewayConfig::default(),
        )
    }

    fn request() -> ModelRequest {
        ModelRequest {
                minimal_thinking: false,
            system_prompt: "s".into(),
            messages: vec![Message::new("user", "hi")],
            replay_policy: ReplayPolicy::Never,
            timeout: Duration::from_secs(5),
        }
    }

    fn plan() -> Vec<Route> {
        vec![route("local", "ollama", "m", Kind::Local)]
    }

    fn tool(cancel: Option<Arc<AtomicBool>>) -> Echo {
        Echo {
            ran: Mutex::new(vec![]),
            cancel_on_run: cancel,
        }
    }

    #[test]
    fn runs_tools_replays_results_and_streams_all_text() {
        let p = Arc::new(Scripted {
            rounds_with_calls: 2,
            seen: Mutex::new(vec![]),
            calls_per_round: 1,
        });
        let t = tool(None);
        let mut chunks = String::new();
        let (out, ex) = run_tool_loop(
            &gw(p.clone()),
            &plan(),
            &request(),
            &t,
            &LoopConfig::default(),
            &AtomicBool::new(false),
            &mut NoObserver,
            &mut |c| chunks.push_str(c),
        );
        assert_eq!(*p.seen.lock().unwrap(), vec![0, 1, 2]);
        assert_eq!(ex.len(), 2);
        match out {
            Outcome::Completed { text, .. } => {
                assert_eq!(text, chunks);
                assert!(text.ends_with("done after 2"));
            }
            other => panic!("unexpected {other:?}"),
        }
    }

    #[test]
    fn rounds_are_bounded_and_extra_calls_are_skipped_not_run() {
        let p = Arc::new(Scripted {
            rounds_with_calls: 100,
            seen: Mutex::new(vec![]),
            calls_per_round: 3,
        });
        let t = tool(None);
        let cfg = LoopConfig {
            max_rounds: 3,
            max_calls_per_round: 2,
            max_result_chars: 10,
        };
        let (out, ex) = run_tool_loop(
            &gw(p.clone()),
            &plan(),
            &request(),
            &t,
            &cfg,
            &AtomicBool::new(false),
            &mut NoObserver,
            &mut |_| {},
        );
        match out {
            Outcome::Failed { error, .. } => assert_eq!(error.kind, "tool_rounds_exceeded"),
            other => panic!("unexpected {other:?}"),
        }
        assert_eq!(p.seen.lock().unwrap().len(), 3);
        // two rounds executed (third stops before running): 2 rounds x 3 exchanges, 1 skipped each
        assert_eq!(ex.len(), 6);
        assert_eq!(t.ran.lock().unwrap().len(), 4);
        assert!(ex[2].is_error && ex[2].result.contains("skipped"));
        assert!(ex[0].result.ends_with("[truncated]") && ex[0].result.chars().count() < 30);
    }

    #[test]
    fn cancel_between_calls_stops_the_loop_without_another_round() {
        let flag = Arc::new(AtomicBool::new(false));
        let p = Arc::new(Scripted {
            rounds_with_calls: 5,
            seen: Mutex::new(vec![]),
            calls_per_round: 3,
        });
        let t = tool(Some(flag.clone()));
        let (out, ex) = run_tool_loop(
            &gw(p.clone()),
            &plan(),
            &request(),
            &t,
            &LoopConfig::default(),
            &flag,
            &mut NoObserver,
            &mut |_| {},
        );
        assert!(matches!(out, Outcome::Cancelled { .. }));
        assert_eq!(t.ran.lock().unwrap().len(), 1);
        assert_eq!(ex.len(), 1);
        assert_eq!(p.seen.lock().unwrap().len(), 1);
    }

    #[test]
    fn provider_without_tool_support_fails_over_permanently() {
        struct Plain;
        impl ModelProvider for Plain {
            fn stream(
                &self,
                _: &Route,
                _: &ModelRequest,
                _: &AtomicBool,
                _: &mut dyn FnMut(&str),
            ) -> Result<String, ProviderError> {
                Ok("plain".into())
            }
        }
        let t = tool(None);
        let (out, _) = run_tool_loop(
            &gw(Arc::new(Plain)),
            &plan(),
            &request(),
            &t,
            &LoopConfig::default(),
            &AtomicBool::new(false),
            &mut NoObserver,
            &mut |_| {},
        );
        match out {
            Outcome::Failed { error, .. } => assert_eq!(error.kind, "tools_unsupported"),
            other => panic!("unexpected {other:?}"),
        }
    }

    #[test]
    fn image_payloads_reach_the_last_user_message_but_not_the_budget() {
        let mut r = req(vec![Message::new("user", "look")]);
        r.turn_extra = Some(TurnExtra {
            images: vec!["a.png".into()],
            image_data: vec![format!("data:image/png;base64,{}", "A".repeat(100_000))],
            ..Default::default()
        });
        r.max_context_chars = 10_000;
        let out = build(&Port, &r);
        let last = out.messages.last().unwrap();
        assert!(last.images[0].starts_with("data:image/png;base64,"));
        assert!(last.content.contains("a.png") && !last.content.contains("base64"));
        assert_eq!(out.dropped_messages, 0);
    }
}

#[test]
fn one_recovery_notice_per_turn_and_none_when_the_first_route_works() {
    use std::sync::Mutex;
    let seen = std::sync::Arc::new(Mutex::new(Vec::<String>::new()));
    let sink = seen.clone();
    let notice: std::sync::Arc<dyn Fn(&str) + Send + Sync> =
        std::sync::Arc::new(move |t: &str| sink.lock().unwrap().push(t.to_owned()));
    let c = AtomicBool::new(false);
    let (g, _f, _) = gw(
        vec![
            ("a", Err(ProviderError::new("quota", "q", true))),
            ("b", Err(ProviderError::new("server_error", "s", true))),
            ("a", Ok((vec![], "late".into()))),
        ],
        None,
    );
    let g = g.with_recovery_notice(notice.clone());
    let (o, _) = g.run(&plan(), &mreq(false), &c, &mut |_| {});
    assert!(matches!(o, Outcome::Failed { .. }) || matches!(o, Outcome::Completed { .. }));
    assert_eq!(seen.lock().unwrap().as_slice(), [kira_chat::failover::RECOVERY_NOTICE]);

    seen.lock().unwrap().clear();
    let (g, _f, _) = gw(vec![("a", Ok((vec![], "fine".into())))], None);
    let g = g.with_recovery_notice(notice);
    g.run(&plan(), &mreq(false), &c, &mut |_| {});
    assert!(seen.lock().unwrap().is_empty());
}
