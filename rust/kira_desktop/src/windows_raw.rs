//! Windows implementation of [`crate::raw::ScreenBackend`]: absolute pointer moves, clicks with any
//! button, key chords, drags and typing through SendInput. UNVERIFIED on Windows.
use crate::backend::{BackendError, Rect};
use crate::controller::KillSwitch;
use crate::raw::{trajectory_point, trajectory_steps, MouseButton, ScreenBackend, DEFAULT_DRAG_DURATION_MS};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant};
use windows::Win32::Foundation::POINT;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, INPUT_MOUSE, KEYBDINPUT, KEYEVENTF_KEYUP,
    KEYEVENTF_UNICODE, MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP, MOUSEEVENTF_MIDDLEDOWN, MOUSEEVENTF_MIDDLEUP,
    MOUSEEVENTF_RIGHTDOWN, MOUSEEVENTF_RIGHTUP, MOUSEINPUT, MOUSE_EVENT_FLAGS, VIRTUAL_KEY, VK_LBUTTON,
};
use windows::Win32::UI::WindowsAndMessaging::{
    GetCursorPos, GetSystemMetrics, SetCursorPos, SM_CXVIRTUALSCREEN, SM_CYVIRTUALSCREEN, SM_XVIRTUALSCREEN,
    SM_YVIRTUALSCREEN,
};

/// How far the pointer may drift from where Kira left it before the user is assumed to have taken over.
const TAKEOVER_TOLERANCE_PX: i32 = 8;
/// After this long without Kira input the pointer position is no longer compared.
const BASELINE_WINDOW: Duration = Duration::from_secs(2);

pub struct WindowsScreen {
    kill: KillSwitch,
    expected: Mutex<Option<((i32, i32), Instant)>>,
    /// True only while Kira itself holds the left button (inside `drag`).
    button_down: AtomicBool,
}

impl WindowsScreen {
    pub fn new(kill: KillSwitch) -> Self {
        Self { kill, expected: Mutex::new(None), button_down: AtomicBool::new(false) }
    }

    fn set_expected(&self, x: i32, y: i32) {
        *self.expected.lock().unwrap_or_else(|e| e.into_inner()) = Some(((x, y), Instant::now()));
    }

    fn pointer_moved_by_user(&self) -> Result<bool, BackendError> {
        let Some(((ex, ey), at)) = *self.expected.lock().unwrap_or_else(|e| e.into_inner()) else {
            return Ok(false);
        };
        if at.elapsed() > BASELINE_WINDOW {
            return Ok(false);
        }
        let mut p = POINT::default();
        // SAFETY: `GetCursorPos` writes one POINT through a valid pointer to a local we own.
        unsafe { GetCursorPos(&mut p).map_err(fail)? };
        Ok((p.x - ex).abs() > TAKEOVER_TOLERANCE_PX || (p.y - ey).abs() > TAKEOVER_TOLERANCE_PX)
    }

    fn check_kill(&self) -> Result<(), BackendError> {
        if self.kill.tripped() {
            Err(BackendError::Failed("interrupted".into()))
        } else {
            Ok(())
        }
    }

    fn place(&self, x: i32, y: i32) -> Result<(), BackendError> {
        // SAFETY: `SetCursorPos` takes plain integer coordinates and no pointers; failure is
        // mapped to `BackendError::Failed` without dereferencing anything.
        unsafe { SetCursorPos(x, y).map_err(fail)? };
        self.set_expected(x, y);
        Ok(())
    }
}

fn fail<E>(_: E) -> BackendError {
    BackendError::Failed("windows input call failed".into())
}

fn send(inputs: &[INPUT]) -> Result<(), BackendError> {
    // SAFETY: slice of fully initialised INPUT structs.
    let sent = unsafe { SendInput(inputs, std::mem::size_of::<INPUT>() as i32) };
    if sent as usize == inputs.len() {
        Ok(())
    } else {
        Err(BackendError::Failed("input was blocked or partial".into()))
    }
}

