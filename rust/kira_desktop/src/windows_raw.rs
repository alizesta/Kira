//! Windows implementation of [`crate::raw::ScreenBackend`]: absolute pointer moves, clicks with any
//! button, key chords, drags and typing through SendInput. UNVERIFIED on Windows.
use crate::backend::{
    clamp_pointer_tolerance_px, has_unowned_pressed_key, BackendError, PointerToleranceProvider,
    Rect, DEFAULT_POINTER_TOLERANCE_PX,
};
use crate::controller::KillSwitch;
use crate::raw::{
    trajectory_point, trajectory_steps, MouseButton, ScreenBackend, DEFAULT_DRAG_DURATION_MS,
};
use std::sync::atomic::{AtomicBool, AtomicU16, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant};
use windows::Win32::Foundation::POINT;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, INPUT_MOUSE, KEYBDINPUT,
    KEYEVENTF_KEYUP, KEYEVENTF_UNICODE, MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP,
    MOUSEEVENTF_MIDDLEDOWN, MOUSEEVENTF_MIDDLEUP, MOUSEEVENTF_RIGHTDOWN, MOUSEEVENTF_RIGHTUP,
    MOUSEEVENTF_WHEEL, MOUSEINPUT, MOUSE_EVENT_FLAGS, VIRTUAL_KEY,
};
use windows::Win32::UI::WindowsAndMessaging::{
    GetCursorPos, GetSystemMetrics, SetCursorPos, SM_CXVIRTUALSCREEN, SM_CYVIRTUALSCREEN,
    SM_XVIRTUALSCREEN, SM_YVIRTUALSCREEN,
};

/// After this long without AOne input the pointer position is no longer compared.
const BASELINE_WINDOW: Duration = Duration::from_secs(2);

pub struct WindowsScreen {
    kill: KillSwitch,
    pointer_tolerance: PointerToleranceProvider,
    expected: Mutex<Option<((i32, i32), Instant)>>,
    /// Virtual-key code for the single mouse button AOne currently owns, or zero.
    held_mouse_button: AtomicU16,
    /// Keys held by a Kira-generated chord; user keys are never stored here.
    held_keys: Mutex<Vec<u16>>,
    /// Unicode key-downs retained until a successful matching key-up.
    held_text_units: Mutex<Vec<u16>>,
}

impl WindowsScreen {
    pub fn new(kill: KillSwitch) -> Self {
        Self::with_tolerance_provider(kill, std::sync::Arc::new(|| DEFAULT_POINTER_TOLERANCE_PX))
    }

    pub fn with_tolerance_provider(
        kill: KillSwitch,
        pointer_tolerance: PointerToleranceProvider,
    ) -> Self {
        Self {
            kill,
            pointer_tolerance,
            expected: Mutex::new(None),
            held_mouse_button: AtomicU16::new(0),
            held_keys: Mutex::new(Vec::new()),
            held_text_units: Mutex::new(Vec::new()),
        }
    }

    fn set_expected(&self, x: i32, y: i32) {
        *self.expected.lock().unwrap_or_else(|e| e.into_inner()) = Some(((x, y), Instant::now()));
    }

    fn pointer_moved_by_user(&self) -> Result<bool, BackendError> {
        let baseline = *self.expected.lock().unwrap_or_else(|e| e.into_inner());
        let Some(((ex, ey), at)) = baseline else {
            let mut point = POINT::default();
            // SAFETY: `GetCursorPos` writes one POINT through a valid pointer to a local we own.
            unsafe { GetCursorPos(&mut point).map_err(fail)? };
            self.set_expected(point.x, point.y);
            return Ok(false);
        };
        let mut point = POINT::default();
        // SAFETY: `GetCursorPos` writes one POINT through a valid pointer to a local we own.
        unsafe { GetCursorPos(&mut point).map_err(fail)? };
        if at.elapsed() > BASELINE_WINDOW {
            // Expire idle baselines rather than attributing old pointer movement to a new action.
            self.set_expected(point.x, point.y);
            return Ok(false);
        }
        let tolerance = clamp_pointer_tolerance_px(i64::from((self.pointer_tolerance)()));
        let moved =
            point.x.abs_diff(ex) > tolerance as u32 || point.y.abs_diff(ey) > tolerance as u32;
        if !moved {
            // Keep the same coordinates, but extend the observation window while an action polls.
            let mut expected = self.expected.lock().unwrap_or_else(|e| e.into_inner());
            if let Some(((current_x, current_y), _)) = *expected {
                if current_x == ex && current_y == ey {
                    *expected = Some(((ex, ey), Instant::now()));
                }
            }
        }
        Ok(moved)
    }

