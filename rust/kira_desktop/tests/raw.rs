//! Absolute-coordinate input: screen bounds, chord parsing, kill switch and button mapping.
use kira_desktop::backend::{BackendError, Element, Rect, WindowInfo};
use kira_desktop::controller::{DesktopError, KillSwitch};
use kira_desktop::raw::{parse_chord, MouseButton, RawInput, ScreenBackend};
use std::sync::atomic::AtomicBool;
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex};

#[derive(Default)]
struct Recorded {
    cursor: (i32, i32),
    moves: Vec<(i32, i32)>,
    clicks: Vec<(i32, i32, MouseButton, u8)>,
    chords: Vec<Vec<String>>,
    typed: Vec<String>,
    user_took_control: bool,
    takeover_probe_fails: bool,
    cursor_probe_fails: bool,
    takeover_after_move: Option<usize>,
    fail_after_move: Option<usize>,
    cancel_on_move: Option<Arc<AtomicBool>>,
    kill_after_move: Option<usize>,
    kill_switch: Option<KillSwitch>,
    releases: usize,
    paths: Vec<Vec<(i32, i32)>>,
    path_active: bool,
    path_samples: usize,
    path_cancel_after_samples: Option<usize>,
    path_cancel_flag: Option<Arc<AtomicBool>>,
    path_fail_at_sample: Option<usize>,
}

#[derive(Clone, Default)]
struct Screen(Arc<Mutex<Recorded>>);

impl ScreenBackend for Screen {
    fn screen_bounds(&self) -> Result<Rect, BackendError> {
        Ok(Rect {
            left: 0,
            top: 0,
            right: 1920,
            bottom: 1080,
        })
    }
    fn cursor_position(&self) -> Result<(i32, i32), BackendError> {
        let state = self.0.lock().unwrap_or_else(|e| e.into_inner());
        if state.cursor_probe_fails {
            return Err(BackendError::Failed("injected cursor probe failure".into()));
        }
        Ok(state.cursor)
    }
    fn move_to(&self, x: i32, y: i32) -> Result<(), BackendError> {
        let mut state = self.0.lock().unwrap_or_else(|e| e.into_inner());
        let next = state.moves.len() + 1;
        if state.fail_after_move == Some(next) {
            return Err(BackendError::Failed("injected movement failure".into()));
        }
        state.moves.push((x, y));
        state.cursor = (x, y);
        if state.takeover_after_move == Some(next) {
            state.user_took_control = true;
        }
        let cancel = if state.moves.len() >= 2 {
            state.cancel_on_move.clone()
        } else {
            None
        };
        let kill = if state.kill_after_move == Some(next) {
            state.kill_switch.clone()
        } else {
            None
        };
        drop(state);
        if let Some(cancel) = cancel {
            cancel.store(true, Ordering::SeqCst);
        }
        if let Some(kill) = kill {
            kill.trip();
        }
        Ok(())
    }
    fn click_at(&self, x: i32, y: i32, button: MouseButton, count: u8) -> Result<(), BackendError> {
        self.0
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clicks
            .push((x, y, button, count));
        Ok(())
    }
    fn drag(&self, _from: (i32, i32), _to: (i32, i32)) -> Result<(), BackendError> {
        Ok(())
    }
    fn path(&self, points: &[(i32, i32)], cancel: &AtomicBool) -> Result<(), BackendError> {
        let (cancel_after, cancel_flag, fail_at) = {
            let mut state = self.0.lock().unwrap_or_else(|e| e.into_inner());
            state.paths.push(points.to_vec());
            state.path_active = true;
            (
                state.path_cancel_after_samples,
                state.path_cancel_flag.clone(),
                state.path_fail_at_sample,
            )
        };
        let mut outcome = Ok(());
        for (index, _) in points.iter().enumerate() {
            if cancel.load(Ordering::SeqCst) {
                outcome = Err(BackendError::Failed("interrupted".into()));
                break;
            }
            if fail_at == Some(index) {
                outcome = Err(BackendError::Failed("injected path failure".into()));
                break;
            }
            self.0
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .path_samples += 1;
            if cancel_after == Some(index + 1) {
                if let Some(flag) = &cancel_flag {
                    flag.store(true, Ordering::SeqCst);
                }
            }
        }
        let mut state = self.0.lock().unwrap_or_else(|e| e.into_inner());
        if state.path_active {
            state.path_active = false;
            state.releases += 1;
        }
        outcome
    }
    fn chord(&self, keys: &[String]) -> Result<(), BackendError> {
        self.0
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .chords
            .push(keys.to_vec());
        Ok(())
    }
    fn type_text(&self, text: &str) -> Result<(), BackendError> {
        self.0
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .typed
            .push(text.to_owned());
        Ok(())
    }
    fn wheel(&self, notches: i32) -> Result<(), BackendError> {
        self.0
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .typed
            .push(format!("wheel {notches}"));
        Ok(())
    }
    fn hold(
        &self,
        keys: &[String],
        duration: std::time::Duration,
        _cancel: &AtomicBool,
    ) -> Result<(), BackendError> {
        let entry = format!("hold {} {}", keys.join("+"), duration.as_millis());
        self.0
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .typed
            .push(entry);
        Ok(())
    }
    fn user_took_control(&self) -> Result<bool, BackendError> {
        let state = self.0.lock().unwrap_or_else(|e| e.into_inner());
        if state.takeover_probe_fails {
            return Err(BackendError::Failed(
                "injected takeover probe failure".into(),
            ));
        }
        Ok(state.user_took_control)
    }
    fn release_all(&self) -> Result<(), BackendError> {
        self.0.lock().unwrap_or_else(|e| e.into_inner()).releases += 1;
        Ok(())
    }
}

