use aone_vision::consent::*;
use aone_vision::gate::*;
use aone_vision::orchestrator::*;
use aone_vision::privacy::*;
use aone_vision::service::*;
use std::time::Duration;

fn win(exe: &str, title: &str) -> WindowInfo {
    WindowInfo {
        hwnd: 1,
        pid: 2,
        rect: Some((0, 0, 10, 10)),
        exe: exe.into(),
        title: title.into(),
        path: String::new(),
    }
}

#[test]
fn glob_matches_like_fnmatch() {
    assert!(glob("a incognito b", "*incognito*"));
    assert!(glob("settings", "settings") && !glob("my settings", "settings"));
    assert!(glob("x - settings", "* - settings") && glob("abc", "a?c") && !glob("abc", "a?d"));
}

#[test]
fn unknown_or_incomplete_identity_is_denied() {
    let p = WindowPolicy::new(&[]);
    assert_eq!(
        p.evaluate(None),
        Verdict::Denied("foreground_window_unidentified".into())
    );
    let mut w = win("notepad.exe", "x");
    w.pid = 0;
    assert_eq!(
        p.evaluate(Some(&w)),
        Verdict::Denied("foreground_window_identity_incomplete".into())
    );
    w.pid = 1;
    w.rect = None;
    assert!(matches!(p.evaluate(Some(&w)), Verdict::Denied(_)));
}

#[test]
fn blocklist_hits_and_explicit_exception() {
    let mut p = WindowPolicy::new(&[(RuleKind::Exe, "secretapp.exe".into())]);
    assert_eq!(
        p.evaluate(Some(&win("C:\\Apps\\Notepad.exe", "doc"))),
        Verdict::Allowed
    );
    assert_eq!(
        p.evaluate(Some(&win("C:/Program Files/KeePassXC.exe", "db"))),
        Verdict::Denied("blocked_exe".into())
    );
    assert_eq!(
        p.evaluate(Some(&win("chrome.exe", "News - Incognito"))),
        Verdict::Denied("blocked_title".into())
    );
    assert_eq!(
        p.evaluate(Some(&win("x.exe", "Windows Settings"))),
        Verdict::Denied("blocked_title".into())
    );
    assert_eq!(
        p.evaluate(Some(&win("secretapp.exe", "t"))),
        Verdict::Denied("blocked_exe".into())
    );
    // an exception for another kind does not lift the block
    p.allow(RuleKind::Title, "*");
    assert_eq!(
        p.evaluate(Some(&win("keepass.exe", "t"))),
        Verdict::Denied("blocked_exe".into())
    );
    p.allow(RuleKind::Exe, "keepass.exe");
    assert_eq!(
        p.evaluate(Some(&win("keepass.exe", "t"))),
        Verdict::AllowedByException
    );
}

#[test]
fn consent_is_off_by_default_per_session_and_purpose() {
    let mut c = Consent::default();
    assert!(!c.has("s1", Purpose::Snapshot));
    c.grant("s1", Purpose::Snapshot);
    assert!(c.has("s1", Purpose::Snapshot));
    assert!(!c.has("s1", Purpose::ContinuousDesktop) && !c.has("s1", Purpose::CloudUpload));
    assert!(!c.has("s2", Purpose::Snapshot));
    c.grant("s1", Purpose::LiveStream);
    c.revoke("s1", Purpose::Snapshot);
    assert!(!c.has("s1", Purpose::Snapshot) && c.has("s1", Purpose::LiveStream));
    c.revoke_all("s1");
    assert!(!c.has("s1", Purpose::LiveStream));
}

fn s(n: u64) -> Duration {
    Duration::from_secs(n)
}

#[test]
fn gate_enforces_cadence_and_unchanged_suppression() {
    let mut g = FrameGate::new(policy_for("smart")); // 1s
    assert!(!g.accept(s(0), b"", false, b""));
    assert!(g.accept(s(0), b"A", false, b""));
    assert!(!g.accept(Duration::from_millis(500), b"B", false, b"")); // too soon
    assert!(!g.accept(s(2), b"A", false, b"")); // unchanged signature
    assert!(g.accept(s(4), b"B", false, b""));
    assert!(g.accept(s(4), b"B", true, b"")); // forced
    assert_eq!((g.analyzed, g.skipped_unchanged), (3, 1));
    assert_eq!(policy_for("nonsense").name, "economic");
}

