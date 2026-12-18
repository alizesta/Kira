//! Windows backend: foreground identity, bounded UIA snapshot, SendInput. UNVERIFIED on Windows.
//! Element ids are `index:role:name` from a fresh bounded walk, so any tree change makes the old id
//! unresolvable (stale), never silently retargeted. Text is never logged.
use crate::backend::*;
use crate::controller::KillSwitch;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use windows::Win32::Foundation::{HWND, POINT, RECT};
use windows::Win32::System::Com::{CoCreateInstance, CoInitializeEx, CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED};
use windows::Win32::UI::Accessibility::{CUIAutomation, IUIAutomation, IUIAutomationElement, IUIAutomationTreeWalker};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, INPUT_MOUSE, KEYBDINPUT, KEYEVENTF_KEYUP, KEYEVENTF_UNICODE,
    MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP, MOUSEEVENTF_WHEEL, MOUSEINPUT, VIRTUAL_KEY, VK_LBUTTON, GetAsyncKeyState,
};
use windows::Win32::UI::WindowsAndMessaging::{GetCursorPos, GetForegroundWindow, GetWindowTextW, GetWindowThreadProcessId, SetCursorPos};

const UIA_EDIT_CONTROL_TYPE: i32 = 50004;

/// How far (px) the pointer may differ from where Kira last put it before it counts as the user
/// moving it. Absorbs rounding from DPI scaling; a safe default, not yet a setting.
const TAKEOVER_TOLERANCE_PX: i32 = 8;
/// A baseline older than this is ignored: between separate commands the user may legitimately
/// use the mouse, so only movement inside one action sequence counts as a takeover.
const BASELINE_WINDOW: std::time::Duration = std::time::Duration::from_secs(2);

pub struct WindowsBackend {
    kill: KillSwitch,
    /// Where Kira last placed the pointer; `None` until Kira has moved it (OPT-056).
    expected: Mutex<Option<((i32, i32), std::time::Instant)>>,
    /// True only while Kira itself holds the left button (inside `drag`).
    kira_button_down: AtomicBool,
}

impl WindowsBackend {
    pub fn new(kill: KillSwitch) -> Self {
        Self { kill, expected: Mutex::new(None), kira_button_down: AtomicBool::new(false) }
    }

    fn set_expected(&self, x: i32, y: i32) {
        *self.expected.lock().unwrap_or_else(|e| e.into_inner()) = Some(((x, y), std::time::Instant::now()));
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
}

fn fail<E>(_: E) -> BackendError {
    BackendError::Failed("windows automation call failed".into())
}

fn role(t: i32) -> &'static str {
    match t {
        50000 => "button",
        50004 => "edit",
        50005 => "link",
        50011 => "menuitem",
        50002 => "checkbox",
        50013 => "radiobutton",
        50003 => "combobox",
        50020 => "text",
        _ => "other",
    }
}

fn automation() -> Result<IUIAutomation, BackendError> {
    // SAFETY: COM init is per-thread and idempotent for our purposes; a mode mismatch error is fine.
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER).map_err(fail)
    }
}

/// Time budget for one snapshot walk. A big browser tree must not stall the turn.
const SNAPSHOT_BUDGET: std::time::Duration = std::time::Duration::from_millis(600);
/// Deepest level followed; real UIs are far shallower and this stops runaway trees.
const MAX_DEPTH: usize = 40;
/// Elements visited (kept or skipped) per walk, so a tree of hidden nodes cannot spin forever.
const MAX_VISITED: usize = 4000;

struct Walk<'a> {
    auto: &'a IUIAutomation,
    walker: &'a IUIAutomationTreeWalker,
    deadline: std::time::Instant,
    max: usize,
    visited: usize,
    out: Vec<Element>,
}

fn interactive(role: &str) -> bool {
    !matches!(role, "text" | "other")
}

/// True when the element at the centre of `el` is `el` itself or one of its descendants.
/// Any failure keeps the element: only a positive "something else is on top" drops it.
fn on_top(w: &Walk<'_>, el: &IUIAutomationElement, r: &RECT) -> bool {
    let (cx, cy) = ((r.left + r.right) / 2, (r.top + r.bottom) / 2);
    // SAFETY: plain COM calls on interfaces we own.
    unsafe {
        let Ok(mut hit) = w.auto.ElementFromPoint(POINT { x: cx, y: cy }) else { return true };
        for _ in 0..8 {
            if w.auto.CompareElements(&hit, el).map(|b| b.as_bool()).unwrap_or(true) {
                return true;
            }
            match w.walker.GetParentElement(&hit) {
                Ok(parent) => hit = parent,
                Err(_) => return false,
            }
        }
        false
    }
}

