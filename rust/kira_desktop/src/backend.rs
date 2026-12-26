//! The OS boundary. Windows implements it with UI Automation; tests use `fake::FakeBackend`.

use std::sync::Arc;

/// Runtime setting provider shared by both Windows input adapters. Read on every takeover
/// sample so live Settings changes take effect without reconstructing the desktop tools.
pub type PointerToleranceProvider = Arc<dyn Fn() -> i32 + Send + Sync>;

pub const DEFAULT_POINTER_TOLERANCE_PX: i32 = 8;
pub const MIN_POINTER_TOLERANCE_PX: i32 = 2;
pub const MAX_POINTER_TOLERANCE_PX: i32 = 32;

/// Clamp an externally configured pointer-drift threshold to a safe, finite range.
pub fn clamp_pointer_tolerance_px(value: i64) -> i32 {
    value.clamp(
        i64::from(MIN_POINTER_TOLERANCE_PX),
        i64::from(MAX_POINTER_TOLERANCE_PX),
    ) as i32
}

/// True when any currently-held keyboard key is not one of AOne's own held chord keys.
pub(crate) fn has_unowned_pressed_key(currently_pressed: &[u16], kira_pressed: &[u16]) -> bool {
    currently_pressed.iter().any(|key| {
        // Windows also reports the left-hand code (LSHIFT, LCONTROL, LMENU) when a generic
        // modifier is injected, so AOne's own ctrl+c looked like the user taking over.
        let generic = match key {
            0xA0 => 0x10,
            0xA2 => 0x11,
            0xA4 => 0x12,
            other => *other,
        };
        !kira_pressed.contains(key) && !kira_pressed.contains(&generic)
    })
}

#[cfg(test)]
mod takeover_tests {
    use super::*;

    #[test]
    fn pointer_tolerance_is_bounded() {
        assert_eq!(clamp_pointer_tolerance_px(-100), MIN_POINTER_TOLERANCE_PX);
        assert_eq!(clamp_pointer_tolerance_px(8), 8);
        assert_eq!(clamp_pointer_tolerance_px(500), MAX_POINTER_TOLERANCE_PX);
    }