    /// Keyboard and mouse probes fail closed. Only inputs in the Kira-owned sets are ignored.
    fn user_takeover_detected(&self, kira_pressed_keys: &[u16]) -> bool {
        if self.pointer_moved_by_user().unwrap_or(true) {
            return true;
        }
        let owned_button = self.held_mouse_button.load(Ordering::SeqCst);
        for key in [0x01_i32, 0x02, 0x04, 0x05, 0x06] {
            if unsafe { GetAsyncKeyState(key) } < 0 && key as u16 != owned_button {
                return true;
            }
        }
        let mut owned_keys = self
            .held_keys
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone();
        owned_keys.extend_from_slice(kira_pressed_keys);
        let pressed: Vec<u16> = (0x08_u16..=0xFE)
            .filter(|key| unsafe { GetAsyncKeyState(i32::from(*key)) } < 0)
            .collect();
        has_unowned_pressed_key(&pressed, &owned_keys)
    }

    fn release_owned_inputs(&self) -> Result<(), BackendError> {
        let button = self.held_mouse_button.load(Ordering::SeqCst);
        let keys = self
            .held_keys
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone();
        let text_units = self
            .held_text_units
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone();
        let mut inputs =
            Vec::with_capacity(keys.len() + text_units.len() + if button != 0 { 1 } else { 0 });
        let mouse_up = match button {
            0x01 => Some(MOUSEEVENTF_LEFTUP),
            0x02 => Some(MOUSEEVENTF_RIGHTUP),
            0x04 => Some(MOUSEEVENTF_MIDDLEUP),
            _ => None,
        };
        if let Some(flag) = mouse_up {
            inputs.push(mouse(flag));
        }
        for value in text_units.iter().rev() {
            inputs.push(unit(*value, true));
        }
        for key in keys.iter().rev() {
            inputs.push(vkey(*key, true));
        }
        if inputs.is_empty() {
            return Ok(());
        }
        send(&inputs)?;
        self.held_mouse_button.store(0, Ordering::SeqCst);
        self.held_keys
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clear();
        self.held_text_units
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clear();
        Ok(())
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
        Anonymous: INPUT_0 {
            mi: MOUSEINPUT {
                dx: 0,
                dy: 0,
                mouseData: 0,
                dwFlags: flags,
                time: 0,
                dwExtraInfo: 0,
            },
        },
    }
}

