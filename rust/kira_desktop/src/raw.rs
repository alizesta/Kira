//! Absolute-coordinate mouse and full-keyboard input for owner-approved screen control.
//! Unlike the element-targeted `Controller` tools, these act on screen coordinates and on whatever
//! window is focused. They share the same kill switch, takeover probe and release-on-failure rules,
//! and every capability built on them is `Elevated`, so the Authorizer still asks the owner.
use crate::backend::{BackendError, Rect};
use crate::controller::{DesktopError, KillSwitch, ALLOWED_KEYS, MAX_TYPE_CHARS};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

/// Mouse button for absolute-coordinate clicks.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum MouseButton {
    Left,
    Right,
    Middle,
}

/// The OS boundary for absolute-coordinate input. Windows implements it in `windows_raw`; tests
/// use a recording fake. Separate from `DesktopBackend` so element-targeted control is untouched.
pub trait ScreenBackend: Send + Sync {
    /// The whole virtual screen (all monitors) in screen coordinates.
    fn screen_bounds(&self) -> Result<Rect, BackendError>;
    /// Move the pointer without pressing anything.
    fn move_to(&self, x: i32, y: i32) -> Result<(), BackendError>;
    /// Move to the point and press `button` `count` times (1..=3).
    fn click_at(&self, x: i32, y: i32, button: MouseButton, count: u8) -> Result<(), BackendError>;
    /// Left-button drag; the button is always released.
    fn drag(&self, from: (i32, i32), to: (i32, i32)) -> Result<(), BackendError>;
    /// Press a chord from `parse_chord` and release it in reverse order.
    fn chord(&self, keys: &[String]) -> Result<(), BackendError>;
    /// Type Unicode text into the focused window.
    fn type_text(&self, text: &str) -> Result<(), BackendError>;
    /// True when the user moved the pointer away from where Kira last put it, or holds a button.
    fn user_took_control(&self) -> Result<bool, BackendError> {
        Ok(false)
    }
    /// Release any held key or mouse button. Safe to call at any time.
    fn release_all(&self) -> Result<(), BackendError>;
}

/// Most presses of one button in a single click action (3 = triple click).
pub const MAX_CLICKS: u32 = 3;
/// Most modifier keys held in one chord.
pub const MAX_CHORD_MODIFIERS: usize = 4;
const MODIFIERS: &[&str] = &["ctrl", "shift", "alt", "win"];
const FUNCTION_KEYS: &[&str] = &["f1", "f2", "f3", "f4", "f5", "f6", "f7", "f8", "f9", "f10", "f11", "f12"];

fn failure(message: &str) -> DesktopError {
    DesktopError::Backend(message.into())
}

fn convert(e: BackendError) -> DesktopError {
    match e {
        BackendError::Unavailable => failure("desktop control unavailable"),
        BackendError::Failed(m) => DesktopError::Backend(m),
        BackendError::UserTookControl => DesktopError::UserTookControl,
    }
}

fn is_plain_key(key: &str) -> bool {
    let mut chars = key.chars();
    let single = matches!((chars.next(), chars.next()), (Some(c), None) if c.is_ascii_alphanumeric());
    single || ALLOWED_KEYS.contains(&key) || key == "insert" || FUNCTION_KEYS.contains(&key)
}

/// Parse `ctrl+shift+t` style text into lower-case tokens: up to four distinct modifiers
/// (ctrl, shift, alt, win) followed by exactly one key (a letter, digit, F1-F12, or a name from
/// `ALLOWED_KEYS`/`insert`).
pub fn parse_chord(spec: &str) -> Result<Vec<String>, DesktopError> {
    let bad = || {
        failure("key combination not allowed; use up to four modifiers (ctrl, shift, alt, win) then one key, like ctrl+c")
    };
    let tokens: Vec<String> = spec.split('+').map(|t| t.trim().to_ascii_lowercase()).collect();
    let Some((key, modifiers)) = tokens.split_last() else {
        return Err(bad());
    };
    if modifiers.len() > MAX_CHORD_MODIFIERS || !is_plain_key(key) {
        return Err(bad());
    }
    for (i, m) in modifiers.iter().enumerate() {
        if !MODIFIERS.contains(&m.as_str()) || modifiers[..i].contains(m) {
            return Err(bad());
        }
    }
    Ok(tokens)
}

