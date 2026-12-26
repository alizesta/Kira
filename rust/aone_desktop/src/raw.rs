//! Absolute-coordinate mouse and full-keyboard input for owner-approved screen control.
//! Unlike the element-targeted `Controller` tools, these act on screen coordinates and on whatever
//! window is focused. They share the same kill switch, takeover probe and release-on-failure rules,
//! and every capability built on them is `Elevated`, so the Authorizer still asks the owner.
use crate::backend::{BackendError, Rect};
use crate::controller::{DesktopError, KillSwitch, ALLOWED_KEYS, MAX_TYPE_CHARS};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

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
    /// Read the actual pointer position in virtual-screen coordinates.
    fn cursor_position(&self) -> Result<(i32, i32), BackendError>;
    /// Move the pointer without pressing anything.
    fn move_to(&self, x: i32, y: i32) -> Result<(), BackendError>;
    /// Move to the point and press `button` `count` times (1..=3).
    fn click_at(&self, x: i32, y: i32, button: MouseButton, count: u8) -> Result<(), BackendError>;
    /// Left-button drag; the button is always released.
    fn drag(&self, from: (i32, i32), to: (i32, i32)) -> Result<(), BackendError>;
    /// Hold the left button across an ordered pointer path (first point = press, last = release).
    /// Implementations must check cancellation before pressing and before every sample, release
    /// only AOne-owned input on every exit path, and check kill/takeover per sample.
    fn path(&self, _points: &[(i32, i32)], _cancel: &AtomicBool) -> Result<(), BackendError> {
        Err(BackendError::Unavailable)
    }
    /// Press a chord from `parse_chord` and release it in reverse order.
    fn chord(&self, keys: &[String]) -> Result<(), BackendError>;
    /// Type Unicode text into the focused window.
    fn type_text(&self, text: &str) -> Result<(), BackendError>;
    /// Turn the wheel at the pointer; positive notches scroll down.
    fn wheel(&self, _notches: i32) -> Result<(), BackendError> {
        Err(BackendError::Unavailable)
    }
    /// Keep a chord pressed for `duration`, then release it on every exit path. Implementations
    /// must check cancellation and the kill switch while waiting.
    fn hold(
        &self,
        _keys: &[String],
        _duration: Duration,
        _cancel: &AtomicBool,
    ) -> Result<(), BackendError> {
        Err(BackendError::Unavailable)
    }
    /// Handle and process id of the focused window, when the platform can tell.
    fn focused_window(&self) -> Option<(u64, u32)> {
        None
    }
    /// True when the user moved the pointer away from where AOne last put it, or holds a button.
    fn user_took_control(&self) -> Result<bool, BackendError> {
        Ok(false)
    }
    /// Release any held key or mouse button. Safe to call at any time.
    fn release_all(&self) -> Result<(), BackendError>;
}

/// Most presses of one button in a single click action (3 = triple click).
pub const MAX_CLICKS: u32 = 3;
pub const MAX_SCROLL_NOTCHES: u32 = 10;
/// A hold is bounded so a model cannot leave a key stuck down.
pub const MIN_HOLD_MS: u64 = 50;
pub const MAX_HOLD_MS: u64 = 5_000;
/// Most modifier keys held in one chord.
pub const MAX_CHORD_MODIFIERS: usize = 4;
/// Default time for a natural cursor transition.
pub const DEFAULT_MOVE_DURATION_MS: i64 = 240;
/// Smooth movement is bounded so a model cannot leave input running indefinitely.
pub const MIN_MOVE_DURATION_MS: i64 = 60;
pub const MAX_MOVE_DURATION_MS: i64 = 2_000;
pub(crate) const INPUT_FRAME_INTERVAL_MS: u64 = 16;
pub(crate) const DEFAULT_DRAG_DURATION_MS: u64 = DEFAULT_MOVE_DURATION_MS as u64;

