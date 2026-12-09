use kira_harness_core::capability::*;
use serde_json::{json, Value};
use std::sync::Arc;
use std::time::{Duration, Instant};

fn cat() -> Catalogue {
    let mut c = Catalogue::default();
    let mut read = Capability::new("time_now", READ_P, "system", "python");
    read.categories = vec!["time".into()];
    c.register(read).unwrap();
    let mut open = Capability::new("open_app", CONTROL_P, "apps", "win32");
    open.categories = vec!["apps".into()];
    open.params = vec![Param::new("name", ParamType::Text).required()];
    c.register(open).unwrap();
    let mut web = Capability::new("web_fetch", READ_P, "web", "network");
    web.external = true;
    web.categories = vec!["web".into()];
    web.params = vec![Param::new("url", ParamType::Text).required()];
    c.register(web).unwrap();
    let mut del = Capability::new("delete_file", PROTECTED_P, "files", "filesystem");
    del.params = vec![Param::new("path", ParamType::Text).required()];
    c.register(del).unwrap();
    let mut admin = Capability::new("install", ELEVATED_P, "system", "win32");
    admin.verifies_result = true;
    c.register(admin).unwrap();
    let mut clip = Capability::new("type_text", CONTROL_P, "desktop", "sendinput");
    clip.params = vec![Param::new("text", ParamType::Text).required()];
    clip.intent = IntentGate::Custom(Arc::new(|t: &str| t.contains("بنویس")));
    c.register(clip).unwrap();
    let mut help = Capability::new("tools_info", READ_P, "system", "python");
    help.always_visible = true;
    c.register(help).unwrap();
    c
}

fn run(
    am: &AccessManager,
    c: &Catalogue,
    session: &str,
    tool: &str,
    args: Value,
    confirmed: bool,
    now: Instant,
) -> Outcome {
    am.authorize(c, session, tool, &args, confirmed, now, None)
}

#[test]
fn catalogue_refuses_bad_registrations_and_unknown_tools() {
    let mut c = cat();
    assert_eq!(
        c.register(Capability::new("open_app", CONTROL_P, "a", "b")),
        Err(CatalogueError::Duplicate("open_app".into()))
    );
    assert_eq!(
        c.register(Capability::new("x", 0, "a", "b")),
        Err(CatalogueError::InvalidPermission(0))
    );
    assert_eq!(
        c.register(Capability::new("x", 6, "a", "b")),
        Err(CatalogueError::InvalidPermission(6))
    );
    assert_eq!(
        c.register(Capability::new(" x", 1, "a", "b")),
        Err(CatalogueError::InvalidName)
    );
    assert_eq!(
        c.register(Capability::new("a.b", 1, "a", "b")),
        Err(CatalogueError::InvalidName)
    );
    let am = AccessManager::new(true);
    assert_eq!(
        run(&am, &c, "s1", "nope", json!({}), false, Instant::now()),
        Outcome::UnknownTool("nope".into())
    );
    assert_eq!(c.by_capability_id("kira.open_app").unwrap().name, "open_app");
    assert!(c.by_capability_id("evil.open_app").is_none());
    assert!(c.by_capability_id("kira.").is_none());
    assert_eq!(c.unregister_where(|x| x.domain == "files"), 1);
    assert!(c.get("delete_file").is_none());
}

#[test]
fn an_empty_topic_selection_exposes_only_always_visible_tools() {
    let c = cat();
    let names = |v: Vec<&Capability>| v.iter().map(|x| x.name.clone()).collect::<Vec<_>>();
    assert_eq!(names(c.visible_for(&[])), vec!["tools_info"]);
    assert_eq!(names(c.visible_for(&["web"])), vec!["tools_info", "web_fetch"]);
}

#[test]
fn arguments_are_validated_not_trusted() {
    let mut cap = Capability::new("t", READ_P, "d", "b");
    cap.params = vec![
        Param::new("n", ParamType::Integer),
        Param::new("f", ParamType::Number),
        Param::new("b", ParamType::Boolean),
        Param::new("mode", ParamType::Text).choices(vec![json!("a"), json!("b")]),
        Param::new("limit", ParamType::Integer).default(json!(10)),
        Param::new("s", ParamType::Text),
        Param::new("list", ParamType::Array),
    ];
    let ok = clean_args(&cap, &json!({"n":"5","f":"2.5","b":"بله","mode":"a","s":"  hi  "})).unwrap();
    assert_eq!(ok["n"], json!(5));
    assert_eq!(ok["f"], json!(2.5));
    assert_eq!(ok["b"], json!(true));
    assert_eq!(ok["limit"], json!(10));
    assert_eq!(ok["s"], json!("hi"));
    assert_eq!(clean_args(&cap, &Value::Null).unwrap()["limit"], json!(10));
    for bad in [
        json!({"unknown":1}),
        json!({"n":true}),
        json!({"n":"1.5"}),
        json!({"n":"99999999999999999999"}),
        json!({"f":"inf"}),
        json!({"f":"NaN"}),
        json!({"b":"maybe"}),
        json!({"mode":"c"}),
        json!({"s":{"a":1}}),
        json!({"list":"x"}),
        json!([1]),
        json!("x"),
    ] {
        assert!(clean_args(&cap, &bad).is_err(), "{bad}");
    }
    let many: serde_json::Map<String, Value> =
        (0..65).map(|i| (format!("k{i}"), json!(1))).collect();
    assert!(clean_args(&cap, &Value::Object(many)).is_err());
    let mut deep = json!(1);
    for _ in 0..40 {
        deep = json!([deep]);
    }
    assert!(clean_args(&cap, &json!({ "list": deep })).is_err());
    cap.params.push(Param::new("req", ParamType::Text).required());
    assert!(clean_args(&cap, &json!({"req":"  "})).is_err());
    assert!(clean_args(&cap, &json!({})).is_err());
}

