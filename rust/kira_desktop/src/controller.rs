//! UIA-first targeting, unique resolution, revalidation before mutation, kill switch.
use crate::backend::*;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};

pub const MAX_NODES: usize = 400;
pub const MAX_TYPE_CHARS: usize = 500;

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum DesktopError {
    NoSnapshot,
    NotFound,
    Ambiguous(usize),
    Secure,
    Disabled,
    Stale(&'static str),
    Interrupted,
    TooLong,
    Backend(String),
}

impl DesktopError {
    pub fn message(&self) -> String {
        match self {
            Self::NoSnapshot => "take a desktop snapshot first".into(),
            Self::NotFound => "no matching element".into(),
            Self::Ambiguous(n) => format!("ambiguous target ({n} matches); refine name or role"),
            Self::Secure => "secure control refused".into(),
            Self::Disabled => "element is disabled".into(),
            Self::Stale(why) => format!("stale target: {why}; take a new snapshot"),
            Self::Interrupted => "interrupted by user".into(),
            Self::TooLong => "text too long".into(),
            Self::Backend(m) => m.clone(),
        }
    }
}

fn be(e: BackendError) -> DesktopError {
    match e {
        BackendError::Unavailable => DesktopError::Backend("desktop control unavailable".into()),
        BackendError::Failed(m) => DesktopError::Backend(m),
    }
}

/// User interrupt. Tripped by a hotkey/UI button; blocks all input until `reset`.
#[derive(Clone, Default)]
pub struct KillSwitch(Arc<AtomicBool>);

impl KillSwitch {
    pub fn trip(&self) {
        self.0.store(true, Ordering::SeqCst);
    }
    pub fn reset(&self) {
        self.0.store(false, Ordering::SeqCst);
    }
    pub fn tripped(&self) -> bool {
        self.0.load(Ordering::SeqCst)
    }
}

struct Snap {
    window: WindowId,
    elements: Vec<Element>,
}

pub struct Controller {
    backend: Arc<dyn DesktopBackend>,
    kill: KillSwitch,
    last: Mutex<Option<Snap>>,
}

impl Controller {
    pub fn new(backend: Arc<dyn DesktopBackend>, kill: KillSwitch) -> Self {
        Self { backend, kill, last: Mutex::new(None) }
    }

    fn last(&self) -> MutexGuard<'_, Option<Snap>> {
        self.last.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Foreground window snapshot as text lines; secure controls are omitted entirely.
    pub fn snapshot(&self) -> Result<String, DesktopError> {
        let window = self.backend.foreground().map_err(be)?;
        let elements: Vec<Element> = self
            .backend
            .snapshot(&window, MAX_NODES)
            .map_err(be)?
            .into_iter()
            .filter(|e| !e.secure && !e.rect.is_empty())
            .take(MAX_NODES)
            .collect();
        let mut out = format!("window pid={} title={}\n", window.pid, window.title);
        for e in &elements {
            out.push_str(&format!("{}|{}|{}\n", e.id, e.role, e.name));
        }
        *self.last() = Some(Snap { window, elements });
        Ok(out)
    }

    fn resolve(&self, name: &str, role: Option<&str>) -> Result<(WindowId, Element), DesktopError> {
        let guard = self.last();
        let snap = guard.as_ref().ok_or(DesktopError::NoSnapshot)?;
        let hits: Vec<&Element> = snap
            .elements
            .iter()
            .filter(|e| e.name == name && role.map_or(true, |r| e.role == r))
            .collect();
        match hits.as_slice() {
            [] => Err(DesktopError::NotFound),
            [one] => Ok((snap.window.clone(), (*one).clone())),
            many => Err(DesktopError::Ambiguous(many.len())),
        }
    }

    /// Revalidate immediately before mutation: same foreground window, same live element.
    fn revalidate(&self, window: &WindowId, target: &Element) -> Result<Element, DesktopError> {
        if self.kill.tripped() {
            return Err(DesktopError::Interrupted);
        }
        let fg = self.backend.foreground().map_err(be)?;
        if fg.handle != window.handle || fg.pid != window.pid {
            return Err(DesktopError::Stale("focus or process changed"));
        }
        let fresh = self
            .backend
            .element(window, &target.id)
            .map_err(be)?
            .ok_or(DesktopError::Stale("element is gone"))?;
        if fresh.secure {
            return Err(DesktopError::Secure);
        }
        if fresh.role != target.role || fresh.name != target.name || fresh.rect != target.rect {
            return Err(DesktopError::Stale("element changed"));
        }
        if !fresh.enabled {
            return Err(DesktopError::Disabled);
        }
        Ok(fresh)
    }

    fn guarded<T>(
        &self,
        cancel: &AtomicBool,
        f: impl FnOnce() -> Result<T, BackendError>,
    ) -> Result<T, DesktopError> {
        if cancel.load(Ordering::SeqCst) || self.kill.tripped() {
            let _ = self.backend.release_all();
            return Err(DesktopError::Interrupted);
        }
        let out = f();
        if cancel.load(Ordering::SeqCst) || self.kill.tripped() || out.is_err() {
            let _ = self.backend.release_all();
        }
        out.map_err(be)
    }

    pub fn click(&self, name: &str, role: Option<&str>, cancel: &AtomicBool) -> Result<String, DesktopError> {
        let (window, target) = self.resolve(name, role)?;
        let fresh = self.revalidate(&window, &target)?;
        let (x, y) = fresh.rect.center();
        self.guarded(cancel, || self.backend.click(x, y))?;
        Ok(format!("clicked {}", target.role))
    }

    pub fn type_into(
        &self,
        name: &str,
        role: Option<&str>,
        text: &str,
        cancel: &AtomicBool,
    ) -> Result<String, DesktopError> {
        if text.chars().count() > MAX_TYPE_CHARS {
            return Err(DesktopError::TooLong);
        }
        let (window, target) = self.resolve(name, role)?;
        let fresh = self.revalidate(&window, &target)?;
        let (x, y) = fresh.rect.center();
        self.guarded(cancel, || self.backend.click(x, y))?;
        // focus moved with the click; re-check before the keystrokes
        self.revalidate(&window, &target)?;
        self.guarded(cancel, || self.backend.type_text(text))?;
        Ok(format!("typed {} chars", text.chars().count()))
    }
}