/// Number of pointer samples for the bounded, approximately 60 Hz trajectory.
pub(crate) fn trajectory_steps(duration_ms: u64) -> usize {
    ((duration_ms + INPUT_FRAME_INTERVAL_MS - 1) / INPUT_FRAME_INTERVAL_MS).clamp(2, 125) as usize
}

/// Cubic smoothstep interpolation. The first and last cursor velocity are zero.
pub(crate) fn trajectory_point(
    from: (i32, i32),
    to: (i32, i32),
    step: usize,
    steps: usize,
) -> (i32, i32) {
    let t = (step as f64 / steps.max(1) as f64).clamp(0.0, 1.0);
    let eased = t * t * (3.0 - 2.0 * t);
    let x = f64::from(from.0) + (f64::from(to.0) - f64::from(from.0)) * eased;
    let y = f64::from(from.1) + (f64::from(to.1) - f64::from(from.1)) * eased;
    (x.round() as i32, y.round() as i32)
}
/// Most points a model may supply for one path gesture.
pub const MAX_PATH_POINTS: usize = 64;
/// Longest total path length in pixels.
pub const MAX_PATH_LENGTH_PX: f64 = 20_000.0;
/// Most interpolated pointer samples in one gesture (about 8 ms apart on Windows).
pub const MAX_PATH_SAMPLES: usize = 1_500;
const PATH_STEP_PX: f64 = 10.0;
const CIRCLE_SEGMENTS: usize = 48;
const MAX_CIRCLE_RADIUS: i64 = 2_000;

/// Parse a path spec: `circle:cx,cy,r` (closed circle) or `x,y;x,y;...` (freehand polyline).
pub fn parse_path(spec: &str) -> Result<Vec<(i64, i64)>, DesktopError> {
    let bad =
        || failure("path must be circle:cx,cy,r or 2 to 64 points like 100,100;200,150;300,100");
    let spec = spec.trim();
    let nums = |s: &str| -> Result<Vec<i64>, DesktopError> {
        s.split(',')
            .map(|n| n.trim().parse::<i64>().map_err(|_| bad()))
            .collect()
    };
    if let Some(rest) = spec.strip_prefix("circle:") {
        let v = nums(rest)?;
        let [cx, cy, r] = v[..] else {
            return Err(bad());
        };
        if !(5..=MAX_CIRCLE_RADIUS).contains(&r) {
            return Err(failure("circle radius must be 5 to 2000 pixels"));
        }
        let mut pts = Vec::with_capacity(CIRCLE_SEGMENTS + 1);
        for i in 0..=CIRCLE_SEGMENTS {
            let a = std::f64::consts::TAU * (i % CIRCLE_SEGMENTS) as f64 / CIRCLE_SEGMENTS as f64;
            pts.push((
                cx + (r as f64 * a.cos()).round() as i64,
                cy + (r as f64 * a.sin()).round() as i64,
            ));
        }
        return Ok(pts);
    }
    let mut pts = Vec::new();
    for part in spec.split(';') {
        let v = nums(part)?;
        let [x, y] = v[..] else { return Err(bad()) };
        pts.push((x, y));
    }
    if pts.len() < 2 || pts.len() > MAX_PATH_POINTS {
        return Err(bad());
    }
    Ok(pts)
}

