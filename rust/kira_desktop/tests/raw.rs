//! Absolute-coordinate input: screen bounds, chord parsing, kill switch and button mapping.
use kira_desktop::backend::{BackendError, Element, Rect, WindowInfo};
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

#[test]
fn scan_lists_windows_with_positions_and_hides_sensitive_ones() {
    use kira_desktop::controller::Controller;
    use kira_desktop::fake::FakeBackend;
    let backend = FakeBackend::default();
    {
        let mut s = backend.state();
        for (handle, title) in [(1u64, "Notepad"), (2u64, "KeePass vault")] {
            s.windows.push(WindowInfo { handle, pid: 10 + handle as u32, started_at: 1, title: title.into(), visible: true });
        }
        s.elements.push(Element {
            id: "e1".into(),
            role: "Button".into(),
            name: "Save".into(),
            rect: Rect { left: 100, top: 200, right: 140, bottom: 220 },
            enabled: true,
            secure: false,
        });
        s.elements.push(Element {
            id: "e2".into(),
            role: "Edit".into(),
            name: "Secret".into(),
            rect: Rect { left: 0, top: 0, right: 10, bottom: 10 },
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
