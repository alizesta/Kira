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
    pub discovered_apps: Vec<AppLaunchTarget>,
    pub launched_apps: Vec<String>,
    pub fail_launch: bool,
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
    /// Simulates the user grabbing the pointer right after AOne's next click lands.
    pub takeover_after_click: bool,
    /// Element ids that expose an Invoke pattern (OPT-055).
    pub invoke_ids: Vec<String>,
    /// Element ids that expose only a Toggle pattern (OPT-055).
    pub toggle_ids: Vec<String>,
    /// Element ids pressed through a pattern, in order.
    pub activations: Vec<String>,
    /// Makes the pattern call itself fail after it may have fired (never retried by pointer).
    pub fail_activate: bool,
    /// Simulates the control changing between revalidation and the pattern call.
    pub drift_on_activate: bool,
    /// Simulates another window taking focus after this many typed characters.
    pub steal_focus_after: Option<usize>,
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
    fn activate(&self, window: &WindowId, expected: &Element) -> Result<Activation, BackendError> {
        let mut s = self.state();
        if s.drift_on_activate {
            if let Some(e) = s.elements.iter_mut().find(|e| e.id == expected.id) {
                e.rect.left += 1;
            }
        }
        if s.window.as_ref().map_or(true, |w| w.handle != window.handle || w.pid != window.pid) {
            return Err(BackendError::Failed("focus or process changed".into()));
        }
        let live_matches = s.elements.iter().any(|e| {
            e.id == expected.id
                && e.role == expected.role
                && e.name == expected.name
                && e.rect == expected.rect
                && e.enabled
                && !e.secure
        });
        if !live_matches {
            return Err(BackendError::Failed("element changed since the snapshot".into()));
        }
        if s.fail_activate {
            return Err(BackendError::Failed("invoke failed".into()));
        }
        if s.invoke_ids.contains(&expected.id) {
            s.activations.push(expected.id.clone());
            return Ok(Activation::Invoked);
        }
        if s.toggle_ids.contains(&expected.id) {
            s.activations.push(expected.id.clone());
            return Ok(Activation::Toggled);
        }
        Ok(Activation::NoPattern)
    }
    fn type_text(&self, text: &str) -> Result<(), BackendError> {
        let mut s = self.state();
        if s.fail_input {
            return Err(BackendError::Failed("input failed".into()));
        }
        s.typed.push(text.to_owned());
        Ok(())
    }
    fn type_text_in(&self, window: &WindowId, text: &str) -> Result<(), BackendError> {
        let mut s = self.state();
        if s.fail_input {
            return Err(BackendError::Failed("input failed".into()));
        }
        let mut done = String::new();
        let mut result = Ok(());
        for (count, ch) in text.chars().enumerate() {
            if s.steal_focus_after == Some(count) {
                s.window = Some(WindowId { handle: window.handle + 1, pid: window.pid, title: "Other".into() });
            }
            if s.window.as_ref().map_or(true, |w| w.handle != window.handle || w.pid != window.pid) {
                result = Err(BackendError::Failed("focus changed while typing; stopped".into()));
                break;
            }
            done.push(ch);
        }
        if !done.is_empty() {
            s.typed.push(done);
        }
        result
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
    fn discover_apps(&self, max: usize, query: Option<&str>) -> Result<Vec<AppLaunchTarget>, BackendError> {
        let state = self.state();
        let needle = query.map(str::trim).filter(|value| !value.is_empty()).map(str::to_lowercase);
        Ok(state.discovered_apps.iter()
            .filter(|target| needle.as_ref().map_or(true, |value| target.display_name.to_lowercase().contains(value)))
            .take(max).cloned().collect())
    }
    fn launch_discovered_app(&self, target: &AppLaunchTarget) -> Result<(), BackendError> {
        let mut state = self.state();
        if state.fail_launch {
            return Err(BackendError::Failed("launch failed".into()));
        }
        if !state.discovered_apps.iter().any(|item| item == target) {
            return Err(BackendError::Failed("application target is stale".into()));
        }
        state.launched_apps.push(target.display_name.clone());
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
