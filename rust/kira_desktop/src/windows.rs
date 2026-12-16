//! Windows backend: foreground identity, bounded UIA snapshot, SendInput. UNVERIFIED on Windows.
//! Element ids are `index:role:name` from a fresh bounded walk, so any tree change makes the old id
//! unresolvable (stale), never silently retargeted. Text is never logged.
use crate::backend::*;
use crate::controller::KillSwitch;
use windows::Win32::Foundation::{HWND, RECT};
use windows::Win32::System::Com::{CoCreateInstance, CoInitializeEx, CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED};
use windows::Win32::UI::Accessibility::{CUIAutomation, IUIAutomation, TreeScope_Descendants};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, INPUT_MOUSE, KEYBDINPUT, KEYEVENTF_KEYUP, KEYEVENTF_UNICODE,
    MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP, MOUSEINPUT,
};
use windows::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, GetWindowTextW, GetWindowThreadProcessId, SetCursorPos};

const UIA_EDIT_CONTROL_TYPE: i32 = 50004;

pub struct WindowsBackend {
    kill: KillSwitch,
}

impl WindowsBackend {
    pub fn new(kill: KillSwitch) -> Self {
        Self { kill }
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

fn walk(window: &WindowId, max: usize) -> Result<Vec<Element>, BackendError> {
    let auto = automation()?;
    // SAFETY: plain COM calls on interfaces we own; every failure maps to BackendError.
    unsafe {
        let root = auto.ElementFromHandle(HWND(window.handle as isize)).map_err(fail)?;
        let cond = auto.CreateTrueCondition().map_err(fail)?;
        let all = root.FindAll(TreeScope_Descendants, &cond).map_err(fail)?;
        let n = all.Length().map_err(fail)?.max(0) as usize;
        let mut out = Vec::new();
        for i in 0..n.min(max) {
            let el = all.GetElement(i as i32).map_err(fail)?;
            let name = el.CurrentName().map(|b| b.to_string()).unwrap_or_default();
            let ct = el.CurrentControlType().map(|c| c.0).unwrap_or(0);
            let r: RECT = el.CurrentBoundingRectangle().unwrap_or_default();
            let enabled = el.CurrentIsEnabled().map(|b| b.as_bool()).unwrap_or(false);
            let password = el.CurrentIsPassword().map(|b| b.as_bool()).unwrap_or(false);
            // Fail closed: an edit whose password flag is unreadable is treated as secure.
            let unreadable = ct == UIA_EDIT_CONTROL_TYPE && el.CurrentIsPassword().is_err();
            let role = role(ct);
            out.push(Element {
                id: format!("{i}:{role}:{name}"),
                role: role.into(),
                name,
                rect: Rect { left: r.left, top: r.top, right: r.right, bottom: r.bottom },
                enabled,
                secure: password || unreadable,
            });
        }
        Ok(out)
    }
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

impl DesktopBackend for WindowsBackend {
    fn foreground(&self) -> Result<WindowId, BackendError> {
        // SAFETY: Win32 queries with valid buffers.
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
        Ok(walk(window, crate::controller::MAX_NODES)?.into_iter().find(|e| e.id == id))
    }

    fn click(&self, x: i32, y: i32) -> Result<(), BackendError> {
        if self.kill.tripped() {
            return Err(BackendError::Failed("interrupted".into()));
        }
        // SAFETY: plain Win32 call.
        unsafe { SetCursorPos(x, y).map_err(fail)? };
        send(&[mouse(MOUSEEVENTF_LEFTDOWN)])?;
        send(&[mouse(MOUSEEVENTF_LEFTUP)])
    }

    fn type_text(&self, text: &str) -> Result<(), BackendError> {
        for u in text.encode_utf16() {
            if self.kill.tripped() {
                let _ = self.release_all();
                return Err(BackendError::Failed("interrupted".into()));
            }
            send(&[unit(u, false), unit(u, true)])?;
        }
        Ok(())
    }

    fn release_all(&self) -> Result<(), BackendError> {
        // Keys are always sent as down+up pairs; releasing the left button covers a half-done click.
        send(&[mouse(MOUSEEVENTF_LEFTUP)])
    }
}
