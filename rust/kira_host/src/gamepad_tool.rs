//! `desktop_gamepad`: short, bounded controller input so AOne can play as a second player.
use crate::chat_tools::{Approver, ToolContext, ToolFactory};
use kira_chat::gateway::{ToolCall, ToolSpec};
use kira_chat::tools::{ToolPort, ToolResult};
use kira_desktop::controller::KillSwitch;
use kira_desktop::gamepad::{button_bit, Gamepad, GamepadBackend, PadState};
use kira_desktop::lease::InputLease;
use serde_json::{json, Value};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

const TOOL_NAME: &str = "desktop_gamepad";

#[derive(Clone)]
pub struct GamepadTools {
    pad: Gamepad,
    lease: InputLease,
    kill: KillSwitch,
    standing: crate::desktop::StandingAccess,
}

/// The virtual controller of this platform, if it has one.
pub fn platform_backend() -> Option<Arc<dyn GamepadBackend>> {
    #[cfg(windows)]
    {
        Some(Arc::new(kira_desktop::gamepad_vigem::VigemPad::default()))
    }
    #[cfg(not(windows))]
    {
        None
    }
}

impl GamepadTools {
    pub fn new(backend: Arc<dyn GamepadBackend>, kill: KillSwitch, lease: InputLease) -> Self {
        Self {
            pad: Gamepad::new(backend, kill.clone()),
            lease,
            kill,
            standing: Default::default(),
        }
    }

    pub fn with_standing_access(mut self, access: crate::desktop::StandingAccess) -> Self {
        self.standing = access;
        self
    }
}

impl GamepadTools {
    /// One bounded press for a caller that already has approval and holds the input lease.
    pub(crate) fn press_args(&self, args: &Value, cancel: &AtomicBool) -> Result<String, String> {
        let (state, millis) = parse(args)?;
        let held = self.pad.press(&state, millis, cancel).map_err(|reason| format!("{reason:?}"))?;
        Ok(format!("held for {held} ms and released"))
    }
}

fn number(args: &Value, key: &str) -> f32 {
    args.get(key).and_then(Value::as_f64).unwrap_or(0.0) as f32
}

fn parse(args: &Value) -> Result<(PadState, u64), String> {
    let mut state = PadState {
        buttons: 0,
        left: (number(args, "left_x"), number(args, "left_y")),
        right: (number(args, "right_x"), number(args, "right_y")),
        left_trigger: number(args, "left_trigger"),
        right_trigger: number(args, "right_trigger"),
    };
    for name in args
        .get("buttons")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
    {
        let name = name.as_str().unwrap_or_default();
        state.buttons |= button_bit(name).ok_or_else(|| format!("unknown button: {name}"))?;
    }
    if state == PadState::default() {
        return Err("give at least one button, stick or trigger".into());
    }
    let seconds = args.get("seconds").and_then(Value::as_f64).unwrap_or(0.15);
    Ok((state, (seconds.clamp(0.0, 5.0) * 1000.0) as u64))
}

struct Port {
    tools: GamepadTools,
    approve: Approver,
    cancel: Arc<AtomicBool>,
    /// One yes covers this conversation turn, or the whole Live session.
    approved: AtomicBool,
}

impl ToolPort for Port {
    fn specs(&self) -> Vec<ToolSpec> {
        let axis = json!({"type": "number", "description": "-1 to 1; up and right are positive"});
        vec![ToolSpec {
            name: TOOL_NAME.into(),
            description: "Press buttons or move sticks on AOne's own virtual Xbox controller (player two), then release. Look at the screen again before the next move.".into(),
            schema: json!({
                "type": "object",
                "properties": {
                    "buttons": {"type": "array", "items": {"type": "string"}, "description": "a b x y lb rb ls rs start back guide up down left right"},
                    "left_x": axis, "left_y": axis, "right_x": axis, "right_y": axis,
                    "left_trigger": {"type": "number"}, "right_trigger": {"type": "number"},
                    "seconds": {"type": "number", "description": "how long to hold, up to 5; default is a tap"}
                }
            }),
        }]
    }

    fn execute(&self, call: &ToolCall, cancel: &AtomicBool) -> ToolResult {
        let error = |text: String| ToolResult {
            text,
            is_error: true,
        };
        if call.name != TOOL_NAME {
            return error("unknown tool".into());
        }
        let (state, millis) = match parse(&call.arguments) {
            Ok(parsed) => parsed,
            Err(reason) => return error(reason),
        };
        if self.cancel.load(Ordering::SeqCst) || cancel.load(Ordering::SeqCst) {
            return error("cancelled".into());
        }
        if !self.approved.load(Ordering::SeqCst) {
            if !(self.approve)("Let AOne play with a virtual game controller?") {
                return error("The owner did not approve the controller.".into());
            }
            self.approved.store(true, Ordering::SeqCst);
        }
        let _input = match self.tools.lease.try_acquire("another controller press") {
            Ok(guard) => guard,
            Err(holder) => {
                return error(format!(
                    "input is in use by {holder}; wait for it to finish"
                ))
            }
        };
        match self.tools.pad.press(&state, millis, cancel) {
            Ok(held) => ToolResult {
                text: format!("held for {held} ms and released"),
                is_error: false,
            },
            Err(reason) => error(format!("{reason:?}")),
        }
    }
}

impl ToolFactory for GamepadTools {
    fn open(&self, ctx: ToolContext, approve: Approver) -> Option<Box<dyn ToolPort>> {
        (ctx.character == "kira").then(|| {
            Box::new(Port {
                tools: self.clone(),
                approve: self.standing.wrap(approve, self.kill.clone()),
                cancel: ctx.cancel,
                approved: AtomicBool::new(false),
            }) as Box<dyn ToolPort>
        })
    }
}