fn visit(w: &mut Walk<'_>, el: &IUIAutomationElement, depth: usize) {
    // SAFETY: plain COM calls on interfaces we own; every failure just skips the element.
    unsafe {
        let mut child = w.walker.GetFirstChildElement(el).ok();
        while let Some(c) = child {
            if w.out.len() >= w.max || w.visited >= MAX_VISITED || std::time::Instant::now() >= w.deadline {
                return;
            }
            w.visited += 1;
            // An offscreen element hides its whole subtree from the user: skip both.
            let offscreen = c.CurrentIsOffscreen().map(|b| b.as_bool()).unwrap_or(false);
            if !offscreen {
                let r: RECT = c.CurrentBoundingRectangle().unwrap_or_default();
                let ct = c.CurrentControlType().map(|x| x.0).unwrap_or(0);
                let role = role(ct);
                let sized = r.right > r.left && r.bottom > r.top;
                if sized && (!interactive(role) || on_top(w, &c, &r)) {
                    let name = c.CurrentName().map(|b| b.to_string()).unwrap_or_default();
                    let enabled = c.CurrentIsEnabled().map(|b| b.as_bool()).unwrap_or(false);
                    let password = c.CurrentIsPassword().map(|b| b.as_bool()).unwrap_or(false);
                    // Fail closed: an edit whose password flag is unreadable is treated as secure.
                    let unreadable = ct == UIA_EDIT_CONTROL_TYPE && c.CurrentIsPassword().is_err();
                    let i = w.out.len();
                    w.out.push(Element {
                        id: format!("{i}:{role}:{name}"),
                        role: role.into(),
                        name,
                        rect: Rect { left: r.left, top: r.top, right: r.right, bottom: r.bottom },
                        enabled,
                        secure: password || unreadable,
                    });
                }
                if depth < MAX_DEPTH {
                    visit(w, &c, depth + 1);
                }
            }
            child = w.walker.GetNextSiblingElement(&c).ok();
        }
    }
}

/// Bounded walk of the control view: node cap, time budget, offscreen and covered controls
/// dropped. `budget` is longer for revalidation so ids stay stable between snapshot and use.
fn walk_with(window: &WindowId, max: usize, budget: std::time::Duration) -> Result<Vec<Element>, BackendError> {
    let auto = automation()?;
    // SAFETY: plain COM calls on interfaces we own; every failure maps to BackendError.
    unsafe {
        let root = auto.ElementFromHandle(HWND(window.handle as isize)).map_err(fail)?;
        let walker = auto.ControlViewWalker().map_err(fail)?;
        let mut w = Walk {
            auto: &auto,
            walker: &walker,
            deadline: std::time::Instant::now() + budget,
            max,
            visited: 0,
            out: Vec::new(),
        };
        visit(&mut w, &root, 0);
        Ok(w.out)
    }
}

fn walk(window: &WindowId, max: usize) -> Result<Vec<Element>, BackendError> {
    walk_with(window, max, SNAPSHOT_BUDGET)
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

fn mouse(flags: windows::Win32::UI::Input::KeyboardAndMouse::MOUSE_EVENT_FLAGS) -> INPUT {
    INPUT {
        r#type: INPUT_MOUSE,
        Anonymous: INPUT_0 { mi: MOUSEINPUT { dx: 0, dy: 0, mouseData: 0, dwFlags: flags, time: 0, dwExtraInfo: 0 } },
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
                wVk: windows::Win32::UI::Input::KeyboardAndMouse::VIRTUAL_KEY(0),
                wScan: u,
                dwFlags: flags,
                time: 0,
                dwExtraInfo: 0,
            },
        },
    }
}