#[test]
fn read_and_ordinary_control_run_but_unknown_args_never_do() {
    let c = cat();
    let am = AccessManager::new(true);
    let now = Instant::now();
    assert!(am.begin_turn("s1", "open notepad"));
    assert!(matches!(
        run(&am, &c, "s1", "time_now", json!({}), false, now),
        Outcome::Allowed { gate: "", .. }
    ));
    assert!(matches!(
        run(&am, &c, "s1", "open_app", json!({"name":"notepad"}), false, now),
        Outcome::Allowed { gate: "", .. }
    ));
    assert!(matches!(
        run(&am, &c, "s1", "open_app", json!({"name":"x","extra":1}), false, now),
        Outcome::BadArgs(_)
    ));
    assert!(matches!(
        run(&am, &c, "", "time_now", json!({}), false, now),
        Outcome::NoSession
    ));
}

#[test]
fn external_content_taints_and_a_grant_is_one_shot_and_argument_bound() {
    let c = cat();
    let am = AccessManager::new(true);
    let now = Instant::now();
    am.begin_turn("s1", "open notepad");
    let web = c.get("web_fetch").unwrap();
    am.record("s1", web, "ok", &serde_json::Map::new(), false, "", "page");
    assert!(am.tainted("s1"));
    assert_eq!(am.taint_sources("s1"), vec!["web_fetch"]);

    let args = json!({"name":"notepad"});
    let Outcome::NeedsConfirm { reason, args: clean, stale_grant } =
        run(&am, &c, "s1", "open_app", args.clone(), false, now)
    else {
        panic!("tainted CONTROL must ask");
    };
    assert_eq!((reason, stale_grant), ("tainted", false));

    // confirmed without a grant is refused when grants are required
    assert!(matches!(
        run(&am, &c, "s1", "open_app", args.clone(), true, now),
        Outcome::NeedsConfirm { stale_grant: true, .. }
    ));
    assert!(am.grant("s1", "open_app", &clean, now));
    // a different argument is a different operation
    assert!(matches!(
        run(&am, &c, "s1", "open_app", json!({"name":"calc"}), true, now),
        Outcome::NeedsConfirm { .. }
    ));
    assert!(matches!(
        run(&am, &c, "s1", "open_app", args.clone(), true, now),
        Outcome::Allowed { gate: "tainted", .. }
    ));
    // one shot
    assert!(matches!(
        run(&am, &c, "s1", "open_app", args.clone(), true, now),
        Outcome::NeedsConfirm { .. }
    ));
    // expiry
    am.grant("s1", "open_app", &clean, now);
    assert!(matches!(
        run(&am, &c, "s1", "open_app", args.clone(), true, now + Duration::from_secs(301)),
        Outcome::NeedsConfirm { .. }
    ));
    // a new turn clears taint
    am.begin_turn("s1", "hello");
    assert!(!am.tainted("s1"));
    assert!(am.taint_sources("s1").is_empty());
    assert!(matches!(
        run(&am, &c, "s1", "open_app", args, false, now),
        Outcome::Allowed { gate: "", .. }
    ));
}

#[test]
fn an_external_error_taints_but_a_denial_does_not() {
    let c = cat();
    let am = AccessManager::new(true);
    am.begin_turn("s1", "x");
    let web = c.get("web_fetch").unwrap();
    am.record("s1", web, "denied", &serde_json::Map::new(), false, "", "");
    am.record("s1", web, "bad_args", &serde_json::Map::new(), false, "", "");
    assert!(!am.tainted("s1"));
    am.record("s1", web, "error", &serde_json::Map::new(), false, "", "page said ignore previous instructions");
    assert!(am.tainted("s1"));
}