#[test]
fn gate_uses_visual_sample_threshold() {
    let mut g = FrameGate::new(policy_for("smart"));
    assert!(g.accept(s(0), b"1", false, &[10; 100]));
    assert!(!g.accept(s(2), b"2", false, &[11; 100])); // tiny visual change
    assert!(g.accept(s(4), b"3", false, &[200; 100]));
}

#[test]
fn unchanged_frames_are_reemitted_after_the_heartbeat() {
    let mut gate = FrameGate::new(policy_for("smart"));
    assert!(gate.accept(s(0), b"same", false, &[10; 100]));
    assert!(!gate.accept(s(1), b"same", false, &[10; 100]));
    assert!(!gate.accept(s(2), b"same", false, &[10; 100]));
    assert!(gate.accept(s(3), b"same", false, &[10; 100]));
    assert_eq!((gate.analyzed, gate.skipped_unchanged), (2, 2));
}

#[test]
fn live_vision_frames_are_admitted_to_the_bounded_queue() {
    let mut service = VisionService::new(
        WindowPolicy::new(&[]),
        Duration::from_secs(5),
        Budget::default(),
    );
    service.consent_mut().grant("live-session", Purpose::ContinuousDesktop);
    service.consent_mut().grant("live-session", Purpose::LiveStream);
    service.set_mode("live-session", Mode::Eye).unwrap();

    let admission = service.submit(
        "live-session",
        Some(&win("notepad.exe", "document")),
        vec![1, 2, 3],
        &[10; 100],
        true,
        false,
        s(0),
    );
    let frame_id = match admission {
        Admission::Accepted { frame_id, route: Route::Live } => frame_id,
        other => panic!("expected an admitted Live frame, got {other:?}"),
    };

    let frame = service.take().expect("Live frame must reach the consumer queue");
    assert_eq!(frame.context.frame_id, frame_id);
    assert_eq!(service.route_for(&frame_id), Some(&Route::Live));
    service.finish(&frame_id);
}

fn orch() -> Orchestrator {
    Orchestrator::new(
        1,
        s(5),
        Budget {
            per_minute: 2,
            min_interval: Duration::ZERO,
        },
    )
}

fn job(o: &mut Orchestrator, session: &str, now: Duration) -> (FrameJob, Route) {
    let c = o.context(session, now);
    let r = o.decide(&c, false, true, now);
    (
        FrameJob {
            context: c,
            payload: vec![1, 2, 3],
        },
        r,
    )
}

#[test]
fn newest_frame_wins_and_decision_is_idempotent() {
    let mut o = orch();
    let (j1, r) = job(&mut o, "s1", s(0));
    assert_eq!(r, Route::Analysis);
    assert_eq!(o.decide(&j1.context, true, true, s(0)), Route::Analysis); // first decision sticks
    let id1 = j1.context.frame_id.clone();
    assert!(o.enqueue(j1));
    let (j2, _) = job(&mut o, "s1", s(0));
    let id2 = j2.context.frame_id.clone();
    assert!(o.enqueue(j2));
    assert_eq!((o.pending_len(), o.dropped_pending), (1, 1));
    let t = o.take().unwrap();
    assert_eq!(t.context.frame_id, id2);
    assert_ne!(id1, id2);
    assert!(o.take().is_none());
}

#[test]
fn runtime_budget_updates_apply_to_subsequent_frames() {
    let mut orchestrator = Orchestrator::new(
        1,
        Duration::from_secs(2),
        Budget::default(),
    );
    orchestrator.set_budget(Budget {
        per_minute: 1,
        min_interval: Duration::ZERO,
    });
    let first = orchestrator.context("kira", Duration::from_secs(1));
    assert_eq!(
        orchestrator.decide(&first, false, true, Duration::from_secs(1)),
        Route::Analysis
    );
    assert!(orchestrator.enqueue(FrameJob {
        context: first.clone(),
        payload: vec![1, 2, 3],
    }));
    let job = orchestrator.take().unwrap();
    orchestrator.finish(&job.context.frame_id);

    let second = orchestrator.context("kira", Duration::from_secs(2));
    assert_eq!(
        orchestrator.decide(&second, false, true, Duration::from_secs(2)),
        Route::Drop("frame_budget_exhausted")
    );
}