fn raw() -> (RawInput, Screen, KillSwitch) {
    let screen = Screen::default();
    let kill = KillSwitch::default();
    (
        RawInput::new(Arc::new(screen.clone()), kill.clone()),
        screen,
        kill,
    )
}

#[test]
fn scroll_and_hold_are_bounded_and_respect_the_kill_switch() {
    let (input, screen, kill) = raw();
    let cancel = AtomicBool::new(false);
    input.scroll_at(10, 10, "up", 99, &cancel).unwrap();
    input.hold_keys("w", 60_000, &cancel).unwrap();
    assert!(input.scroll_at(10, 10, "left", 1, &cancel).is_err());
    assert_eq!(screen.0.lock().unwrap().typed, ["wheel -10", "hold w 5000"]);
    kill.trip();
    assert!(input.hold_keys("w", 100, &cancel).is_err());
}

#[test]
fn move_and_click_reach_the_backend_inside_the_screen() {
    let (input, screen, _kill) = raw();
    let cancel = AtomicBool::new(false);
    input.move_pointer(10, 20, Some(60), &cancel).expect("move");
    input
        .click_at(100, 200, "right", 2, &cancel)
        .expect("click");
    let rec = screen.0.lock().unwrap_or_else(|e| e.into_inner());
    assert!(rec.moves.contains(&(10, 20)));
    assert_eq!(rec.moves.last(), Some(&(100, 200)));
    assert_eq!(rec.clicks, [(100, 200, MouseButton::Right, 2)]);
}

#[test]
fn points_outside_the_screen_and_bad_arguments_are_refused_before_input() {
    let (input, screen, _kill) = raw();
    let cancel = AtomicBool::new(false);
    assert!(input.move_pointer(1920, 0, None, &cancel).is_err());
    assert!(input.move_pointer(-1, 5, None, &cancel).is_err());
    assert!(input.click_at(5, 5, "left", 4, &cancel).is_err());
    assert!(input.click_at(5, 5, "wheel", 1, &cancel).is_err());
    let rec = screen.0.lock().unwrap_or_else(|e| e.into_inner());
    assert!(rec.moves.is_empty() && rec.clicks.is_empty());
}

#[test]
fn a_tripped_kill_switch_blocks_every_raw_action() {
    let (input, screen, kill) = raw();
    let cancel = AtomicBool::new(false);
    kill.trip();
    assert_eq!(
        input.move_pointer(1, 1, None, &cancel),
        Err(DesktopError::Interrupted)
    );
    assert_eq!(
        input.key_combo("ctrl+c", &cancel),
        Err(DesktopError::Interrupted)
    );
    assert_eq!(
        input.type_text("hi", &cancel),
        Err(DesktopError::Interrupted)
    );
    let rec = screen.0.lock().unwrap_or_else(|e| e.into_inner());
    assert!(rec.moves.is_empty() && rec.chords.is_empty() && rec.typed.is_empty());
}