fn parse_button(button: &str) -> Result<MouseButton, DesktopError> {
    match button {
        "left" => Ok(MouseButton::Left),
        "right" => Ok(MouseButton::Right),
        "middle" => Ok(MouseButton::Middle),
        _ => Err(failure("button must be left, right or middle")),
    }
}

pub struct RawInput {
    backend: Arc<dyn ScreenBackend>,
    kill: KillSwitch,
}

impl RawInput {
    pub fn new(backend: Arc<dyn ScreenBackend>, kill: KillSwitch) -> Self {
        Self { backend, kill }
    }

    /// Same rules as `Controller::guarded`: kill switch, cancel and takeover are checked before
    /// input, and everything is released after a failure or interruption.
    fn guarded<T>(
        &self,
        cancel: &AtomicBool,
        f: impl FnOnce() -> Result<T, BackendError>,
    ) -> Result<T, DesktopError> {
        if cancel.load(Ordering::SeqCst) || self.kill.tripped() {
            let _ = self.backend.release_all();
            return Err(DesktopError::Interrupted);
        }
        if self.backend.user_took_control().unwrap_or(true) {
            let _ = self.backend.release_all();
            return Err(DesktopError::UserTookControl);
        }
        let out = f();
        if cancel.load(Ordering::SeqCst) || self.kill.tripped() || out.is_err() {
            let _ = self.backend.release_all();
        }
        out.map_err(convert)
    }

    /// Reject any point outside the virtual screen before the backend sees it.
    fn on_screen(&self, x: i64, y: i64) -> Result<(i32, i32), DesktopError> {
        let off = || failure("coordinates are outside the screen; call desktop_screen for its size");
        let bounds = self.backend.screen_bounds().map_err(convert)?;
        let x = i32::try_from(x).map_err(|_| off())?;
        let y = i32::try_from(y).map_err(|_| off())?;
        if x < bounds.left || x >= bounds.right || y < bounds.top || y >= bounds.bottom {
            return Err(off());
        }
        Ok((x, y))
    }

    pub fn screen(&self) -> Result<String, DesktopError> {
        let b = self.backend.screen_bounds().map_err(convert)?;
        Ok(format!(
            "screen left={} top={} width={} height={}",
            b.left,
            b.top,
            b.right - b.left,
            b.bottom - b.top
        ))
    }

    pub fn move_pointer(&self, x: i64, y: i64, cancel: &AtomicBool) -> Result<String, DesktopError> {
        let (x, y) = self.on_screen(x, y)?;
        self.guarded(cancel, || self.backend.move_to(x, y))?;
        Ok(format!("moved pointer to {x},{y}"))
    }

    pub fn click_at(
        &self,
        x: i64,
        y: i64,
        button: &str,
        count: u32,
        cancel: &AtomicBool,
    ) -> Result<String, DesktopError> {
        let button_kind = parse_button(button)?;
        if !(1..=MAX_CLICKS).contains(&count) {
            return Err(failure("count must be 1 to 3"));
        }
        let (x, y) = self.on_screen(x, y)?;
        self.guarded(cancel, || self.backend.click_at(x, y, button_kind, count as u8))?;
        Ok(format!("{button} clicked {count}x at {x},{y}"))
    }

    pub fn drag_between(
        &self,
        from: (i64, i64),
        to: (i64, i64),
        cancel: &AtomicBool,
    ) -> Result<String, DesktopError> {
        let a = self.on_screen(from.0, from.1)?;
        let b = self.on_screen(to.0, to.1)?;
        self.guarded(cancel, || self.backend.drag(a, b))?;
        Ok(format!("dragged from {},{} to {},{}", a.0, a.1, b.0, b.1))
    }

    pub fn key_combo(&self, keys: &str, cancel: &AtomicBool) -> Result<String, DesktopError> {
        let chord = parse_chord(keys)?;
        self.guarded(cancel, || self.backend.chord(&chord))?;
        Ok(format!("pressed {}", chord.join("+")))
    }

    /// Type into whichever window currently has focus; no element is targeted.
    pub fn type_text(&self, text: &str, cancel: &AtomicBool) -> Result<String, DesktopError> {
        let chars = text.chars().count();
        if chars == 0 {
            return Err(failure("text is empty"));
        }
        if chars > MAX_TYPE_CHARS {
            return Err(DesktopError::TooLong);
        }
        self.guarded(cancel, || self.backend.type_text(text))?;
        Ok(format!("typed {chars} chars"))
    }
}