fn vk(key: &str) -> Option<u16> {
    Some(match key {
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
        _ => return None,
    })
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

/// Global kill hotkey Ctrl+Alt+Pause (`RegisterHotKey` on a dedicated message-loop thread). Each press
/// toggles the switch. Returns false if the hotkey is taken. UNVERIFIED on Windows.
pub fn spawn_kill_hotkey(kill: KillSwitch) -> bool {
    use windows::Win32::UI::Input::KeyboardAndMouse::{RegisterHotKey, MOD_ALT, MOD_CONTROL, MOD_NOREPEAT};
    use windows::Win32::UI::WindowsAndMessaging::{GetMessageW, MSG, WM_HOTKEY};
    let (tx, rx) = std::sync::mpsc::channel();
    let spawned = std::thread::Builder::new().name("kira-desktop-kill-hotkey".into()).spawn(move || {
        // SAFETY: registers on this thread's queue, then pumps only its own messages.
        let ok = unsafe { RegisterHotKey(HWND(0), 1, MOD_CONTROL | MOD_ALT | MOD_NOREPEAT, 0x13) }.is_ok();
        let _ = tx.send(ok);
        if !ok {
            return;
        }
        let mut msg = MSG::default();
        // SAFETY: valid MSG buffer; loop ends when GetMessageW reports quit/error.
        while unsafe { GetMessageW(&mut msg, HWND(0), 0, 0) }.0 > 0 {
            if msg.message == WM_HOTKEY {
                if kill.tripped() {
                    kill.reset();
                } else {
                    kill.trip();
                }
            }
        }
    });
    spawned.is_ok() && rx.recv().unwrap_or(false)
}

impl DesktopBackend for WindowsBackend {
    fn foreground(&self) -> Result<WindowId, BackendError> {
        // SAFETY: `GetForegroundWindow` returns a window handle or null (checked); `pid` and
        // the 256-element UTF-16 buffer are valid for the duration of the Win32 calls, and
        // `GetWindowTextW`'s returned length is clamped before slicing `buf`.
        unsafe {
            let h = GetForegroundWindow();
            if h.0 == 0 {
                return Err(BackendError::Unavailable);
            }
            let mut pid = 0u32;
            GetWindowThreadProcessId(h, Some(&mut pid));
            let mut buf = [0u16; 256];
            let len = GetWindowTextW(h, &mut buf).max(0) as usize;
            Ok(WindowId { handle: h.0 as u64, pid, title: String::from_utf16_lossy(&buf[..len.min(256)]) })
        }
    }

    fn snapshot(&self, window: &WindowId, max: usize) -> Result<Vec<Element>, BackendError> {
        walk(window, max)
    }

    fn element(&self, window: &WindowId, id: &str) -> Result<Option<Element>, BackendError> {
        Ok(walk_with(window, crate::controller::MAX_NODES, std::time::Duration::from_millis(1500))?.into_iter().find(|e| e.id == id))
    }

    fn click(&self, x: i32, y: i32) -> Result<(), BackendError> {
        if self.kill.tripped() {
            return Err(BackendError::Failed("interrupted".into()));
        }
        // SAFETY: `SetCursorPos` takes plain integer coordinates and no pointers; failure is
        // mapped to `BackendError::Failed` without dereferencing anything.
        unsafe { SetCursorPos(x, y).map_err(fail)? };
        self.set_expected(x, y);
        send(&[mouse(MOUSEEVENTF_LEFTDOWN)])?;
        send(&[mouse(MOUSEEVENTF_LEFTUP)])
    }

    fn type_text(&self, text: &str) -> Result<(), BackendError> {
        for u in text.encode_utf16() {
            if self.kill.tripped() {
                let _ = self.release_all();
                return Err(BackendError::Failed("interrupted".into()));
            }
            if self.pointer_moved_by_user()? {
                let _ = self.release_all();
                return Err(BackendError::UserTookControl);
            }
            send(&[unit(u, false), unit(u, true)])?;
        }
        Ok(())
    }

    fn key(&self, key: &str) -> Result<(), BackendError> {
        if self.kill.tripped() {
            return Err(BackendError::Failed("interrupted".into()));
        }
        let vk = vk(key).ok_or_else(|| BackendError::Failed("key not allowed".into()))?;
        send(&[vkey(vk, false), vkey(vk, true)])
    }

    fn drag(&self, from: (i32, i32), to: (i32, i32)) -> Result<(), BackendError> {
        if self.kill.tripped() {
            return Err(BackendError::Failed("interrupted".into()));
        }
        // SAFETY: `SetCursorPos` takes plain integer coordinates and no pointers; failure is
        // mapped to `BackendError::Failed` and button release below still runs.
        unsafe { SetCursorPos(from.0, from.1).map_err(fail)? };
        self.set_expected(from.0, from.1);
        send(&[mouse(MOUSEEVENTF_LEFTDOWN)])?;
        self.kira_button_down.store(true, Ordering::SeqCst);
        let mut result = Ok(());
        for step in 1..=10 {
            if self.kill.tripped() {
                result = Err(BackendError::Failed("interrupted".into()));
                break;
            }
            // OPT-056: the user grabbing the pointer mid-drag ends the drag; the button is
            // released below on this path like every other.
            match self.pointer_moved_by_user() {
                Ok(false) => {}
                Ok(true) => {
                    result = Err(BackendError::UserTookControl);
                    break;
                }
                Err(e) => {
                    result = Err(e);
                    break;
                }
            }
            let x = from.0 + (to.0 - from.0) * step / 10;
            let y = from.1 + (to.1 - from.1) * step / 10;
            // SAFETY: `SetCursorPos` takes plain integer coordinates and no pointers; an error
            // records a failure and the loop still releases the pressed mouse button.
            if unsafe { SetCursorPos(x, y) }.is_err() {
                result = Err(BackendError::Failed("cursor move failed".into()));
                break;
            }
            self.set_expected(x, y);
            std::thread::sleep(std::time::Duration::from_millis(15));
        }
        // The button is released on every path, including failure and kill.
        let up = send(&[mouse(MOUSEEVENTF_LEFTUP)]);
        self.kira_button_down.store(false, Ordering::SeqCst);
        result.and(up)
    }

    fn scroll(&self, notches: i32) -> Result<(), BackendError> {
        if self.kill.tripped() {
            return Err(BackendError::Failed("interrupted".into()));
        }
        // One notch is WHEEL_DELTA (120). Positive mouseData scrolls UP, so "down" is negative.
        let delta = notches.saturating_mul(-120);
        let input = INPUT {
            r#type: INPUT_MOUSE,
            Anonymous: INPUT_0 {
                mi: MOUSEINPUT { dx: 0, dy: 0, mouseData: delta as u32, dwFlags: MOUSEEVENTF_WHEEL, time: 0, dwExtraInfo: 0 },
            },
        };
        send(&[input])
    }

    fn open_app(&self, id: &str) -> Result<(), BackendError> {
        // Fixed table: no user or model text ever reaches the command line.
        let (program, argument): (&str, Option<&str>) = match id {
            "notepad" => ("notepad.exe", None),
            "calculator" => ("calc.exe", None),
            "paint" => ("mspaint.exe", None),
            "explorer" => ("explorer.exe", None),
            "downloads" => ("explorer.exe", Some("shell:Downloads")),
            "documents" => ("explorer.exe", Some("shell:Personal")),
            _ => return Err(BackendError::Failed("app not allowed".into())),
        };
        let mut command = std::process::Command::new(program);
        if let Some(argument) = argument {
            command.arg(argument);
        }
        // Start the app with a minimal environment: no inherited secrets, only what Windows apps need.
        command.env_clear();
        for name in [
            "SystemRoot", "windir", "SystemDrive", "COMSPEC", "PATHEXT", "PATH", "USERPROFILE", "APPDATA",
            "LOCALAPPDATA", "TEMP", "TMP", "HOMEDRIVE", "HOMEPATH", "USERNAME", "USERDOMAIN", "COMPUTERNAME",
            "ProgramFiles", "ProgramFiles(x86)", "ProgramData", "PUBLIC", "ALLUSERSPROFILE",
        ] {
            if let Some(value) = std::env::var_os(name) {
                command.env(name, value);
            }
        }
        command.spawn().map(|_| ()).map_err(fail)
    }

    fn user_took_control(&self) -> Result<bool, BackendError> {
        if self.pointer_moved_by_user()? {
            return Ok(true);
        }
        // A left button that is down while Kira is not holding it belongs to the user.
        // SAFETY: `GetAsyncKeyState` takes a plain virtual-key code and returns a value.
        let down = unsafe { GetAsyncKeyState(i32::from(VK_LBUTTON.0)) } < 0;
        Ok(down && !self.kira_button_down.load(Ordering::SeqCst))
    }

    fn release_all(&self) -> Result<(), BackendError> {
        // Keys are always sent as down+up pairs; releasing the left button covers a half-done click.
        send(&[mouse(MOUSEEVENTF_LEFTUP)])
    }
}