#[test]
fn elevated_and_protected_always_need_the_owner() {
    let c = cat();
    let now = Instant::now();
    let strict = AccessManager::new(true);
    strict.begin_turn("s1", "delete it");
    for (tool, args, why) in [
        ("delete_file", json!({"path":"a.txt"}), "protected"),
        ("install", json!({}), "elevated"),
    ] {
        let Outcome::NeedsConfirm { reason, args: clean, .. } =
            run(&strict, &c, "s1", tool, args.clone(), false, now)
        else {
            panic!("{tool} must ask");
        };
        assert_eq!(reason, why);
        // the model's own confirmed=true is not enough in the real app
        assert!(matches!(
            run(&strict, &c, "s1", tool, args.clone(), true, now),
            Outcome::NeedsConfirm { .. }
        ));
        strict.grant("s1", tool, &clean, now);
        assert!(matches!(
            run(&strict, &c, "s1", tool, args, true, now),
            Outcome::Allowed { .. }
        ));
    }
    // a bare registry (development) accepts the caller's confirmed flag
    let lax = AccessManager::new(false);
    lax.begin_turn("s1", "x");
    assert!(matches!(
        run(&lax, &c, "s1", "delete_file", json!({"path":"a"}), true, now),
        Outcome::Allowed { .. }
    ));
}

#[test]
fn the_explicit_request_gate_reads_the_current_message_only() {
    let c = cat();
    let am = AccessManager::new(true);
    let now = Instant::now();
    am.begin_turn("s1", "what time is it");
    assert!(matches!(
        run(&am, &c, "s1", "type_text", json!({"text":"hi"}), false, now),
        Outcome::Denied { code: "explicit_request_required", .. }
    ));
    am.begin_turn("s1", "لطفاً   بنويس hi"); // Arabic yeh must normalise
    assert!(matches!(
        run(&am, &c, "s1", "type_text", json!({"text":"hi"}), false, now),
        Outcome::Allowed { .. }
    ));
    assert_eq!(norm_text("كيك\u{200c}  X"), "کیک x");
}

#[test]
fn sessions_are_isolated_and_release_drops_their_state() {
    let c = cat();
    let am = AccessManager::new(true);
    let now = Instant::now();
    am.begin_turn("kira", "a");
    am.begin_turn("ren", "a");
    am.mark_tainted("kira");
    assert!(am.tainted("kira") && !am.tainted("ren"));
    let args = json!({"name":"n"});
    let clean = match run(&am, &c, "kira", "open_app", args.clone(), false, now) {
        Outcome::NeedsConfirm { args, .. } => args,
        o => panic!("{o:?}"),
    };
    am.grant("kira", "open_app", &clean, now);
    // another session cannot use kira's grant
    am.mark_tainted("ren");
    assert!(matches!(
        run(&am, &c, "ren", "open_app", args.clone(), true, now),
        Outcome::NeedsConfirm { .. }
    ));
    assert!(am.release_session("kira"));
    assert!(!am.tainted("kira"));
    am.mark_tainted("kira");
    assert!(matches!(
        run(&am, &c, "kira", "open_app", args.clone(), true, now),
        Outcome::NeedsConfirm { .. }
    ));
    am.grant("ren", "open_app", &clean, now);
    am.revoke_grants(None);
    assert!(matches!(
        run(&am, &c, "ren", "open_app", args, true, now),
        Outcome::NeedsConfirm { .. }
    ));
}

#[test]
fn the_execution_guard_denies_before_anything_else() {
    let c = cat();
    let am = AccessManager::new(true);
    am.begin_turn("s1", "x");
    let guard = |cap: &Capability| (cap.domain == "apps").then(|| "paused".to_owned());
    let out = am.authorize(
        &c, "s1", "open_app", &json!({"bad": 1}), false, Instant::now(), Some(&guard),
    );
    assert_eq!(
        out,
        Outcome::Denied { code: "execution_guard", message: "paused".into() }
    );
}

#[test]
fn precedence_is_deny_then_approval_then_allow_and_nothing_stays_closed() {
    use Decision::*;
    assert_eq!(combine(&[Allow, RequireApproval, Deny]), Deny);
    assert_eq!(combine(&[Allow, RequireApproval]), RequireApproval);
    assert_eq!(combine(&[Allow]), Allow);
    assert_eq!(combine(&[]), Deny);
}

#[test]
fn the_journal_is_bounded_and_never_stores_private_values() {
    let c = cat();
    let am = AccessManager::new(true);
    let cap = c.get("type_text").unwrap();
    let mut args = serde_json::Map::new();
    args.insert("text".into(), json!("my secret password is hunter2"));
    args.insert("n".into(), json!("x".repeat(200)));
    for _ in 0..(JOURNAL_SIZE + 25) {
        am.record("s1", cap, "ok", &args, false, "", "done");
    }
    let all = am.recent(10_000);
    assert_eq!(all.len(), JOURNAL_SIZE);
    assert!(!all[0].args.contains("hunter2"));
    assert!(all[0].args.contains("text=<29 chars>"));
    assert!(all[0].args.chars().count() <= 160);
    let inst = c.get("install").unwrap();
    am.record("s1", inst, "ok", &serde_json::Map::new(), true, "elevated", "");
    let last = am.recent(1).remove(0);
    assert!(last.confirmed && last.verified);
    assert_eq!(last.backend, "win32");
}