    #[test]
    fn owned_chord_keys_are_not_mistaken_for_user_takeover() {
        assert!(!has_unowned_pressed_key(&[0x11, 0x43], &[0x11, 0x43]));
        assert!(has_unowned_pressed_key(&[0x11, 0x43, 0x41], &[0x11, 0x43]));
        assert!(!has_unowned_pressed_key(&[], &[]));
        assert!(!has_unowned_pressed_key(&[0x11, 0xA2, 0x43], &[0x11, 0x43]));
        assert!(has_unowned_pressed_key(&[0xA2], &[]));
        assert!(has_unowned_pressed_key(&[0x11, 0xA3], &[0x11]));
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Rect {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

impl Rect {
    pub fn center(&self) -> (i32, i32) {
        (
            self.left + (self.right - self.left) / 2,
            self.top + (self.bottom - self.top) / 2,
        )
    }
    pub fn is_empty(&self) -> bool {
        self.right <= self.left || self.bottom <= self.top
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct WindowId {
    pub handle: u64,
    pub pid: u32,
    pub title: String,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Element {
    pub id: String,
    pub role: String,
    pub name: String,
    pub rect: Rect,
    pub enabled: bool,
    /// Password/secure control: never listed, never typed into or clicked.
    pub secure: bool,
}

/// An application discovered from a trusted OS registration source. The locator is
/// private to the backend/controller and is never exposed to the model.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct AppLaunchTarget {
    pub display_name: String,
    pub locator: String,
}

/// A process observed in the current interactive Windows session.
/// started_at is the process creation FILETIME used to detect PID reuse.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ProcessInfo {
    pub pid: u32,
    pub name: String,
    pub started_at: u64,
}

/// A top-level window observed in the current interactive desktop.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct WindowInfo {
    pub handle: u64,
    pub pid: u32,
    /// Creation FILETIME of the owning process; prevents HWND/PID reuse from retargeting.
    pub started_at: u64,
    pub title: String,
    pub visible: bool,
}

#[derive(Debug, Eq, PartialEq)]
pub enum BackendError {
    Unavailable,
    Failed(String),
    /// The user moved the pointer or pressed a button that AOne did not (OPT-056).
    UserTookControl,
}

/// How `DesktopBackend::activate` pressed a control (OPT-055).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Activation {
    /// The control's Invoke pattern ran; the pointer did not move.
    Invoked,
    /// The control's Toggle pattern ran; the pointer did not move.
    Toggled,
    /// The control exposes no pattern. Nothing was pressed and nothing changed, so the caller
    /// may press it with the pointer instead.
    NoPattern,
}

pub trait DesktopBackend: Send + Sync {
    fn foreground(&self) -> Result<WindowId, BackendError>;
    /// Bounded snapshot of the window's UI Automation tree (at most `max` elements).
    fn snapshot(&self, window: &WindowId, max: usize) -> Result<Vec<Element>, BackendError>;
    /// Fresh lookup of one element by id; `None` if it no longer exists.
    fn element(&self, window: &WindowId, id: &str) -> Result<Option<Element>, BackendError>;
    fn click(&self, x: i32, y: i32) -> Result<(), BackendError>;
    /// Press a control through its UI Automation Invoke/Toggle pattern without moving the user's
    /// pointer (OPT-055). `expected` is the freshly revalidated element: the backend must re-check
    /// the foreground window and that the live control still matches it (name, role, rectangle,
    /// enabled, not secure) immediately before pressing, and refuse with `Err` otherwise.
    /// `Ok(NoPattern)` means nothing was pressed. Any `Err` is final: after an uncertain press the
    /// control may already have fired, so the caller never retries it through the pointer.
    fn activate(&self, window: &WindowId, expected: &Element) -> Result<Activation, BackendError> {
        let _ = (window, expected);
        Ok(Activation::NoPattern)
    }
    fn type_text(&self, text: &str) -> Result<(), BackendError>;
    /// Type into `window`, checking the foreground HWND/PID before every Unicode scalar.
    /// OS backends should override this to keep the check adjacent to each native key event.
    fn type_text_in(&self, window: &WindowId, text: &str) -> Result<(), BackendError> {
        for character in text.chars() {
            let foreground = self.foreground()?;
            if foreground.handle != window.handle || foreground.pid != window.pid {
                return Err(BackendError::Failed(
                    "focus changed while typing; stopped".into(),
                ));
            }
            self.type_text(&character.to_string())?;
        }
        Ok(())
    }
    /// Press and release one named key from `controller::ALLOWED_KEYS`.
    fn key(&self, key: &str) -> Result<(), BackendError>;
    /// Left-button drag from one point to another; the button is always released.
    fn drag(&self, from: (i32, i32), to: (i32, i32)) -> Result<(), BackendError>;
    /// Turn the mouse wheel at the current pointer position; positive notches scroll down.
    /// The pointer is not moved (OPT-057).
    fn scroll(&self, notches: i32) -> Result<(), BackendError> {
        let _ = notches;
        Err(BackendError::Unavailable)
    }
    /// Start one program or folder from the fixed `controller::OPEN_APPS` allowlist. The
    /// controller validates the id; backends must still refuse anything they do not know.
    fn open_app(&self, id: &str) -> Result<(), BackendError> {
        let _ = id;
        Err(BackendError::Unavailable)
    }
    /// Discover installed applications from bounded, trusted OS registration sources.
    fn discover_apps(
        &self,
        max: usize,
        query: Option<&str>,
    ) -> Result<Vec<AppLaunchTarget>, BackendError> {
        let _ = (max, query);
        Err(BackendError::Unavailable)
    }
    /// Launch only a target returned by the latest discovery operation. The backend revalidates it.
    fn launch_discovered_app(&self, target: &AppLaunchTarget) -> Result<(), BackendError> {
        let _ = target;
        Err(BackendError::Unavailable)
    }
    /// Bounded list of processes owned by the current interactive Windows session.
    fn processes(&self, max: usize) -> Result<Vec<ProcessInfo>, BackendError> {
        let _ = max;
        Err(BackendError::Unavailable)
    }
    /// Bounded list of top-level windows on the current interactive desktop.
    fn windows(&self, max: usize) -> Result<Vec<WindowInfo>, BackendError> {
        let _ = max;
        Err(BackendError::Unavailable)
    }
    /// Focus a previously observed window after validating its HWND/PID identity.
    fn activate_window(&self, window: &WindowInfo) -> Result<(), BackendError> {
        let _ = window;
        Err(BackendError::Unavailable)
    }
    /// Gracefully request closure of a previously observed window and verify it disappears.
    fn close_window(
        &self,
        window: &WindowInfo,
        cancel: &std::sync::atomic::AtomicBool,
    ) -> Result<(), BackendError> {
        let _ = (window, cancel);
        Err(BackendError::Unavailable)
    }
    /// Gracefully close a previously observed process (and verify exit); never force-kill it.
    fn close_process(
        &self,
        process: &ProcessInfo,
        cancel: &std::sync::atomic::AtomicBool,
    ) -> Result<(), BackendError> {
        let _ = (process, cancel);
        Err(BackendError::Unavailable)
    }
    /// Release any held key or mouse button. Must be safe to call at any time.
    fn release_all(&self) -> Result<(), BackendError>;
    /// True when the user moved the pointer or has an unowned mouse/keyboard key held.
    /// Called before every input; errors are treated as takeover by the Controller (OPT-056).
    fn user_took_control(&self) -> Result<bool, BackendError> {
        Ok(false)
    }
}
