//! A virtual game controller, so AOne can be player two without sharing the owner's mouse and
//! keyboard. Every press is bounded and returns the pad to neutral on every exit path.
use crate::backend::BackendError;
use crate::controller::KillSwitch;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

pub const MIN_PRESS_MS: u64 = 50;
pub const MAX_PRESS_MS: u64 = 5_000;

/// Names and their XInput bits.
pub const BUTTONS: [(&str, u16); 15] = [
    ("up", 0x0001),
    ("down", 0x0002),
    ("left", 0x0004),
    ("right", 0x0008),
    ("start", 0x0010),
    ("back", 0x0020),
    ("ls", 0x0040),
    ("rs", 0x0080),
    ("lb", 0x0100),
    ("rb", 0x0200),
    ("guide", 0x0400),
    ("a", 0x1000),
    ("b", 0x2000),
    ("x", 0x4000),
    ("y", 0x8000),
];

/// Sticks run from -1 to 1 (up and right are positive), triggers from 0 to 1.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct PadState {
    pub buttons: u16,
    pub left: (f32, f32),
    pub right: (f32, f32),
    pub left_trigger: f32,
    pub right_trigger: f32,
}

pub fn button_bit(name: &str) -> Option<u16> {
    let name = name.trim().to_ascii_lowercase();
    BUTTONS
        .iter()
        .find(|(known, _)| *known == name)
        .map(|(_, bit)| *bit)
}

pub trait GamepadBackend: Send + Sync {
    /// Apply `state` to the controller, plugging it in first when needed.
    fn set(&self, state: &PadState) -> Result<(), BackendError>;
}

#[derive(Clone)]
pub struct Gamepad {
    backend: Arc<dyn GamepadBackend>,
    kill: KillSwitch,
}

impl Gamepad {
    pub fn new(backend: Arc<dyn GamepadBackend>, kill: KillSwitch) -> Self {
        Self { backend, kill }
    }

    /// Hold `state` for `millis`, then release everything. Returns the time actually held.
    pub fn press(
        &self,
        state: &PadState,
        millis: u64,
        cancel: &AtomicBool,
    ) -> Result<u64, BackendError> {
        let stopped = || cancel.load(Ordering::SeqCst) || self.kill.tripped();
        if stopped() {
            return Err(BackendError::Failed("interrupted".into()));
        }
        let millis = millis.clamp(MIN_PRESS_MS, MAX_PRESS_MS);
        let held = self.backend.set(state);
        let started = Instant::now();
        while held.is_ok() && !stopped() && started.elapsed() < Duration::from_millis(millis) {
            std::thread::sleep(Duration::from_millis(16));
        }
        let released = self.backend.set(&PadState::default());
        held.and(released)?;
        if stopped() {
            return Err(BackendError::Failed("interrupted".into()));
        }
        Ok(millis)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    #[derive(Default)]
    struct Recorder(Mutex<Vec<PadState>>);
    impl GamepadBackend for Recorder {
        fn set(&self, state: &PadState) -> Result<(), BackendError> {
            self.0
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .push(*state);
            Ok(())
        }
    }

    #[test]
    fn a_press_always_returns_to_neutral_and_stop_blocks_it() {
        let recorder = Arc::new(Recorder::default());
        let kill = KillSwitch::default();
        let pad = Gamepad::new(recorder.clone(), kill.clone());
        let state = PadState {
            buttons: button_bit("A").unwrap_or_default(),
            ..PadState::default()
        };
        assert_eq!(
            pad.press(&state, 1, &AtomicBool::new(false)),
            Ok(MIN_PRESS_MS)
        );
        assert_eq!(
            *recorder.0.lock().unwrap_or_else(|e| e.into_inner()),
            [state, PadState::default()]
        );
        kill.trip();
        assert!(pad.press(&state, 100, &AtomicBool::new(false)).is_err());
        assert_eq!(
            recorder.0.lock().unwrap_or_else(|e| e.into_inner()).len(),
            2
        );
    }
}