fn mouse(flags: MOUSE_EVENT_FLAGS) -> INPUT {
    INPUT {
        r#type: INPUT_MOUSE,
        Anonymous: INPUT_0 { mi: MOUSEINPUT { dx: 0, dy: 0, mouseData: 0, dwFlags: flags, time: 0, dwExtraInfo: 0 } },
    }
}

fn vkey(code: u16, up: bool) -> INPUT {
    INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: VIRTUAL_KEY(code),
                wScan: 0,
                dwFlags: if up { KEYEVENTF_KEYUP } else { Default::default() },
                time: 0,
                dwExtraInfo: 0,
            },
        },
    }
}

fn unit(u: u16, up: bool) -> INPUT {
    let mut flags = KEYEVENTF_UNICODE;
    if up {
        flags |= KEYEVENTF_KEYUP;
    }
    INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT { wVk: VIRTUAL_KEY(0), wScan: u, dwFlags: flags, time: 0, dwExtraInfo: 0 },
        },
    }
}

/// Virtual-key code for one chord token (see `raw::parse_chord`); `None` for anything unknown.
fn chord_vk(token: &str) -> Option<u16> {
    let named = match token {
        "ctrl" => 0x11,
        "shift" => 0x10,
        "alt" => 0x12,
        "win" => 0x5B,
        "insert" => 0x2D,
        "enter" => 0x0D,
        "tab" => 0x09,
        "escape" => 0x1B,
        "backspace" => 0x08,
        "delete" => 0x2E,
        "space" => 0x20,
        "up" => 0x26,
        "down" => 0x28,
        "left" => 0x25,
        "right" => 0x27,
        "home" => 0x24,
        "end" => 0x23,
        "pageup" => 0x21,
        "pagedown" => 0x22,
        _ => 0,
    };
    if named != 0 {
        return Some(named);
    }
    if let Some(n) = token.strip_prefix('f').and_then(|n| n.parse::<u16>().ok()) {
        if (1..=12).contains(&n) {
            return Some(0x70 + n - 1);
        }
    }
    let mut chars = token.chars();
    match (chars.next(), chars.next()) {
        (Some(c), None) if c.is_ascii_digit() => Some(c as u16),
        (Some(c), None) if c.is_ascii_lowercase() => Some(c.to_ascii_uppercase() as u16),
        _ => None,
    }
}

impl ScreenBackend for WindowsScreen {
    fn screen_bounds(&self) -> Result<Rect, BackendError> {
        // SAFETY: `GetSystemMetrics` takes a plain metric index and returns an integer.
        let (x, y, w, h) = unsafe {
            (
                GetSystemMetrics(SM_XVIRTUALSCREEN),
                GetSystemMetrics(SM_YVIRTUALSCREEN),
                GetSystemMetrics(SM_CXVIRTUALSCREEN),
                GetSystemMetrics(SM_CYVIRTUALSCREEN),
            )
        };
        if w <= 0 || h <= 0 {
            return Err(BackendError::Failed("screen size unavailable".into()));
        }
        Ok(Rect { left: x, top: y, right: x + w, bottom: y + h })
    }

    fn cursor_position(&self) -> Result<(i32, i32), BackendError> {
        let mut point = POINT::default();
        // SAFETY: GetCursorPos writes one POINT through a valid pointer to a local we own.
        unsafe { GetCursorPos(&mut point).map_err(fail)? };
        Ok((point.x, point.y))
    }

    fn move_to(&self, x: i32, y: i32) -> Result<(), BackendError> {
        self.check_kill()?;
        self.place(x, y)
    }

