//! Deterministic in-memory backend for tests.
use crate::backend::*;
use std::sync::{Arc, Mutex, MutexGuard};

#[derive(Default)]
pub struct FakeState {
    pub window: Option<WindowId>,
    pub elements: Vec<Element>,
    pub clicks: Vec<(i32, i32)>,
    pub keys: Vec<String>,
    pub drags: Vec<((i32, i32), (i32, i32))>,
    pub typed: Vec<String>,
    pub scrolls: Vec<i32>,
    pub opened: Vec<String>,
    pub processes: Vec<ProcessInfo>,
    pub windows: Vec<WindowInfo>,
    pub activated_windows: Vec<String>,
    pub closed_windows: Vec<String>,
    pub closed_processes: Vec<u32>,
    pub fail_close: bool,
    pub releases: u32,
    /// Runs on every `click`/`type_text` before it is recorded (to simulate races).
    pub fail_input: bool,
    /// Simulates the user touching the pointer; stays set until a test clears it.
    pub user_took_control: bool,
    /// Makes the takeover probe itself fail (must fail closed).
    pub probe_fails: bool,
    /// Simulates the user grabbing the pointer right after Kira's next click lands.
    pub takeover_after_click: bool,
}

#[derive(Clone, Default)]
pub struct FakeBackend(pub Arc<Mutex<FakeState>>);

impl FakeBackend {
    pub fn state(&self) -> MutexGuard<'_, FakeState> {
        self.0.lock().unwrap_or_else(|e| e.into_inner())
    }
}

impl DesktopBackend for FakeBackend {
    fn foreground(&self) -> Result<WindowId, BackendError> {
        self.state().window.clone().ok_or(BackendError::Unavailable)
    }
    fn snapshot(&self, _w: &WindowId, max: usize) -> Result<Vec<Element>, BackendError> {
        Ok(self.state().elements.iter().take(max).cloned().collect())
    }
    fn element(&self, _w: &WindowId, id: &str) -> Result<Option<Element>, BackendError> {
        Ok(self.state().elements.iter().find(|e| e.id == id).cloned())
    }
    fn click(&self, x: i32, y: i32) -> Result<(), BackendError> {
        let mut s = self.state();
        if s.fail_input {
            return Err(BackendError::Failed("input failed".into()));
        }
        s.clicks.push((x, y));
        if s.takeover_after_click {
            s.user_took_control = true;
        }
        Ok(())
    }
    fn type_text(&self, text: &str) -> Result<(), BackendError> {
        let mut s = self.state();
        if s.fail_input {
            return Err(BackendError::Failed("input failed".into()));
        }
        s.typed.push(text.to_owned());
        Ok(())
    }
    fn key(&self, key: &str) -> Result<(), BackendError> {
        let mut s = self.state();
        if s.fail_input {
            return Err(BackendError::Failed("input failed".into()));
        }
        s.keys.push(key.to_owned());
        Ok(())
    }
    fn drag(&self, from: (i32, i32), to: (i32, i32)) -> Result<(), BackendError> {
        let mut s = self.state();
        if s.fail_input {
            return Err(BackendError::Failed("input failed".into()));
        }
        s.drags.push((from, to));
        Ok(())
    }
    fn scroll(&self, notches: i32) -> Result<(), BackendError> {
        let mut s = self.state();
        if s.fail_input {
            return Err(BackendError::Failed("input failed".into()));
        }
        s.scrolls.push(notches);
        Ok(())
    }
    fn open_app(&self, id: &str) -> Result<(), BackendError> {
        self.state().opened.push(id.to_owned());
        Ok(())
    }
    fn processes(&self, max: usize) -> Result<Vec<ProcessInfo>, BackendError> {
        Ok(self.state().processes.iter().take(max).cloned().collect())
    }
    fn windows(&self, max: usize) -> Result<Vec<WindowInfo>, BackendError> {
        Ok(self.state().windows.iter().take(max).cloned().collect())
    }
    fn activate_window(&self, window: &WindowInfo) -> Result<(), BackendError> {
        let mut state = self.state();
        let Some(current) = state.windows.iter().find(|item| item.handle == window.handle && item.pid == window.pid && item.started_at == window.started_at) else {
            return Err(BackendError::Failed("window identity changed".into()));
        };
        let entry = format!("{}:{}", current.handle, current.pid);
        state.activated_windows.push(entry);
        Ok(())
    }
    fn close_window(&self, window: &WindowInfo, cancel: &std::sync::atomic::AtomicBool) -> Result<(), BackendError> {
        if cancel.load(std::sync::atomic::Ordering::Acquire) {
            return Err(BackendError::Failed("cancelled".into()));
        }
        let mut state = self.state();
        if state.fail_close {
            return Err(BackendError::Failed("window close was not confirmed".into()));
        }
        let Some(index) = state.windows.iter().position(|item| item.handle == window.handle && item.pid == window.pid && item.started_at == window.started_at) else {
            return Err(BackendError::Failed("window identity changed".into()));
        };
        state.closed_windows.push(format!("{}:{}", window.handle, window.pid));
        state.windows.remove(index);
        Ok(())
    }
    fn close_process(&self, process: &ProcessInfo, cancel: &std::sync::atomic::AtomicBool) -> Result<(), BackendError> {
        if cancel.load(std::sync::atomic::Ordering::Acquire) {
            return Err(BackendError::Failed("cancelled".into()));
        }
        let mut state = self.state();
        if state.fail_close {
            return Err(BackendError::Failed("process exit was not confirmed".into()));
        }
        let Some(index) = state.processes.iter().position(|item| {
            item.pid == process.pid && item.started_at == process.started_at
        }) else {
            return Err(BackendError::Failed("process identity changed".into()));
        };
        state.closed_processes.push(process.pid);
        state.processes.remove(index);
        state.windows.retain(|window| {
            window.pid != process.pid || window.started_at != process.started_at
        });
        Ok(())
    }
    fn release_all(&self) -> Result<(), BackendError> {
        self.state().releases += 1;
        Ok(())
    }
    fn user_took_control(&self) -> Result<bool, BackendError> {
        let s = self.state();
        if s.probe_fails {
            return Err(BackendError::Failed("probe failed".into()));
        }
        Ok(s.user_took_control)
    }
}
