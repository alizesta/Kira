//! Xbox 360 controller through the ViGEmBus driver, which the owner installs once.
use crate::backend::BackendError;
use crate::gamepad::{GamepadBackend, PadState};
use std::sync::{Mutex, PoisonError};
use vigem_client::{Client, TargetId, XButtons, XGamepad, Xbox360Wired};

/// Plugged in on first use and unplugged when dropped.
#[derive(Default)]
pub struct VigemPad(Mutex<Option<Xbox360Wired<Client>>>);

fn fail(error: vigem_client::Error) -> BackendError {
    BackendError::Failed(format!(
        "virtual gamepad failed ({error}); is the ViGEmBus driver installed?"
    ))
}

fn plug() -> Result<Xbox360Wired<Client>, BackendError> {
    let client = Client::connect().map_err(fail)?;
    let mut pad = Xbox360Wired::new(client, TargetId::XBOX360_WIRED);
    pad.plugin().map_err(fail)?;
    pad.wait_ready().map_err(fail)?;
    Ok(pad)
}

impl GamepadBackend for VigemPad {
    fn set(&self, state: &PadState) -> Result<(), BackendError> {
        let stick = |v: f32| (v.clamp(-1.0, 1.0) * f32::from(i16::MAX)) as i16;
        let trigger = |v: f32| (v.clamp(0.0, 1.0) * f32::from(u8::MAX)) as u8;
        let report = XGamepad {
            buttons: XButtons { raw: state.buttons },
            left_trigger: trigger(state.left_trigger),
            right_trigger: trigger(state.right_trigger),
            thumb_lx: stick(state.left.0),
            thumb_ly: stick(state.left.1),
            thumb_rx: stick(state.right.0),
            thumb_ry: stick(state.right.1),
        };
        let mut slot = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        if slot.is_none() {
            *slot = Some(plug()?);
        }
        let Some(pad) = slot.as_mut() else {
            return Err(BackendError::Unavailable);
        };
        let sent = pad.update(&report).map_err(fail);
        if sent.is_err() {
            // Unplug so a half-applied state cannot stay held; the next press reconnects.
            *slot = None;
        }
        sent
    }
}