/// Linear interpolation between consecutive points, at most ~10 px apart.
fn densify(points: &[(i32, i32)]) -> Result<Vec<(i32, i32)>, DesktopError> {
    let mut length = 0.0;
    for w in points.windows(2) {
        length += f64::from(w[1].0 - w[0].0).hypot(f64::from(w[1].1 - w[0].1));
    }
    if length > MAX_PATH_LENGTH_PX {
        return Err(failure("path is too long (limit 20000 pixels)"));
    }
    let mut out = vec![points[0]];
    for w in points.windows(2) {
        let d = f64::from(w[1].0 - w[0].0).hypot(f64::from(w[1].1 - w[0].1));
        let n = ((d / PATH_STEP_PX).ceil() as usize).max(1);
        for k in 1..=n {
            let t = k as f64 / n as f64;
            out.push((
                (f64::from(w[0].0) + f64::from(w[1].0 - w[0].0) * t).round() as i32,
                (f64::from(w[0].1) + f64::from(w[1].1 - w[0].1) * t).round() as i32,
            ));
        }
    }
    if out.len() > MAX_PATH_SAMPLES {
        return Err(failure(
            "path needs too many samples; use fewer or shorter segments",
        ));
    }
    Ok(out)
}
const MODIFIERS: &[&str] = &["ctrl", "shift", "alt", "win"];
const FUNCTION_KEYS: &[&str] = &[
    "f1", "f2", "f3", "f4", "f5", "f6", "f7", "f8", "f9", "f10", "f11", "f12",
];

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
    let single =
        matches!((chars.next(), chars.next()), (Some(c), None) if c.is_ascii_alphanumeric());
    single || ALLOWED_KEYS.contains(&key) || key == "insert" || FUNCTION_KEYS.contains(&key)
}