fn vkey(code: u16, up: bool) -> INPUT {
    INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: VIRTUAL_KEY(code),
                wScan: 0,
                dwFlags: if up {
                    KEYEVENTF_KEYUP
                } else {
                    Default::default()
                },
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
            ki: KEYBDINPUT {
                wVk: VIRTUAL_KEY(0),
                wScan: u,
                dwFlags: flags,
                time: 0,
                dwExtraInfo: 0,
            },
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
    fn focused_window(&self) -> Option<(u64, u32)> {
        // SAFETY: the handle is checked for null and `pid` is valid for the duration of the call.
        unsafe {
            let window = windows::Win32::UI::WindowsAndMessaging::GetForegroundWindow();
            if window.0 == 0 {
                return None;
            }
            let mut pid = 0u32;
            windows::Win32::UI::WindowsAndMessaging::GetWindowThreadProcessId(
                window,
                Some(&mut pid),
            );
            Some((window.0 as u64, pid))
        }
    }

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
        Ok(Rect {
            left: x,
            top: y,
            right: x + w,
            bottom: y + h,
        })
    }

    fn cursor_position(&self) -> Result<(i32, i32), BackendError> {
        let mut point = POINT::default();
        // SAFETY: GetCursorPos writes one POINT through a valid pointer to a local we own.
        unsafe { GetCursorPos(&mut point).map_err(fail)? };
        Ok((point.x, point.y))
    }

    fn move_to(&self, x: i32, y: i32) -> Result<(), BackendError> {
        self.check_kill()?;
        if self.user_takeover_detected(&[]) {
            return Err(BackendError::UserTookControl);
        }
        self.place(x, y)
    }

    fn click_at(&self, x: i32, y: i32, button: MouseButton, count: u8) -> Result<(), BackendError> {
        self.check_kill()?;
        let (down, up) = match button {
            MouseButton::Left => (MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP),
            MouseButton::Right => (MOUSEEVENTF_RIGHTDOWN, MOUSEEVENTF_RIGHTUP),
            MouseButton::Middle => (MOUSEEVENTF_MIDDLEDOWN, MOUSEEVENTF_MIDDLEUP),
        };
        if self.user_takeover_detected(&[]) {
            return Err(BackendError::UserTookControl);
        }
        self.place(x, y)?;
        for n in 0..count.clamp(1, 3) {
            if n > 0 {
                std::thread::sleep(Duration::from_millis(50));
            }
            if self.user_takeover_detected(&[]) {
                let _ = self.release_owned_inputs();
                return Err(BackendError::UserTookControl);
            }
            self.held_mouse_button.store(
                match button {
                    MouseButton::Left => 1,
                    MouseButton::Right => 2,
                    MouseButton::Middle => 4,
                },
                Ordering::SeqCst,
            );
            if let Err(error) = send(&[mouse(down)]) {
                let _ = self.release_owned_inputs();
                return Err(error);
            }
            if self.user_takeover_detected(&[]) {
                let _ = self.release_owned_inputs();
                return Err(BackendError::UserTookControl);
            }
            if let Err(error) = send(&[mouse(up)]) {
                let _ = self.release_owned_inputs();
                return Err(error);
            }
            self.held_mouse_button.store(0, Ordering::SeqCst);
        }
        Ok(())
    }

    fn drag(&self, from: (i32, i32), to: (i32, i32)) -> Result<(), BackendError> {
        self.check_kill()?;
        if self.user_takeover_detected(&[]) {
            return Err(BackendError::UserTookControl);
        }
        self.place(from.0, from.1)?;
        if self.user_takeover_detected(&[]) {
            return Err(BackendError::UserTookControl);
        }
        self.held_mouse_button.store(1, Ordering::SeqCst);
        if let Err(error) = send(&[mouse(MOUSEEVENTF_LEFTDOWN)]) {
            let _ = self.release_owned_inputs();
            return Err(error);
        }
        let steps = trajectory_steps(DEFAULT_DRAG_DURATION_MS);
        let started = Instant::now();
        let mut result = Ok(());
        for step in 1..=steps {
            if self.kill.tripped() {
                result = Err(BackendError::Failed("interrupted".into()));
                break;
            }
            if self.user_takeover_detected(&[]) {
                result = Err(BackendError::UserTookControl);
                break;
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
        // Release only the button AOne acquired; never synthesize an up for a user-held button.
        result.and(self.release_owned_inputs())
    }

    fn path(&self, points: &[(i32, i32)], cancel: &AtomicBool) -> Result<(), BackendError> {
        self.check_kill()?;
        if cancel.load(Ordering::SeqCst) {
            return Err(BackendError::Failed("interrupted".into()));
        }
        let Some(first) = points.first() else {
            return Err(BackendError::Failed("empty path".into()));
        };
        if self.user_takeover_detected(&[]) {
            return Err(BackendError::UserTookControl);
        }
        self.place(first.0, first.1)?;
        if cancel.load(Ordering::SeqCst) || self.kill.tripped() {
            let _ = self.release_owned_inputs();
            return Err(BackendError::Failed("interrupted".into()));
        }
        self.held_mouse_button.store(1, Ordering::SeqCst);
        if let Err(error) = send(&[mouse(MOUSEEVENTF_LEFTDOWN)]) {
            let _ = self.release_owned_inputs();
            return Err(error);
        }
        let mut result = Ok(());
        for (x, y) in &points[1..] {
            if cancel.load(Ordering::SeqCst) || self.kill.tripped() {
                result = Err(BackendError::Failed("interrupted".into()));
                break;
            }
            if self.user_takeover_detected(&[]) {
                result = Err(BackendError::UserTookControl);
                break;
            }
            if let Err(error) = self.place(*x, *y) {
                result = Err(error);
                break;
            }
            std::thread::sleep(Duration::from_millis(8));
        }
        // Release only the button AOne acquired on every exit path; never a user-held button.
        result.and(self.release_owned_inputs())
    }

    fn chord(&self, keys: &[String]) -> Result<(), BackendError> {
        self.check_kill()?;
        let mut codes = Vec::with_capacity(keys.len());
        for key in keys {
            codes
                .push(chord_vk(key).ok_or_else(|| BackendError::Failed("key not allowed".into()))?);
        }
        if codes.is_empty() {
            return Err(BackendError::Failed("empty key combination".into()));
        }
        // Own each successful key-down and check for foreign keys between chord components.
        let mut pressed: Vec<u16> = Vec::new();
        let mut result = Ok(());
        for code in &codes {
            if self.user_takeover_detected(&pressed) {
                result = Err(BackendError::UserTookControl);
                break;
            }
            self.held_keys
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .push(*code);
            if let Err(error) = send(&[vkey(*code, false)]) {
                result = Err(error);
                break;
            }
            pressed.push(*code);
            if self.user_takeover_detected(&pressed) {
                result = Err(BackendError::UserTookControl);
                break;
            }
        }
        result.and(self.release_owned_inputs())
    }

    fn wheel(&self, notches: i32) -> Result<(), BackendError> {
        self.check_kill()?;
        if self.user_takeover_detected(&[]) {
            return Err(BackendError::UserTookControl);
        }
        // One notch is WHEEL_DELTA (120); positive mouseData scrolls up.
        send(&[INPUT {
            r#type: INPUT_MOUSE,
            Anonymous: INPUT_0 {
                mi: MOUSEINPUT {
                    dx: 0,
                    dy: 0,
                    mouseData: notches.saturating_mul(-120) as u32,
                    dwFlags: MOUSEEVENTF_WHEEL,
                    time: 0,
                    dwExtraInfo: 0,
                },
            },
        }])
    }

    fn hold(
        &self,
        keys: &[String],
        duration: Duration,
        cancel: &AtomicBool,
    ) -> Result<(), BackendError> {
        self.check_kill()?;
        let mut codes = Vec::with_capacity(keys.len());
        for key in keys {
            codes
                .push(chord_vk(key).ok_or_else(|| BackendError::Failed("key not allowed".into()))?);
        }
        let mut pressed: Vec<u16> = Vec::new();
        let mut result = Ok(());
        for code in &codes {
            self.held_keys
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .push(*code);
            if let Err(error) = send(&[vkey(*code, false)]) {
                result = Err(error);
                break;
            }
            pressed.push(*code);
        }
        let started = std::time::Instant::now();
        while result.is_ok() && started.elapsed() < duration {
            if cancel.load(Ordering::SeqCst) || self.kill.tripped() {
                result = Err(BackendError::Failed("interrupted".into()));
            } else if self.user_takeover_detected(&pressed) {
                result = Err(BackendError::UserTookControl);
            } else {
                std::thread::sleep(Duration::from_millis(16));
            }
        }
        result.and(self.release_owned_inputs())
    }

    fn type_text(&self, text: &str) -> Result<(), BackendError> {
        for u in text.encode_utf16() {
            if let Err(error) = self.check_kill() {
                let _ = self.release_owned_inputs();
                return Err(error);
            }
            if self.user_takeover_detected(&[]) {
                let _ = self.release_owned_inputs();
                return Err(BackendError::UserTookControl);
            }
            self.held_text_units
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .push(u);
            if let Err(error) = send(&[unit(u, false)]) {
                let _ = self.release_owned_inputs();
                return Err(error);
            }
            // KEYEVENTF_UNICODE is represented by VK_PACKET in keyboard state queries.
            if self.user_takeover_detected(&[0xE7]) {
                let _ = self.release_owned_inputs();
                return Err(BackendError::UserTookControl);
            }
            if let Err(error) = send(&[unit(u, true)]) {
                let _ = self.release_owned_inputs();
                return Err(error);
            }
            let mut held = self
                .held_text_units
                .lock()
                .unwrap_or_else(|e| e.into_inner());
            if let Some(index) = held.iter().rposition(|value| *value == u) {
                held.remove(index);
            }
        }
        Ok(())
    }

    fn user_took_control(&self) -> Result<bool, BackendError> {
        Ok(self.user_takeover_detected(&[]))
    }

    fn release_all(&self) -> Result<(), BackendError> {
        self.release_owned_inputs()
    }
}