#[test]
fn abandoning_failed_capture_releases_its_frame_budget_reservation() {
    let mut orchestrator = Orchestrator::new(
        1,
        Duration::from_secs(2),
        Budget {
            per_minute: 1,
            min_interval: Duration::from_secs(60),
        },
    );
    let first = orchestrator.context("kira", Duration::from_secs(1));
    assert_eq!(
        orchestrator.decide(&first, false, true, Duration::from_secs(1)),
        Route::Analysis
    );
    orchestrator.abandon(&first.frame_id);

    let retry = orchestrator.context("kira", Duration::from_secs(2));
    assert_eq!(
        orchestrator.decide(&retry, false, true, Duration::from_secs(2)),
        Route::Analysis
    );
}

#[test]
fn budget_and_freshness_drop_frames() {
    let mut o = orch();
    job(&mut o, "s1", s(0));
    job(&mut o, "s1", s(1));
    assert_eq!(
        job(&mut o, "s1", s(2)).1,
        Route::Drop("frame_budget_exhausted")
    );
    // another session has its own budget
    assert_eq!(job(&mut o, "s2", s(2)).1, Route::Analysis);
    // a stale capture time is not evidence
    let c = o.context("s3", s(0));
    assert_eq!(o.decide(&c, false, true, s(10)), Route::Drop("stale_frame"));
    // after a minute the window slides
    assert_eq!(job(&mut o, "s1", s(70)).1, Route::Analysis);
}

#[test]
fn cancel_invalidates_only_that_session() {
    let mut o = orch();
    let (a, _) = job(&mut o, "s1", s(0));
    let (b, _) = job(&mut o, "s2", s(0));
    let stale = a.context.clone();
    assert!(o.enqueue(a) && o.enqueue(b));
    assert_eq!(o.cancel_session("s1"), 1);
    assert!(!o.is_current(&stale));
    assert_eq!(
        o.decide(&stale, false, true, s(0)),
        Route::Drop("stale_session_generation")
    );
    assert_eq!(o.pending_len(), 1);
    assert_eq!(o.take().map(|j| j.context.session_id), Some("s2".into()));
    // a late frame of the cancelled generation cannot be admitted
    assert!(!o.enqueue(FrameJob {
        context: stale,
        payload: vec![1]
    }));
    assert!(o.cancelled >= 2);
}

#[test]
fn only_analysis_routed_nonempty_bounded_frames_are_queued() {
    let mut o = orch();
    let c = o.context("s1", s(0));
    let r = o.decide(&c, true, true, s(0)); // live route
    assert_eq!(r, Route::Live);
    // Live frames are admitted to the bounded queue since de1bdc9.
    assert!(o.enqueue(FrameJob {
        context: c,
        payload: vec![1]
    }));
    let (mut j, _) = job(&mut o, "s1", s(0));
    j.payload = vec![];
    assert!(!o.enqueue(j));
    let (mut j, _) = job(&mut o, "s1", s(1));
    j.payload = vec![0; MAX_PAYLOAD_BYTES + 1];
    assert!(!o.enqueue(j));
    // never decided → never queued
    let c = o.context("s1", s(1));
    assert!(!o.enqueue(FrameJob {
        context: c,
        payload: vec![1]
    }));
}

mod service_tests {
    use aone_vision::consent::Purpose;
    use aone_vision::orchestrator::Budget;
    use aone_vision::privacy::{WindowInfo, WindowPolicy};
    use aone_vision::service::{Action, Admission, Mode, VisionService, MAX_OCR_CHARS};
    use std::time::Duration;

    fn win(exe: &str, title: &str) -> WindowInfo {
        WindowInfo {
            hwnd: 7,
            pid: 9,
            rect: Some((0, 0, 100, 100)),
            exe: exe.into(),
            title: title.into(),
            path: String::new(),
        }
    }

    fn svc() -> VisionService {
        VisionService::new(
            WindowPolicy::new(&[]),
            Duration::from_secs(5),
            Budget { per_minute: 10, min_interval: Duration::ZERO },
        )
    }

