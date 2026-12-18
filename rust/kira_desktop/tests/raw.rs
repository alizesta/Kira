//! Absolute-coordinate input: screen bounds, chord parsing, kill switch and button mapping.
use kira_desktop::backend::{BackendError, Rect};
use kira_desktop::controller::{DesktopError, KillSwitch};
use kira_desktop::raw::{parse_chord, MouseButton, RawInput, ScreenBackend};
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};

#[derive(Default)]
struct Recorded {
    moves: Vec<(i32, i32)>,
    clicks: Vec<(i32, i32, MouseButton, u8)>,
    chords: Vec<Vec<String>>,
    typed: Vec<String>,
}

#[derive(Clone, Default)]
struct Screen(Arc<Mutex<Recorded>>);

impl ScreenBackend for Screen {
    fn screen_bounds(&self) -> Result<Rect, BackendError> {
        Ok(Rect { left: 0, top: 0, right: 1920, bottom: 1080 })
    }
    fn move_to(&self, x: i32, y: i32) -> Result<(), BackendError> {
        self.0.lock().unwrap_or_else(|e| e.into_inner()).moves.push((x, y));
        Ok(())
    }
    fn click_at(&self, x: i32, y: i32, button: MouseButton, count: u8) -> Result<(), BackendError> {
        self.0.lock().unwrap_or_else(|e| e.into_inner()).clicks.push((x, y, button, count));
        Ok(())
    }
    fn drag(&self, _from: (i32, i32), _to: (i32, i32)) -> Result<(), BackendError> {
        Ok(())
    }
    fn chord(&self, keys: &[String]) -> Result<(), BackendError> {
        self.0.lock().unwrap_or_else(|e| e.into_inner()).chords.push(keys.to_vec());
        Ok(())
    }
    fn type_text(&self, text: &str) -> Result<(), BackendError> {
        self.0.lock().unwrap_or_else(|e| e.into_inner()).typed.push(text.to_owned());
        Ok(())
    }
    fn release_all(&self) -> Result<(), BackendError> {
        Ok(())
    }
}

fn raw() -> (RawInput, Screen, KillSwitch) {
    let screen = Screen::default();
    let kill = KillSwitch::default();
    (RawInput::new(Arc::new(screen.clone()), kill.clone()), screen, kill)
}

#[test]
fn move_and_click_reach_the_backend_inside_the_screen() {
    let (input, screen, _kill) = raw();
    let cancel = AtomicBool::new(false);
    input.move_pointer(10, 20, &cancel).expect("move");
    input.click_at(100, 200, "right", 2, &cancel).expect("click");
    let rec = screen.0.lock().unwrap_or_else(|e| e.into_inner());
    assert_eq!(rec.moves, [(10, 20)]);
    assert_eq!(rec.clicks, [(100, 200, MouseButton::Right, 2)]);
}

#[test]
fn points_outside_the_screen_and_bad_arguments_are_refused_before_input() {
    let (input, screen, _kill) = raw();
    let cancel = AtomicBool::new(false);
    assert!(input.move_pointer(1920, 0, &cancel).is_err());
    assert!(input.move_pointer(-1, 5, &cancel).is_err());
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
    assert_eq!(input.move_pointer(1, 1, &cancel), Err(DesktopError::Interrupted));
    assert_eq!(input.key_combo("ctrl+c", &cancel), Err(DesktopError::Interrupted));
    assert_eq!(input.type_text("hi", &cancel), Err(DesktopError::Interrupted));
    let rec = screen.0.lock().unwrap_or_else(|e| e.into_inner());
    assert!(rec.moves.is_empty() && rec.chords.is_empty() && rec.typed.is_empty());
}

#[test]
fn chords_are_normalised_and_unknown_shapes_are_rejected() {
    assert_eq!(parse_chord("Ctrl+Shift+T").expect("chord"), ["ctrl", "shift", "t"]);
    assert_eq!(parse_chord("alt+f4").expect("chord"), ["alt", "f4"]);
    assert_eq!(parse_chord("enter").expect("chord"), ["enter"]);
    for bad in ["", "ctrl", "ctrl+ctrl+c", "a+c", "ctrl++", "ctrl+alt+shift+win+ctrl+c", "ctrl+f13", "ctrl+printscreen"] {
        assert!(parse_chord(bad).is_err(), "{bad} should be rejected");
    }
    let (input, screen, _kill) = raw();
    input.key_combo("ctrl+c", &AtomicBool::new(false)).expect("combo");
    let rec = screen.0.lock().unwrap_or_else(|e| e.into_inner());
    assert_eq!(rec.chords, [vec!["ctrl".to_owned(), "c".to_owned()]]);
}