#[test]
fn chords_are_normalised_and_unknown_shapes_are_rejected() {
    assert_eq!(
        parse_chord("Ctrl+Shift+T").expect("chord"),
        ["ctrl", "shift", "t"]
    );
    assert_eq!(parse_chord("alt+f4").expect("chord"), ["alt", "f4"]);
    assert_eq!(parse_chord("enter").expect("chord"), ["enter"]);
    for bad in [
        "",
        "ctrl",
        "ctrl+ctrl+c",
        "a+c",
        "ctrl++",
        "ctrl+alt+shift+win+ctrl+c",
        "ctrl+f13",
        "ctrl+printscreen",
    ] {
        assert!(parse_chord(bad).is_err(), "{bad} should be rejected");
    }
    let (input, screen, _kill) = raw();
    input
        .key_combo("ctrl+c", &AtomicBool::new(false))
        .expect("combo");
    let rec = screen.0.lock().unwrap_or_else(|e| e.into_inner());
    assert_eq!(rec.chords, [vec!["ctrl".to_owned(), "c".to_owned()]]);
}

#[test]
fn scan_lists_windows_with_positions_and_hides_sensitive_ones() {
    use kira_desktop::controller::Controller;
    use kira_desktop::fake::FakeBackend;
    let backend = FakeBackend::default();
    {
        let mut s = backend.state();
        for (handle, title) in [(1u64, "Notepad"), (2u64, "KeePass vault")] {
            s.windows.push(WindowInfo {
                handle,
                pid: 10 + handle as u32,
                started_at: 1,
                title: title.into(),
                visible: true,
            });
        }
        s.elements.push(Element {
            id: "e1".into(),
            role: "Button".into(),
            name: "Save".into(),
            rect: Rect {
                left: 100,
                top: 200,
                right: 140,
                bottom: 220,
            },
            enabled: true,
            secure: false,
        });
        s.elements.push(Element {
            id: "e2".into(),
            role: "Edit".into(),
            name: "Secret".into(),
            rect: Rect {
                left: 0,
                top: 0,
                right: 10,
                bottom: 10,
            },
            enabled: true,
            secure: true,
        });
    }
    let controller = Controller::new(Arc::new(backend), KillSwitch::default());
    let map = controller.scan(&AtomicBool::new(false)).expect("scan");
    assert!(map.contains("window|Notepad"));
    assert!(map.contains("Button|Save|120,210|40x20"), "{map}");
    assert!(map.contains("hidden: sensitive window"));
    assert!(!map.contains("Secret") && !map.contains("KeePass"));
}

#[test]
fn pointer_motion_uses_intermediate_eased_samples_and_reaches_the_exact_target() {
    let (input, screen, _kill) = raw();
    screen.0.lock().unwrap_or_else(|e| e.into_inner()).cursor = (100, 100);
    input
        .move_pointer(500, 300, Some(240), &AtomicBool::new(false))
        .expect("smooth move");
    let rec = screen.0.lock().unwrap_or_else(|e| e.into_inner());
    assert!(
        (10..=125).contains(&rec.moves.len()),
        "unexpected frame count: {}",
        rec.moves.len()
    );
    assert_eq!(rec.moves.last(), Some(&(500, 300)));
    let first = rec.moves[0];
    assert_ne!(
        first,
        (500, 300),
        "the first sample must not jump to the destination"
    );
    let first_delta = (first.0 - 100).abs() + (first.1 - 100).abs();
    let middle = rec.moves[rec.moves.len() / 2];
    let middle_delta = (middle.0 - rec.moves[rec.moves.len() / 2 - 1].0).abs()
        + (middle.1 - rec.moves[rec.moves.len() / 2 - 1].1).abs();
    let last = rec.moves[rec.moves.len() - 1];
    let previous = rec.moves[rec.moves.len() - 2];
    let last_delta = (last.0 - previous.0).abs() + (last.1 - previous.1).abs();
    assert!(middle_delta > 0, "the trajectory must keep advancing");
    assert!(
        first_delta < middle_delta,
        "ease-in should start slower than the middle"
    );
    assert!(
        last_delta < middle_delta,
        "ease-out should finish slower than the middle"
    );
}

