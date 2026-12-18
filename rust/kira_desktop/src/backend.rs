//! The OS boundary. Windows implements it with UI Automation; tests use `fake::FakeBackend`.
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

#[derive(Debug, Eq, PartialEq)]
pub enum BackendError {
    Unavailable,
    Failed(String),
    /// The user moved the pointer or pressed a button that Kira did not (OPT-056).
    UserTookControl,
}

pub trait DesktopBackend: Send + Sync {
    fn foreground(&self) -> Result<WindowId, BackendError>;
    /// Bounded snapshot of the window's UI Automation tree (at most `max` elements).
    fn snapshot(&self, window: &WindowId, max: usize) -> Result<Vec<Element>, BackendError>;
    /// Fresh lookup of one element by id; `None` if it no longer exists.
    fn element(&self, window: &WindowId, id: &str) -> Result<Option<Element>, BackendError>;
    fn click(&self, x: i32, y: i32) -> Result<(), BackendError>;
    fn type_text(&self, text: &str) -> Result<(), BackendError>;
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
    /// Gracefully close the window captured by the current foreground snapshot.
    /// The backend must verify that the window is actually gone before returning success.
    fn close_window(&self, window: &WindowId, cancel: &AtomicBool) -> Result<(), BackendError> {
        let _ = (window, cancel);
        Err(BackendError::Unavailable)
    }
    /// Gracefully close one application from the controller's fixed allowlist.
    /// Implementations must verify exit and must never force-kill an arbitrary PID.
    fn close_app(&self, id: &str, cancel: &AtomicBool) -> Result<(), BackendError> {
        let _ = (id, cancel);
        Err(BackendError::Unavailable)
    }
    /// Release any held key or mouse button. Must be safe to call at any time.
    fn release_all(&self) -> Result<(), BackendError>;
    /// True when the user has moved the pointer away from where Kira last put it, or holds a
    /// mouse button Kira did not press. Backends that cannot tell return `false`. Called before
    /// every input; a `true` stops the action (OPT-056). Keyboard takeover is not detected.
    fn user_took_control(&self) -> Result<bool, BackendError> {
        Ok(false)
    }
}