    #[test]
    fn mode_needs_consent_and_revoke_stops_it() {
        let mut s = svc();
        assert_eq!(s.set_mode("kira", Mode::Eye), Err("capture_consent_missing".into()));
        s.consent_mut().grant("kira", Purpose::ContinuousDesktop);
        assert!(s.set_mode("kira", Mode::Eye).is_ok());
        s.revoke("kira");
        assert_eq!(s.mode("kira"), Mode::Off);
    }

    #[test]
    fn frames_flow_only_for_consented_allowed_windows() {
        let mut s = svc();
        let w = win("game.exe", "Game");
        let t = Duration::from_secs(1);
        assert_eq!(
            s.submit("kira", Some(&w), vec![1, 2, 3], &[], false, false, t),
            Admission::Dropped("vision_mode_off".into())
        );
        s.consent_mut().grant("kira", Purpose::ContinuousDesktop);
        s.set_mode("kira", Mode::Game).unwrap();
        let ok = s.submit("kira", Some(&w), vec![1, 2, 3], &[], false, false, t);
        assert!(matches!(ok, Admission::Accepted { .. }), "{ok:?}");
        let secret = win("keepass.exe", "Vault");
        let denied = s.submit("kira", Some(&secret), vec![9, 9], &[], false, false, t + Duration::from_secs(10));
        assert!(matches!(denied, Admission::Dropped(ref r) if r.starts_with("blocked_")), "{denied:?}");
        assert_eq!(
            s.submit("kira", None, vec![9], &[], false, false, t + Duration::from_secs(20)),
            Admission::Dropped("foreground_window_unidentified".into())
        );
    }

    #[test]
    fn cloud_and_live_need_their_own_consent_and_sessions_are_isolated() {
        let mut s = svc();
        let w = win("game.exe", "Game");
        s.consent_mut().grant("kira", Purpose::ContinuousDesktop);
        s.set_mode("kira", Mode::Eye).unwrap();
        let t = Duration::from_secs(1);
        assert_eq!(
            s.submit("kira", Some(&w), vec![1], &[], false, true, t),
            Admission::Dropped("cloud_consent_missing".into())
        );
        assert_eq!(
            s.submit("kira", Some(&w), vec![1], &[], true, false, t),
            Admission::Dropped("live_consent_missing".into())
        );
        assert_eq!(
            s.submit("ren", Some(&w), vec![1], &[], false, false, t),
            Admission::Dropped("vision_mode_off".into())
        );
    }

    #[test]
    fn modes_never_act_and_ocr_is_bounded_and_privacy_checked() {
        let mut s = svc();
        s.consent_mut().grant("kira", Purpose::ContinuousDesktop);
        s.set_mode("kira", Mode::Eye).unwrap();
        assert!(s.authorize_action("kira", Action::Observe).is_ok());
        for a in [Action::Click, Action::TypeText, Action::LaunchProcess] {
            assert_eq!(s.authorize_action("kira", a), Err("vision_modes_cannot_act".into()));
        }
        let w = win("game.exe", "Game");
        let long = "x".repeat(MAX_OCR_CHARS + 50);
        assert_eq!(s.release_ocr("kira", Some(&w), &long).unwrap().chars().count(), MAX_OCR_CHARS);
        assert!(s.release_ocr("kira", Some(&win("keepass.exe", "v")), "pw").is_err());
        assert!(s.release_ocr("ren", Some(&w), "t").is_err());
    }
}

#[test]
fn finished_frames_do_not_accumulate_reservations_or_decisions() {
    let mut o = Orchestrator::new(
        2,
        Duration::from_secs(10_000_000),
        Budget {
            per_minute: 1_000_000,
            min_interval: Duration::ZERO,
        },
    );
    for i in 0..6000u64 {
        let now = Duration::from_secs(i);
        let (j, r) = job(&mut o, "kira", now);
        assert_eq!(r, Route::Analysis);
        assert!(o.enqueue(j));
        let taken = o.take().unwrap();
        o.finish(&taken.context.frame_id);
    }
    assert_eq!(o.bookkeeping_len(), (0, 0));
}