/// Parse `ctrl+shift+t` style text into lower-case tokens: up to four distinct modifiers
/// (ctrl, shift, alt, win) followed by exactly one key (a letter, digit, F1-F12, or a name from
/// `ALLOWED_KEYS`/`insert`).
pub fn parse_chord(spec: &str) -> Result<Vec<String>, DesktopError> {
    let bad = || {
        failure("key combination not allowed; use up to four modifiers (ctrl, shift, alt, win) then one key, like ctrl+c")
    };
    let tokens: Vec<String> = spec
        .split('+')
        .map(|t| t.trim().to_ascii_lowercase())
        .collect();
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
        let off =
            || failure("coordinates are outside the screen; call desktop_screen for its size");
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
        let (cursor_x, cursor_y) = self.backend.cursor_position().map_err(convert)?;
        let focus = self
            .backend
            .focused_window()
            .map(|(handle, pid)| format!(" focus={handle}:{pid}"))
            .unwrap_or_default();
        Ok(format!(
            "screen left={} top={} width={} height={} cursor={},{}{focus}",
            b.left,
            b.top,
            b.right - b.left,
            b.bottom - b.top,
            cursor_x,
            cursor_y
        ))
    }

    /// Move from the live pointer position along a bounded ease-in/ease-out trajectory.
    /// Cancellation, kill-switch and takeover checks run between every input sample.
    pub fn move_pointer(
        &self,
        x: i64,
        y: i64,
        requested_duration_ms: Option<i64>,
        cancel: &AtomicBool,
    ) -> Result<String, DesktopError> {
        let duration_ms = requested_duration_ms.unwrap_or(DEFAULT_MOVE_DURATION_MS);
        if !(MIN_MOVE_DURATION_MS..=MAX_MOVE_DURATION_MS).contains(&duration_ms) {
            return Err(failure("duration_ms must be between 60 and 2000"));
        }
        let (x, y) = self.on_screen(x, y)?;
        let interrupted = || {
            let _ = self.backend.release_all();
            DesktopError::Interrupted
        };
        let takeover = || {
            let _ = self.backend.release_all();
            DesktopError::UserTookControl
        };
        if cancel.load(Ordering::SeqCst) || self.kill.tripped() {
            return Err(interrupted());
        }
        if self.backend.user_took_control().unwrap_or(true) {
            return Err(takeover());
        }
        // A cursor-position probe is required to plan this trajectory. Treat probe failure
        // exactly like other takeover probes and release any input AOne may still own.
        let from = match self.backend.cursor_position() {
            Ok(position) => position,
            Err(_) => return Err(takeover()),
        };
        let to = (x, y);
        if from == to {
            return Ok(format!("pointer already at {x},{y}"));
        }

        let duration = Duration::from_millis(duration_ms as u64);
        let steps = trajectory_steps(duration_ms as u64);
        let started = Instant::now();
        for step in 1..=steps {
            if cancel.load(Ordering::SeqCst) || self.kill.tripped() {
                return Err(interrupted());
            }
            if self.backend.user_took_control().unwrap_or(true) {
                return Err(takeover());
            }
            let point = trajectory_point(from, to, step, steps);
            if let Err(error) = self.backend.move_to(point.0, point.1) {
                let _ = self.backend.release_all();
                return Err(convert(error));
            }
            let due = duration.mul_f64(step as f64 / steps as f64);
            if let Some(remaining) = due.checked_sub(started.elapsed()) {
                std::thread::sleep(remaining);
            }
        }
        Ok(format!(
            "moved pointer smoothly to {x},{y} in {steps} steps over {duration_ms}ms"
        ))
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
        self.move_pointer(i64::from(x), i64::from(y), None, cancel)?;
        self.guarded(cancel, || {
            self.backend.click_at(x, y, button_kind, count as u8)
        })?;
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
        self.move_pointer(i64::from(a.0), i64::from(a.1), None, cancel)?;
        self.guarded(cancel, || self.backend.drag(a, b))?;
        Ok(format!("dragged from {},{} to {},{}", a.0, a.1, b.0, b.1))
    }

    /// Hold the left button and move along `spec` (see `parse_path`). Every point must be on screen.
    pub fn draw_path(&self, spec: &str, cancel: &AtomicBool) -> Result<String, DesktopError> {
        let raw = parse_path(spec)?;
        let mut points = Vec::with_capacity(raw.len());
        for (x, y) in &raw {
            points.push(self.on_screen(*x, *y)?);
        }
        let dense = densify(&points)?;
        self.move_pointer(i64::from(points[0].0), i64::from(points[0].1), None, cancel)?;
        if cancel.load(Ordering::SeqCst) || self.kill.tripped() {
            let _ = self.backend.release_all();
            return Err(DesktopError::Interrupted);
        }
        if self.backend.user_took_control().unwrap_or(true) {
            let _ = self.backend.release_all();
            return Err(DesktopError::UserTookControl);
        }
        let out = self.backend.path(&dense, cancel);
        if cancel.load(Ordering::SeqCst) || self.kill.tripped() {
            let _ = self.backend.release_all();
            return Err(DesktopError::Interrupted);
        }
        if out.is_err() {
            let _ = self.backend.release_all();
        }
        out.map_err(convert)?;
        Ok(format!(
            "drew a path of {} points ({} samples) with the left button; verify the result on screen",
            points.len(),
            dense.len()
        ))
    }

    pub fn key_combo(&self, keys: &str, cancel: &AtomicBool) -> Result<String, DesktopError> {
        let chord = parse_chord(keys)?;
        self.guarded(cancel, || self.backend.chord(&chord))?;
        Ok(format!("pressed {}", chord.join("+")))
    }

    pub fn scroll_at(
        &self,
        x: i64,
        y: i64,
        direction: &str,
        notches: u32,
        cancel: &AtomicBool,
    ) -> Result<String, DesktopError> {
        let notches = notches.clamp(1, MAX_SCROLL_NOTCHES) as i32;
        let signed = match direction {
            "down" => notches,
            "up" => -notches,
            _ => return Err(failure("only up and down scrolling is supported")),
        };
        self.move_pointer(x, y, None, cancel)?;
        self.guarded(cancel, || self.backend.wheel(signed))?;
        Ok(format!("scrolled {direction} {notches} notches"))
    }

    /// Hold a key or chord, for example to walk in a game.
    pub fn hold_keys(
        &self,
        keys: &str,
        millis: u64,
        cancel: &AtomicBool,
    ) -> Result<String, DesktopError> {
        let chord = parse_chord(keys)?;
        let millis = millis.clamp(MIN_HOLD_MS, MAX_HOLD_MS);
        self.guarded(cancel, || {
            self.backend
                .hold(&chord, Duration::from_millis(millis), cancel)
        })?;
        Ok(format!("held {} for {millis} ms", chord.join("+")))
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