    fn click_at(&self, x: i32, y: i32, button: MouseButton, count: u8) -> Result<(), BackendError> {
        self.check_kill()?;
        let (down, up) = match button {
            MouseButton::Left => (MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP),
            MouseButton::Right => (MOUSEEVENTF_RIGHTDOWN, MOUSEEVENTF_RIGHTUP),
            MouseButton::Middle => (MOUSEEVENTF_MIDDLEDOWN, MOUSEEVENTF_MIDDLEUP),
        };
        self.place(x, y)?;
        for n in 0..count.clamp(1, 3) {
            if n > 0 {
                std::thread::sleep(Duration::from_millis(50));
            }
            send(&[mouse(down)])?;
            send(&[mouse(up)])?;
        }
        Ok(())
    }

    fn drag(&self, from: (i32, i32), to: (i32, i32)) -> Result<(), BackendError> {
        self.check_kill()?;
        self.place(from.0, from.1)?;
        send(&[mouse(MOUSEEVENTF_LEFTDOWN)])?;
        self.button_down.store(true, Ordering::SeqCst);
        let steps = trajectory_steps(DEFAULT_DRAG_DURATION_MS);
        let started = Instant::now();
        let mut result = Ok(());
        for step in 1..=steps {
            if self.kill.tripped() {
                result = Err(BackendError::Failed("interrupted".into()));
                break;
            }
            match self.pointer_moved_by_user() {
                Ok(false) => {}
                Ok(true) => {
                    result = Err(BackendError::UserTookControl);
                    break;
                }
                Err(error) => {
                    result = Err(error);
                    break;
                }
            }
            let (x, y) = trajectory_point(from, to, step, steps);
            if let Err(error) = self.place(x, y) {
                result = Err(error);
                break;
            }
            let due = Duration::from_millis(DEFAULT_DRAG_DURATION_MS * step as u64 / steps as u64);
            if let Some(remaining) = due.checked_sub(started.elapsed()) {
                std::thread::sleep(remaining);
            }
        }
        // The button is released on every path, including failure and kill.
        let released = send(&[mouse(MOUSEEVENTF_LEFTUP)]);
        self.button_down.store(false, Ordering::SeqCst);
        result.and(released)
    }

    fn chord(&self, keys: &[String]) -> Result<(), BackendError> {
        self.check_kill()?;
        let mut codes = Vec::with_capacity(keys.len());
        for key in keys {
            codes.push(chord_vk(key).ok_or_else(|| BackendError::Failed("key not allowed".into()))?);
        }
        if codes.is_empty() {
            return Err(BackendError::Failed("empty key combination".into()));
        }
        // Every key that went down is released in reverse order, even after a failure.
        let mut pressed: Vec<u16> = Vec::new();
        let mut result = Ok(());
        for code in &codes {
            if let Err(e) = send(&[vkey(*code, false)]) {
                result = Err(e);
                break;
            }
            pressed.push(*code);
        }
        for code in pressed.iter().rev() {
            let released = send(&[vkey(*code, true)]);
            if result.is_ok() {
                result = released;
            }
        }
        result
    }

    fn type_text(&self, text: &str) -> Result<(), BackendError> {
        for u in text.encode_utf16() {
            self.check_kill()?;
            if self.pointer_moved_by_user()? {
                let _ = self.release_all();
                return Err(BackendError::UserTookControl);
            }
            send(&[unit(u, false), unit(u, true)])?;
        }
        Ok(())
    }

    fn user_took_control(&self) -> Result<bool, BackendError> {
        if self.pointer_moved_by_user()? {
            return Ok(true);
        }
        // A left button that is down while Kira is not holding it belongs to the user.
        // SAFETY: `GetAsyncKeyState` takes a plain virtual-key code and returns a value.
        let down = unsafe { GetAsyncKeyState(i32::from(VK_LBUTTON.0)) } < 0;
        Ok(down && !self.button_down.load(Ordering::SeqCst))
    }

    fn release_all(&self) -> Result<(), BackendError> {
        send(&[mouse(MOUSEEVENTF_LEFTUP), mouse(MOUSEEVENTF_RIGHTUP), mouse(MOUSEEVENTF_MIDDLEUP)])
    }
}