#[test]
fn invalid_move_durations_are_refused_before_any_cursor_input() {
    let (input, screen, _kill) = raw();
    let cancel = AtomicBool::new(false);
    for duration in [Some(-1), Some(59), Some(2_001)] {
        assert!(input.move_pointer(100, 100, duration, &cancel).is_err());
    }
    assert!(screen
        .0
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .moves
        .is_empty());
}

#[test]
fn cancellation_and_user_takeover_stop_a_pointer_trajectory_and_release_input() {
    let (input, screen, _kill) = raw();
    let cancel = Arc::new(AtomicBool::new(false));
    screen
        .0
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .cancel_on_move = Some(cancel.clone());
    assert_eq!(
        input.move_pointer(900, 700, Some(240), &cancel),
        Err(DesktopError::Interrupted)
    );
    {
        let rec = screen.0.lock().unwrap_or_else(|e| e.into_inner());
        assert_eq!(
            rec.moves.len(),
            2,
            "movement should stop on the next frame after cancellation"
        );
        assert!(rec.releases > 0);
    }

    let (input, screen, _kill) = raw();
    screen
        .0
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .takeover_after_move = Some(1);
    assert_eq!(
        input.move_pointer(900, 700, Some(240), &AtomicBool::new(false)),
        Err(DesktopError::UserTookControl)
    );
    let rec = screen.0.lock().unwrap_or_else(|e| e.into_inner());
    assert_eq!(
        rec.moves.len(),
        1,
        "takeover must stop before another sample"
    );
    assert!(rec.releases > 0);
}

#[test]
fn takeover_probe_failure_fails_closed_and_releases_input() {
    let (input, screen, _kill) = raw();
    screen
        .0
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .takeover_probe_fails = true;
    assert_eq!(
        input.move_pointer(900, 700, Some(120), &AtomicBool::new(false)),
        Err(DesktopError::UserTookControl)
    );
    let state = screen.0.lock().unwrap_or_else(|e| e.into_inner());
    assert!(state.moves.is_empty());
    assert!(state.releases > 0);
}

#[test]
fn initial_cursor_position_probe_failure_fails_closed_and_releases_input() {
    let (input, screen, _kill) = raw();
    screen
        .0
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .cursor_probe_fails = true;
    assert_eq!(
        input.move_pointer(900, 700, Some(120), &AtomicBool::new(false)),
        Err(DesktopError::UserTookControl)
    );
    let state = screen.0.lock().unwrap_or_else(|e| e.into_inner());
    assert!(state.moves.is_empty());
    assert!(state.releases > 0);
}

#[test]
fn kill_switch_interrupts_an_active_pointer_trajectory_and_releases_input() {
    let (input, screen, kill) = raw();
    {
        let mut state = screen.0.lock().unwrap_or_else(|e| e.into_inner());
        state.kill_after_move = Some(1);
        state.kill_switch = Some(kill.clone());
    }
    assert_eq!(
        input.move_pointer(900, 700, Some(240), &AtomicBool::new(false)),
        Err(DesktopError::Interrupted)
    );
    let rec = screen.0.lock().unwrap_or_else(|e| e.into_inner());
    assert_eq!(
        rec.moves.len(),
        1,
        "the kill switch must stop before the next sample"
    );
    assert!(rec.releases > 0);
}

#[test]
fn backend_failure_stops_the_pointer_trajectory_and_releases_input() {
    let (input, screen, _kill) = raw();
    screen
        .0
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .fail_after_move = Some(2);
    let result = input.move_pointer(900, 700, Some(240), &AtomicBool::new(false));
    assert!(matches!(result, Err(DesktopError::Backend(_))));
    let rec = screen.0.lock().unwrap_or_else(|e| e.into_inner());
    assert_eq!(
        rec.moves.len(),
        1,
        "no further samples after a backend failure"
    );
    assert!(rec.releases > 0);
}

