//! UIA-first targeting, unique resolution, revalidation before mutation, kill switch.
use crate::backend::*;
use crate::resolve::{self, Resolution};
use std::collections::HashSet;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

/// Largest single scroll, in wheel notches.
pub const MAX_SCROLL_NOTCHES: u32 = 10;

/// Programs and folders `open_app` may start. Adding one is an owner decision.
pub const OPEN_APPS: &[&str] = &[
    "notepad",
    "calculator",
    "explorer",
    "paint",
    "downloads",
    "documents",
];

fn normalize_installed_app_alias(requested: &str) -> String {
    match requested.trim().to_ascii_lowercase().as_str() {
        "mspaint" | "mspaint.exe" => "paint".to_owned(),
        "notepad.exe" => "notepad".to_owned(),
        "calc" | "calc.exe" => "calculator".to_owned(),
        _ => requested.trim().to_owned(),
    }
}

pub const MAX_NODES: usize = 400;
/// UIA observations expire quickly; model/tool latency must not turn them into stale targets.
pub const SNAPSHOT_MAX_AGE: Duration = Duration::from_secs(3);
/// Whole-screen scan limits: windows read per scan and elements listed per window.
pub const SCAN_MAX_WINDOWS: usize = 6;
pub const SCAN_MAX_ELEMENTS: usize = 60;
pub const MAX_TYPE_CHARS: usize = 500;
/// Bound system-level enumeration before the model receives desktop metadata.
pub const MAX_DESKTOP_RECORDS: usize = 128;
/// Maximum Start Menu candidates scanned before query filtering and the model-facing result cap.
pub const MAX_APP_DISCOVERY_CANDIDATES: usize = 4096;
const MAX_TARGET_ID_CHARS: usize = 32;
/// How far outside the resolved element a model-supplied click point may lie (OPT-065).
pub const POINT_SLACK_PX: i64 = 4;
/// Single keys only; no modifier chords, so a model cannot synthesise shortcuts like Ctrl+Alt+Del.
pub const ALLOWED_KEYS: &[&str] = &[
    "enter",
    "tab",
    "escape",
    "backspace",
    "delete",
    "space",
    "up",
    "down",
    "left",
    "right",
    "home",
    "end",
    "pageup",
    "pagedown",
];

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum DesktopError {
    NoSnapshot,
    NotFound,
    Ambiguous(usize),
    Secure,
    Disabled,
    Stale(&'static str),
    Interrupted,
    /// The user touched the pointer mid-action; input stopped and everything was released.
    UserTookControl,
    TooLong,
    BadKey,
    /// `open_app` was asked for something outside the fixed allowlist.
    AppNotAllowed,
    /// A scroll direction other than up/down, or an amount outside 1..=MAX_SCROLL_NOTCHES.
    BadScroll,
    /// A click point that does not belong to the resolved target.
    RawCoordinates,
    Backend(String),
}

impl DesktopError {
    pub fn message(&self) -> String {
        match self {
            Self::NoSnapshot => "take a desktop snapshot first".into(),
            Self::NotFound => "no matching element".into(),
            Self::Ambiguous(n) => {
                format!("ambiguous target ({n} matches); refine name, role or ordinal")
            }
            Self::Secure => "secure control refused".into(),
            Self::Disabled => "element is disabled".into(),
            Self::Stale(why) => format!("stale target: {why}; take a new snapshot"),
            Self::Interrupted => "interrupted by user".into(),
            Self::UserTookControl => "user took control; action stopped and nothing is held".into(),
            Self::TooLong => "text too long".into(),
            Self::BadKey => "key not allowed".into(),
            Self::AppNotAllowed => "no trusted installed application matched that name".into(),
            Self::BadScroll => "scroll needs direction up or down and 1 to 10 notches".into(),
            Self::RawCoordinates => "raw coordinates refused; describe the target by name".into(),
            Self::Backend(m) => m.clone(),
        }
    }
}

fn be(e: BackendError) -> DesktopError {
    match e {
        BackendError::Unavailable => DesktopError::Backend("desktop control unavailable".into()),
        BackendError::Failed(m) => DesktopError::Backend(m),
        BackendError::UserTookControl => DesktopError::UserTookControl,
    }
}

fn parse_target_token(target_id: &str, prefix: &str) -> Result<(u64, usize), DesktopError> {
    if target_id.len() > MAX_TARGET_ID_CHARS {
        return Err(DesktopError::NotFound);
    }
    let raw = target_id
        .strip_prefix(prefix)
        .ok_or(DesktopError::NotFound)?;
    let (generation, index) = raw.split_once('-').ok_or(DesktopError::NotFound)?;
    let generation = generation
        .parse::<u64>()
        .ok()
        .filter(|value| *value > 0)
        .ok_or(DesktopError::NotFound)?;
    let index = index
        .parse::<usize>()
        .ok()
        .filter(|value| *value > 0)
        .ok_or(DesktopError::NotFound)?;
    Ok((generation, index - 1))
}

fn safe_label(value: &str, max_chars: usize) -> String {
    value
        .chars()
        .filter(|ch| !ch.is_control() && *ch != '|')
        .take(max_chars)
        .collect()
}

/// Windows that look like password managers, banking or wallets are never read by a screen scan.
fn is_sensitive_title(title: &str) -> bool {
    let t = title.to_lowercase();
    [
        "keepass",
        "bitwarden",
        "1password",
        "lastpass",
        "password",
        "bank",
        "wallet",
    ]
    .iter()
    .any(|k| t.contains(k))
}

/// Centre point and size, so the model can aim absolute-coordinate tools at the element.
fn position(rect: &Rect) -> String {
    let (x, y) = rect.center();
    format!(
        "{x},{y}|{}x{}",
        rect.right - rect.left,
        rect.bottom - rect.top
    )
}

fn near(rect: &Rect, x: i64, y: i64) -> bool {
    x >= i64::from(rect.left) - POINT_SLACK_PX
        && x <= i64::from(rect.right) + POINT_SLACK_PX
        && y >= i64::from(rect.top) - POINT_SLACK_PX
        && y <= i64::from(rect.bottom) + POINT_SLACK_PX
}

/// User interrupt. Tripped by a hotkey/UI button; blocks all input until `reset`.
#[derive(Clone, Default)]
pub struct KillSwitch(Arc<AtomicBool>, Arc<Mutex<Vec<TripHook>>>);

type TripHook = Box<dyn Fn() + Send + Sync>;

impl KillSwitch {
    pub fn trip(&self) {
        self.0.store(true, Ordering::SeqCst);
        for hook in self.1.lock().unwrap_or_else(|e| e.into_inner()).iter() {
            hook();
        }
    }
    /// Runs `hook` at every trip, so a grant is revoked even if the switch is reset again before
    /// anything asks for input.
    pub fn on_trip(&self, hook: impl Fn() + Send + Sync + 'static) {
        self.1
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .push(Box::new(hook));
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
    captured_at: Instant,
}

pub struct Controller {
    backend: Arc<dyn DesktopBackend>,
    kill: KillSwitch,
    last: Mutex<Option<Snap>>,
    /// Each enumeration gets a monotonic generation; old model-visible ids never alias new targets.
    last_processes: Mutex<(u64, Vec<ProcessInfo>)>,
    last_windows: Mutex<(u64, Vec<WindowInfo>)>,
    last_apps: Mutex<(u64, Vec<AppLaunchTarget>)>,
    next_observation_id: AtomicU64,
}

impl Controller {
    pub fn new(backend: Arc<dyn DesktopBackend>, kill: KillSwitch) -> Self {
        Self {
            backend,
            kill,
            last: Mutex::new(None),
            last_processes: Mutex::new((0, Vec::new())),
            last_windows: Mutex::new((0, Vec::new())),
            last_apps: Mutex::new((0, Vec::new())),
            next_observation_id: AtomicU64::new(1),
        }
    }

    fn last(&self) -> MutexGuard<'_, Option<Snap>> {
        self.last.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// A mutation invalidates the observation it acted on. The next dependent UIA action
    /// must obtain a new post-action snapshot instead of chaining against pre-action state.
    fn invalidate_snapshot(&self) {
        *self.last() = None;
    }

    /// Invalidate UIA state after mutations performed through the raw pointer/keyboard adapter.
    pub fn invalidate_observation(&self) {
        self.invalidate_snapshot();
    }

    /// Foreground window snapshot as text lines; secure controls are omitted entirely.
    pub fn snapshot(&self) -> Result<String, DesktopError> {
        self.snapshot_expected(None)
    }

    /// Capture UIA only when it belongs to the exact window identity returned by Vision.
    pub fn snapshot_expected(&self, expected: Option<(u64, u32)>) -> Result<String, DesktopError> {
        let captured_at = Instant::now();
        let window = self.backend.foreground().map_err(be)?;
        if expected.is_some_and(|(hwnd, pid)| hwnd != window.handle || pid != window.pid) {
            *self.last() = None;
            return Err(DesktopError::Stale(
                "foreground does not match the screenshot HWND/PID",
            ));
        }
        let elements: Vec<Element> = self
            .backend
            .snapshot(&window, MAX_NODES)
            .map_err(be)?
            .into_iter()
            .filter(|e| !e.secure && !e.rect.is_empty())
            .take(MAX_NODES)
            .collect();
        // UIA providers can yield while another window takes focus. Bind the tree to the
        // foreground identity both before and after traversal; otherwise publish no snapshot.
        let after = self.backend.foreground().map_err(be)?;
        if after.handle != window.handle
            || after.pid != window.pid
            || expected.is_some_and(|(hwnd, pid)| hwnd != after.handle || pid != after.pid)
        {
            *self.last() = None;
            return Err(DesktopError::Stale(
                "foreground changed or no longer matches screenshot HWND/PID",
            ));
        }
        let mut out = format!(
            "window hwnd={} pid={} title={}\n",
            window.handle, window.pid, window.title
        );
        for e in &elements {
            out.push_str(&format!(
                "{}|{}|{}|{}\n",
                e.id,
                e.role,
                e.name,
                position(&e.rect)
            ));
        }
        *self.last() = Some(Snap {
            window,
            elements,
            captured_at,
        });
        Ok(out)
    }

    fn require_fresh_snapshot(&self) -> Result<WindowId, DesktopError> {
        let guard = self.last();
        let snap = guard.as_ref().ok_or(DesktopError::NoSnapshot)?;
        if snap.captured_at.elapsed() > SNAPSHOT_MAX_AGE {
            return Err(DesktopError::Stale("UIA observation expired"));
        }
        let foreground = self.backend.foreground().map_err(be)?;
        if foreground.handle != snap.window.handle || foreground.pid != snap.window.pid {
            return Err(DesktopError::Stale(
                "foreground or process changed after UIA observation",
            ));
        }
        Ok(snap.window.clone())
    }

    /// Whole-screen map: visible top-level windows (front first), each with its interactive
    /// elements and screen positions. Secure controls and sensitive-looking windows are left out.
    pub fn scan(&self, cancel: &AtomicBool) -> Result<String, DesktopError> {
        if cancel.load(Ordering::SeqCst) || self.kill.tripped() {
            return Err(DesktopError::Interrupted);
        }
        *self.last() = None;
        let windows = self.backend.windows(MAX_DESKTOP_RECORDS).map_err(be)?;
        let mut out = String::from(
            "screen scan, front window first. Lines: role|name|centre x,y|size WxH; use the centre with desktop_mouse_click\n",
        );
        let mut shown = 0;
        for w in windows
            .iter()
            .filter(|w| w.visible && w.handle != 0 && !w.title.trim().is_empty())
        {
            if shown >= SCAN_MAX_WINDOWS {
                break;
            }
            if cancel.load(Ordering::SeqCst) || self.kill.tripped() {
                return Err(DesktopError::Interrupted);
            }
            let title = safe_label(&w.title, 120);
            shown += 1;
            if is_sensitive_title(&title) {
                out.push_str("window|(hidden: sensitive window)\n");
                continue;
            }
            let id = WindowId {
                handle: w.handle,
                pid: w.pid,
                title: w.title.clone(),
            };
            out.push_str(&format!("window|{title}\n"));
            let Ok(elements) = self.backend.snapshot(&id, SCAN_MAX_ELEMENTS) else {
                continue;
            };
            for e in elements
                .iter()
                .filter(|e| !e.secure && !e.rect.is_empty())
                .take(SCAN_MAX_ELEMENTS)
            {
                out.push_str(&format!(
                    "{}|{}|{}\n",
                    e.role,
                    safe_label(&e.name, 80),
                    position(&e.rect)
                ));
            }
        }
        if cancel.load(Ordering::SeqCst) || self.kill.tripped() {
            return Err(DesktopError::Interrupted);
        }
        // Whole-screen traversal leaves the backend's one-window UIA identity cache on the
        // last enumerated HWND. Re-capture the actual foreground HWND last and publish its
        // Controller snapshot, so a following named click cannot resolve against another window.
        if let Ok(foreground) = self.backend.foreground() {
            let foreground_was_scanned = windows.iter().any(|window| {
                window.visible
                    && window.handle == foreground.handle
                    && window.pid == foreground.pid
                    && !is_sensitive_title(&window.title)
            });
            if foreground_was_scanned {
                if let Ok(elements) = self.backend.snapshot(&foreground, MAX_NODES) {
                    let after = self.backend.foreground().ok();
                    if after.as_ref().is_some_and(|window| {
                        window.handle == foreground.handle && window.pid == foreground.pid
                    }) && !cancel.load(Ordering::SeqCst)
                        && !self.kill.tripped()
                    {
                        let elements = elements
                            .into_iter()
                            .filter(|element| !element.secure && !element.rect.is_empty())
                            .take(MAX_NODES)
                            .collect();
                        *self.last() = Some(Snap {
                            window: foreground,
                            elements,
                            captured_at: Instant::now(),
                        });
                    }
                }
            }
        }
        Ok(out)
    }

    fn resolve(&self, name: &str, role: Option<&str>) -> Result<(WindowId, Element), DesktopError> {
        self.require_fresh_snapshot()?;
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

    /// Byte-exact name first; otherwise (or when an ordinal is given) the tier-1 resolver.
    fn resolve_target(
        &self,
        name: &str,
        role: Option<&str>,
        ordinal: Option<usize>,
    ) -> Result<(WindowId, Element), DesktopError> {
        if ordinal.is_none() {
            match self.resolve(name, role) {
                Err(DesktopError::NotFound) => {}
                other => return other,
            }
            // A role alone must not select a control.
            if !name.chars().any(char::is_alphanumeric) {
                return Err(DesktopError::NotFound);
            }
        }
        self.require_fresh_snapshot()?;
        let guard = self.last();
        let snap = guard.as_ref().ok_or(DesktopError::NoSnapshot)?;
        match resolve::resolve(&snap.elements, name, role, ordinal) {
            Resolution::Found(e) => Ok((snap.window.clone(), e.clone())),
            Resolution::Ambiguous(n) => Err(DesktopError::Ambiguous(n)),
            Resolution::NotFound => Err(DesktopError::NotFound),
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
        // OPT-056: a pointer or button the user moved since AOne's last input stops the action.
        // A probe that itself fails is treated as a takeover (fail closed).
        if self.backend.user_took_control().unwrap_or(true) {
            let _ = self.backend.release_all();
            return Err(DesktopError::UserTookControl);
        }
        let out = f();
        if cancel.load(Ordering::SeqCst) || self.kill.tripped() || out.is_err() {
            let _ = self.backend.release_all();
        }
        out.map_err(be)
    }

    pub fn click(
        &self,
        name: &str,
        role: Option<&str>,
        cancel: &AtomicBool,
    ) -> Result<String, DesktopError> {
        self.click_target(name, role, None, None, cancel)
    }

    /// `point` is only a cross-check against the resolved target; input always goes to its centre.
    pub fn click_target(
        &self,
        name: &str,
        role: Option<&str>,
        ordinal: Option<usize>,
        point: Option<(i64, i64)>,
        cancel: &AtomicBool,
    ) -> Result<String, DesktopError> {
        let (window, target) = self.resolve_target(name, role, ordinal)?;
        let fresh = self.revalidate(&window, &target)?;
        if point.is_some_and(|(x, y)| !near(&fresh.rect, x, y)) {
            return Err(DesktopError::RawCoordinates);
        }
        match self.guarded(cancel, || self.backend.activate(&window, &fresh))? {
            Activation::Invoked => {
                self.invalidate_snapshot();
                return Ok(format!(
                    "dispatched {} via UIA invoke; observe the result before the next action",
                    target.role
                ));
            }
            Activation::Toggled => {
                self.invalidate_snapshot();
                return Ok(format!(
                    "dispatched {} via UIA toggle; observe the result before the next action",
                    target.role
                ));
            }
            Activation::NoPattern => {}
        }
        // Pattern lookup can race with a layout/focus change. Revalidate before pointer fallback.
        let latest = self.revalidate(&window, &target)?;
        let (x, y) = latest.rect.center();
        self.guarded(cancel, || self.backend.click(x, y))?;
        self.invalidate_snapshot();
        Ok(format!("dispatched {} via SendInput pointer fallback; observe the result before the next action", target.role))
    }

    pub fn type_into(
        &self,
        name: &str,
        role: Option<&str>,
        text: &str,
        cancel: &AtomicBool,
    ) -> Result<String, DesktopError> {
        self.type_target(name, role, None, text, cancel)
    }

    pub fn type_target(
        &self,
        name: &str,
        role: Option<&str>,
        ordinal: Option<usize>,
        text: &str,
        cancel: &AtomicBool,
    ) -> Result<String, DesktopError> {
        if text.chars().count() > MAX_TYPE_CHARS {
            return Err(DesktopError::TooLong);
        }
        let (window, target) = self.resolve_target(name, role, ordinal)?;
        let fresh = self.revalidate(&window, &target)?;
        let (x, y) = fresh.rect.center();
        self.guarded(cancel, || self.backend.click(x, y))?;
        // The backend verifies the same foreground HWND/PID before every character.
        self.revalidate(&window, &target)?;
        self.guarded(cancel, || self.backend.type_text_in(&window, text))?;
        self.invalidate_snapshot();
        Ok(format!(
            "typed {} chars; observe the field before the next action",
            text.chars().count()
        ))
    }

    /// Press one allowed key in the snapshot window after revalidating focus.
    pub fn press_key(&self, key: &str, cancel: &AtomicBool) -> Result<String, DesktopError> {
        let key = key.to_ascii_lowercase();
        if !ALLOWED_KEYS.contains(&key.as_str()) {
            return Err(DesktopError::BadKey);
        }
        let window = self.require_fresh_snapshot()?;
        if self.kill.tripped() {
            return Err(DesktopError::Interrupted);
        }
        let fg = self.backend.foreground().map_err(be)?;
        if fg.handle != window.handle || fg.pid != window.pid {
            return Err(DesktopError::Stale("focus or process changed"));
        }
        self.guarded(cancel, || self.backend.key(&key))?;
        self.invalidate_snapshot();
        Ok(format!(
            "dispatched {key}; observe the result before the next action"
        ))
    }

    /// Scroll at the current pointer position. No snapshot is needed and the pointer does not
    /// move; the kill switch and takeover guard still apply.
    pub fn scroll(
        &self,
        direction: &str,
        notches: u32,
        cancel: &AtomicBool,
    ) -> Result<String, DesktopError> {
        let sign = match direction {
            "down" => 1,
            "up" => -1,
            _ => return Err(DesktopError::BadScroll),
        };
        if !(1..=MAX_SCROLL_NOTCHES).contains(&notches) {
            return Err(DesktopError::BadScroll);
        }
        self.guarded(cancel, || self.backend.scroll(sign * notches as i32))?;
        self.invalidate_snapshot();
        Ok(format!(
            "scrolled {direction} {notches}; observe the result before the next action"
        ))
    }

    /// Wait until the focused window's title names `app`, seen twice in a row. Used before typing
    /// into a just-launched application; anything else is refused so text never lands elsewhere.
    pub fn wait_for_app_foreground(
        &self,
        app: &str,
        timeout: Duration,
        cancel: &AtomicBool,
    ) -> Result<(), DesktopError> {
        let needle = normalize_installed_app_alias(app.trim()).to_lowercase();
        let started = Instant::now();
        let mut seen = None;
        loop {
            if cancel.load(Ordering::SeqCst) || self.kill.tripped() {
                return Err(DesktopError::Interrupted);
            }
            let now = self
                .backend
                .foreground()
                .ok()
                .filter(|w| !needle.is_empty() && w.title.to_lowercase().contains(&needle))
                .map(|w| (w.handle, w.pid));
            if now.is_some() && now == seen {
                return Ok(());
            }
            seen = now;
            if started.elapsed() >= timeout {
                return Err(DesktopError::Stale(
                    "the opened application did not come to the front; nothing was typed",
                ));
            }
            std::thread::sleep(Duration::from_millis(250));
        }
    }

    /// Title of the focused window, when the platform can tell.
    pub fn foreground_title(&self) -> Option<String> {
        self.backend.foreground().ok().map(|window| window.title)
    }

    /// Unified application launcher: discover the requested installed app, reject ambiguity,
    /// then launch the single trusted target. The capability boundary obtains owner approval
    /// before this method runs; the legacy fixed launcher remains a fallback for its six entries.
    pub fn open_app(&self, app: &str, cancel: &AtomicBool) -> Result<String, DesktopError> {
        let requested = app.trim();
        if requested.is_empty() || requested.chars().count() > 200 {
            return Err(DesktopError::AppNotAllowed);
        }
        let canonical = normalize_installed_app_alias(requested);
        if cancel.load(Ordering::SeqCst) || self.kill.tripped() {
            return Err(DesktopError::Interrupted);
        }
        let observed = self
            .backend
            .discover_apps(MAX_APP_DISCOVERY_CANDIDATES, Some(&canonical))
            .map_err(be)?;
        if cancel.load(Ordering::SeqCst) || self.kill.tripped() {
            return Err(DesktopError::Interrupted);
        }
        let needle = canonical.to_lowercase();
        let exact: Vec<AppLaunchTarget> = observed
            .iter()
            .filter(|target| target.display_name.trim().eq_ignore_ascii_case(&canonical))
            .take(2)
            .cloned()
            .collect();
        let matches: Vec<AppLaunchTarget> = if exact.is_empty() {
            observed
                .into_iter()
                .filter(|target| target.display_name.to_lowercase().contains(&needle))
                .take(2)
                .collect()
        } else {
            exact
        };
        match matches.as_slice() {
            [] => {
                let legacy = canonical.to_ascii_lowercase();
                if OPEN_APPS.contains(&legacy.as_str()) {
                    self.backend.open_app(&legacy).map_err(be)?;
                    Ok(format!("opened {legacy} using the legacy launcher"))
                } else {
                    Err(DesktopError::AppNotAllowed)
                }
            }
            [target] => {
                self.backend.launch_discovered_app(target).map_err(be)?;
                Ok(format!(
                    "launched {}",
                    safe_label(&target.display_name, 100)
                ))
            }
            many => Err(DesktopError::Ambiguous(many.len())),
        }
    }

    /// Discover bounded installed-app targets and issue generation-scoped opaque IDs.
    /// A later discovery invalidates every earlier app ID.
    pub fn discover_apps(
        &self,
        query: Option<&str>,
        cancel: &AtomicBool,
    ) -> Result<String, DesktopError> {
        if cancel.load(Ordering::SeqCst) || self.kill.tripped() {
            return Err(DesktopError::Interrupted);
        }
        let generation = self
            .next_observation_id
            .fetch_add(1, Ordering::Relaxed)
            .max(1);
        {
            let mut state = self.last_apps.lock().unwrap_or_else(|e| e.into_inner());
            *state = (generation, Vec::new());
        }
        let observed = self
            .backend
            .discover_apps(MAX_APP_DISCOVERY_CANDIDATES, query)
            .map_err(be)?;
        if cancel.load(Ordering::SeqCst) || self.kill.tripped() {
            return Err(DesktopError::Interrupted);
        }
        let query = query
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .map(str::to_lowercase);
        let mut current = Vec::new();
        let mut seen = HashSet::new();
        let mut output = String::from("applications: target_id|name\n");
        for target in observed
            .into_iter()
            .filter(|target| {
                query.as_ref().map_or(true, |needle| {
                    target.display_name.to_lowercase().contains(needle)
                })
            })
            .take(MAX_DESKTOP_RECORDS)
        {
            let name = safe_label(&target.display_name, 100);
            let key = target.locator.clone();
            if name.is_empty() || target.locator.is_empty() || !seen.insert(key) {
                continue;
            }
            let index = current.len() + 1;
            output.push_str(&format!("app#{generation}-{index}|{name}\n"));
            current.push(AppLaunchTarget {
                display_name: name,
                locator: target.locator,
            });
        }
        let mut state = self.last_apps.lock().unwrap_or_else(|e| e.into_inner());
        if state.0 != generation {
            return Err(DesktopError::Stale(
                "a newer application discovery superseded this result",
            ));
        }
        *state = (generation, current);
        Ok(output)
    }

    /// Launch only a target from the most recent discovery. Approval is enforced by the
    /// capability authorizer before this method is reached.
    pub fn launch_discovered_app(
        &self,
        target_id: &str,
        app_name: &str,
        cancel: &AtomicBool,
    ) -> Result<String, DesktopError> {
        if cancel.load(Ordering::SeqCst) || self.kill.tripped() {
            return Err(DesktopError::Interrupted);
        }
        let (generation, index) = parse_target_token(target_id, "app#")?;
        let state = self.last_apps.lock().unwrap_or_else(|e| e.into_inner());
        if state.0 != generation {
            return Err(DesktopError::NotFound);
        }
        let target = state.1.get(index).cloned().ok_or(DesktopError::NotFound)?;
        if app_name != target.display_name {
            return Err(DesktopError::NotFound);
        }
        if cancel.load(Ordering::SeqCst) || self.kill.tripped() {
            return Err(DesktopError::Interrupted);
        }
        self.backend.launch_discovered_app(&target).map_err(be)?;
        Ok(format!(
            "launched {} from the latest application discovery",
            safe_label(&target.display_name, 100)
        ))
    }

    /// Observe bounded process metadata and issue short-lived process target tokens.
    /// Tokens are valid only until the next process observation on this Controller.
    pub fn processes(&self, cancel: &AtomicBool) -> Result<String, DesktopError> {
        if cancel.load(Ordering::SeqCst) || self.kill.tripped() {
            return Err(DesktopError::Interrupted);
        }
        let generation = self
            .next_observation_id
            .fetch_add(1, Ordering::Relaxed)
            .max(1);
        {
            let mut state = self
                .last_processes
                .lock()
                .unwrap_or_else(|e| e.into_inner());
            if state.0 >= generation {
                return Err(DesktopError::Stale(
                    "a newer process observation superseded this request",
                ));
            }
            *state = (generation, Vec::new());
        }
        let observed = self.backend.processes(MAX_DESKTOP_RECORDS).map_err(be)?;
        if cancel.load(Ordering::SeqCst) || self.kill.tripped() {
            return Err(DesktopError::Interrupted);
        }
        let mut current = Vec::new();
        let mut seen = HashSet::new();
        let mut output = String::from("processes: target_id|pid|name\n");
        for process in observed.into_iter().take(MAX_DESKTOP_RECORDS) {
            if process.pid == 0 || !seen.insert((process.pid, process.started_at)) {
                continue;
            }
            let index = current.len() + 1;
            let name = safe_label(&process.name, 128);
            output.push_str(&format!(
                "process#{generation}-{index}|{}|{name}\n",
                process.pid
            ));
            current.push(process);
        }
        let mut state = self
            .last_processes
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        if state.0 != generation {
            return Err(DesktopError::Stale(
                "a newer process observation superseded this result",
            ));
        }
        *state = (generation, current);
        Ok(output)
    }

    /// Observe bounded top-level windows and issue short-lived window target tokens.
    pub fn windows(&self, cancel: &AtomicBool) -> Result<String, DesktopError> {
        if cancel.load(Ordering::SeqCst) || self.kill.tripped() {
            return Err(DesktopError::Interrupted);
        }
        let generation = self
            .next_observation_id
            .fetch_add(1, Ordering::Relaxed)
            .max(1);
        {
            let mut state = self.last_windows.lock().unwrap_or_else(|e| e.into_inner());
            if state.0 >= generation {
                return Err(DesktopError::Stale(
                    "a newer window observation superseded this request",
                ));
            }
            *state = (generation, Vec::new());
        }
        let observed = self.backend.windows(MAX_DESKTOP_RECORDS).map_err(be)?;
        if cancel.load(Ordering::SeqCst) || self.kill.tripped() {
            return Err(DesktopError::Interrupted);
        }
        let mut current = Vec::new();
        let mut seen = HashSet::new();
        let mut output = String::from("windows: target_id|pid|visible|title\n");
        for window in observed.into_iter().take(MAX_DESKTOP_RECORDS) {
            if window.handle == 0
                || window.pid == 0
                || !seen.insert((window.handle, window.pid, window.started_at))
            {
                continue;
            }
            let index = current.len() + 1;
            let title = safe_label(&window.title, 160);
            output.push_str(&format!(
                "window#{generation}-{index}|{}|{}|{title}\n",
                window.pid, window.visible
            ));
            current.push(window);
        }
        let mut state = self.last_windows.lock().unwrap_or_else(|e| e.into_inner());
        if state.0 != generation {
            return Err(DesktopError::Stale(
                "a newer window observation superseded this result",
            ));
        }
        *state = (generation, current);
        Ok(output)
    }

    /// Focus a window selected from the most recent desktop_windows result.
    pub fn activate_window(
        &self,
        target_id: &str,
        cancel: &AtomicBool,
    ) -> Result<String, DesktopError> {
        if cancel.load(Ordering::SeqCst) || self.kill.tripped() {
            return Err(DesktopError::Interrupted);
        }
        let (generation, index) = parse_target_token(target_id, "window#")?;
        let state = self.last_windows.lock().unwrap_or_else(|e| e.into_inner());
        if state.0 != generation {
            return Err(DesktopError::NotFound);
        }
        let window = state.1.get(index).cloned().ok_or(DesktopError::NotFound)?;
        if cancel.load(Ordering::SeqCst) || self.kill.tripped() {
            return Err(DesktopError::Interrupted);
        }
        // Keep the observed-target cache locked until the OS validates and activates the same
        // HWND/PID/process generation. A concurrent snapshot cannot retarget this operation.
        self.backend.activate_window(&window).map_err(be)?;
        Ok(format!("activated {target_id}"))
    }

    /// Gracefully close a window selected from the most recent desktop_windows result.
    pub fn close_window(
        &self,
        target_id: &str,
        cancel: &AtomicBool,
    ) -> Result<String, DesktopError> {
        if cancel.load(Ordering::SeqCst) || self.kill.tripped() {
            return Err(DesktopError::Interrupted);
        }
        let (generation, index) = parse_target_token(target_id, "window#")?;
        let mut state = self.last_windows.lock().unwrap_or_else(|e| e.into_inner());
        if state.0 != generation {
            return Err(DesktopError::NotFound);
        }
        let window = state.1.get(index).cloned().ok_or(DesktopError::NotFound)?;
        // Serialize observation/close so the short-lived target id cannot be replaced mid-action.
        self.backend.close_window(&window, cancel).map_err(be)?;
        *state = (0, Vec::new());
        Ok(format!("closed {target_id} and verified it disappeared"))
    }

    /// Gracefully close a process selected from the most recent desktop_processes result.
    pub fn close_process(
        &self,
        target_id: &str,
        cancel: &AtomicBool,
    ) -> Result<String, DesktopError> {
        if cancel.load(Ordering::SeqCst) || self.kill.tripped() {
            return Err(DesktopError::Interrupted);
        }
        let (generation, index) = parse_target_token(target_id, "process#")?;
        let mut process_state = self
            .last_processes
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        if process_state.0 != generation {
            return Err(DesktopError::NotFound);
        }
        let process = process_state
            .1
            .get(index)
            .cloned()
            .ok_or(DesktopError::NotFound)?;
        let mut window_state = self.last_windows.lock().unwrap_or_else(|e| e.into_inner());
        // Keep both observations locked while closing: neither a replacement process list nor
        // a replacement window list may race this process-generation-checked operation.
        self.backend.close_process(&process, cancel).map_err(be)?;
        *process_state = (0, Vec::new());
        *window_state = (0, Vec::new());
        Ok(format!(
            "closed {} (pid {}) and verified process exit",
            safe_label(&process.name, 128),
            process.pid
        ))
    }

    /// Drag between two uniquely resolved elements; both are revalidated right before input.
    pub fn drag(&self, from: &str, to: &str, cancel: &AtomicBool) -> Result<String, DesktopError> {
        let (window, a) = self.resolve(from, None)?;
        let (_, b) = self.resolve(to, None)?;
        let fa = self.revalidate(&window, &a)?;
        let fb = self.revalidate(&window, &b)?;
        self.guarded(cancel, || {
            self.backend.drag(fa.rect.center(), fb.rect.center())
        })?;
        self.invalidate_snapshot();
        Ok("drag dispatched; observe the result before the next action".into())
    }
}

#[cfg(test)]
mod snapshot_freshness_tests {
    use super::*;
    use crate::fake::FakeBackend;

    fn test_backend() -> FakeBackend {
        let backend = FakeBackend::default();
        backend.state().window = Some(WindowId {
            handle: 10,
            pid: 20,
            title: "Test".into(),
        });
        backend
    }

    #[test]
    fn snapshot_expires_before_it_can_authorize_a_late_action() {
        let backend = test_backend();
        let controller = Controller::new(Arc::new(backend), KillSwitch::default());
        controller.snapshot().expect("initial snapshot");
        controller
            .last()
            .as_mut()
            .expect("cached snapshot")
            .captured_at = Instant::now() - SNAPSHOT_MAX_AGE - Duration::from_millis(1);
        assert!(matches!(
            controller.require_fresh_snapshot(),
            Err(DesktopError::Stale("UIA observation expired"))
        ));
    }

    #[test]
    fn screenshot_identity_must_match_foreground_before_and_after_uia_capture() {
        let backend = test_backend();
        let controller = Controller::new(Arc::new(backend.clone()), KillSwitch::default());
        assert!(matches!(
            controller.snapshot_expected(Some((99, 20))),
            Err(DesktopError::Stale(
                "foreground does not match the screenshot HWND/PID"
            ))
        ));
        assert!(controller.last().is_none());
        assert!(controller
            .snapshot_expected(Some((10, 20)))
            .unwrap()
            .contains("window hwnd=10 pid=20"));
    }

    #[test]
    fn snapshot_is_rejected_when_foreground_identity_changes() {
        let backend = test_backend();
        let controller = Controller::new(Arc::new(backend.clone()), KillSwitch::default());
        controller.snapshot().expect("initial snapshot");
        backend.state().window = Some(WindowId {
            handle: 11,
            pid: 21,
            title: "Replacement".into(),
        });
        assert!(matches!(
            controller.require_fresh_snapshot(),
            Err(DesktopError::Stale(
                "foreground or process changed after UIA observation"
            ))
        ));
    }

    #[test]
    fn screen_scan_primes_the_foreground_snapshot_for_named_uia_click() {
        let backend = test_backend();
        backend.state().elements.push(Element {
            id: "save-1".into(),
            role: "button".into(),
            name: "Save".into(),
            rect: Rect {
                left: 10,
                top: 10,
                right: 30,
                bottom: 30,
            },
            enabled: true,
            secure: false,
        });
        backend.state().windows.push(WindowInfo {
            handle: 10,
            pid: 20,
            started_at: 1,
            title: "Test".into(),
            visible: true,
        });
        let controller = Controller::new(Arc::new(backend.clone()), KillSwitch::default());
        assert_eq!(
            controller.click("Save", Some("button"), &AtomicBool::new(false)),
            Err(DesktopError::NoSnapshot),
            "this reproduces the former scan-then-click failure before a UIA snapshot exists",
        );
        let scan = controller
            .scan(&AtomicBool::new(false))
            .expect("screen scan");
        assert!(scan.contains("button|Save|"));
        assert!(
            controller.last().is_some(),
            "scan must publish the foreground Controller snapshot"
        );
        controller
            .click("Save", Some("button"), &AtomicBool::new(false))
            .expect("named click after scan");
        assert_eq!(backend.state().clicks, vec![(20, 20)]);
    }

    #[test]
    fn scrolling_invalidates_the_pre_scroll_uia_snapshot() {
        let backend = test_backend();
        let controller = Controller::new(Arc::new(backend), KillSwitch::default());
        controller.snapshot().expect("fresh UIA snapshot");
        controller
            .scroll("down", 1, &AtomicBool::new(false))
            .expect("scroll dispatch");
        assert!(matches!(
            controller.require_fresh_snapshot(),
            Err(DesktopError::NoSnapshot)
        ));
    }

    #[test]
    fn successful_mutation_invalidates_the_pre_action_snapshot() {
        let backend = test_backend();
        backend.state().elements.push(Element {
            id: "save-1".into(),
            role: "button".into(),
            name: "Save".into(),
            rect: Rect {
                left: 10,
                top: 10,
                right: 30,
                bottom: 30,
            },
            enabled: true,
            secure: false,
        });
        let controller = Controller::new(Arc::new(backend), KillSwitch::default());
        controller.snapshot().expect("fresh UIA snapshot");
        controller
            .click("Save", Some("button"), &AtomicBool::new(false))
            .expect("click dispatch");
        assert!(
            matches!(
                controller.require_fresh_snapshot(),
                Err(DesktopError::NoSnapshot)
            ),
            "a dependent action must not reuse the pre-click observation"
        );
    }
}