#[test]
fn circle_path_is_closed_ordered_and_smooth() {
    let (input, screen, _kill) = raw();
    let msg = input
        .draw_path("circle:960,540,200", &AtomicBool::new(false))
        .expect("circle");
    assert!(msg.contains("verify"));
    let rec = screen.0.lock().unwrap_or_else(|e| e.into_inner());
    assert_eq!(rec.paths.len(), 1);
    let p = &rec.paths[0];
    assert_eq!(
        p.first(),
        p.last(),
        "a circle starts and ends at the same point"
    );
    assert_eq!(p[0], (1160, 540));
    for w in p.windows(2) {
        let d = f64::from(w[1].0 - w[0].0).hypot(f64::from(w[1].1 - w[0].1));
        assert!(d <= 10.5, "samples must stay about 10 px apart, got {d}");
    }
    assert!(p
        .iter()
        .all(|&(x, y)| (0..1920).contains(&x) && (0..1080).contains(&y)));
}

#[test]
fn polyline_path_keeps_exact_endpoints() {
    let (input, screen, _kill) = raw();
    input
        .draw_path("100,100;300,100;300,300", &AtomicBool::new(false))
        .expect("polyline");
    let rec = screen.0.lock().unwrap_or_else(|e| e.into_inner());
    let p = &rec.paths[0];
    assert_eq!(p[0], (100, 100));
    assert_eq!(*p.last().unwrap(), (300, 300));
}

#[test]
fn path_rejects_off_screen_bad_and_oversized_specs_without_input() {
    let (input, screen, _kill) = raw();
    let cancel = AtomicBool::new(false);
    for spec in [
        "circle:100,100,500",
        "100,100;5000,100",
        "circle:1,1",
        "100,100",
        "a,b;c,d",
        "circle:960,540,1",
    ] {
        assert!(input.draw_path(spec, &cancel).is_err(), "{spec}");
    }
    let many = (0..65)
        .map(|i| format!("{},100", 10 + i))
        .collect::<Vec<_>>()
        .join(";");
    assert!(input.draw_path(&many, &cancel).is_err());
    let rec = screen.0.lock().unwrap_or_else(|e| e.into_inner());
    assert!(rec.paths.is_empty() && rec.moves.is_empty());
}

#[test]
fn path_is_blocked_by_takeover_and_kill_switch() {
    let (input, screen, kill) = raw();
    screen
        .0
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .user_took_control = true;
    assert_eq!(
        input.draw_path("100,100;200,200", &AtomicBool::new(false)),
        Err(DesktopError::UserTookControl)
    );
    screen
        .0
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .user_took_control = false;
    kill.trip();
    assert_eq!(
        input.draw_path("100,100;200,200", &AtomicBool::new(false)),
        Err(DesktopError::Interrupted)
    );
    assert!(screen
        .0
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .paths
        .is_empty());
}

#[test]
fn path_cancellation_mid_gesture_stops_samples_and_releases_left_button() {
    let (input, screen, _kill) = raw();
    let cancel = Arc::new(AtomicBool::new(false));
    {
        let mut state = screen.0.lock().unwrap_or_else(|e| e.into_inner());
        state.path_cancel_after_samples = Some(2);
        state.path_cancel_flag = Some(cancel.clone());
    }
    assert_eq!(
        input.draw_path("100,100;500,500", &cancel),
        Err(DesktopError::Interrupted)
    );
    let state = screen.0.lock().unwrap_or_else(|e| e.into_inner());
    assert_eq!(
        state.path_samples, 2,
        "no samples may be sent after cancellation"
    );
    assert!(
        !state.path_active,
        "the Kira-owned left button must be released"
    );
    assert!(state.releases > 0);
}

#[test]
fn path_backend_failure_mid_gesture_releases_left_button() {
    let (input, screen, _kill) = raw();
    {
        let mut state = screen.0.lock().unwrap_or_else(|e| e.into_inner());
        state.path_fail_at_sample = Some(2);
    }
    let result = input.draw_path("100,100;500,500", &AtomicBool::new(false));
    assert!(matches!(result, Err(DesktopError::Backend(_))));
    let state = screen.0.lock().unwrap_or_else(|e| e.into_inner());
    assert_eq!(
        state.path_samples, 2,
        "no samples may be sent after a backend failure"
    );
    assert!(
        !state.path_active,
        "the Kira-owned left button must be released"
    );
    assert!(state.releases > 0);
}
