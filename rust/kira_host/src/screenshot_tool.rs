//! `desktop_screenshot`: one owner-approved screenshot that the model looks at (OPT-074).
//! The image rides on the tool result (`kira_chat::tools::with_image`), is never stored by the
//! Host, and only a Google route turns it into pixels. Eye-mode settings, monitor choice and the
//! allow/block privacy rules are applied by the capture source the Host builds in `bootstrap`.
use crate::chat_tools::{Approver, ToolContext, ToolFactory};
use base64::Engine;
use kira_chat::gateway::{ToolCall, ToolSpec};
use kira_chat::tools::{with_image, ToolPort, ToolResult};
use serde_json::json;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use kira_desktop::dpi::FrameTransform;

pub const SCREENSHOT_TOOL_NAME: &str = "desktop_screenshot";

/// Trusted identity and coordinate transform for the exact captured frame.
#[derive(Clone, Debug)]
pub struct ScreenshotObservation {
    pub frame_id: String,
    pub hwnd: u64,
    pub pid: u32,
    pub monitor_id: String,
    pub captured_at_ms: u64,
    pub transform: FrameTransform,
}

/// Returns PNG bytes, dimensions and the trusted frame identity, or a short safe reason.
pub type ScreenshotSource = Arc<dyn Fn() -> Result<(Vec<u8>, u32, u32, ScreenshotObservation), String> + Send + Sync>;

pub struct ScreenshotTools {
    source: ScreenshotSource,
}

impl ScreenshotTools {
    pub fn new(source: ScreenshotSource) -> Self {
        Self { source }
    }
}

struct ScreenshotToolPort {
    source: ScreenshotSource,
    approve: Approver,
    cancel: Arc<AtomicBool>,
}

fn err(text: &str) -> ToolResult {
    ToolResult { text: text.into(), is_error: true }
}

impl ToolFactory for ScreenshotTools {
    fn open(&self, ctx: ToolContext, approve: Approver) -> Option<Box<dyn ToolPort>> {
        (ctx.character == "kira").then(|| {
            Box::new(ScreenshotToolPort {
                source: Arc::clone(&self.source),
                approve,
                cancel: Arc::clone(&ctx.cancel),
            }) as Box<dyn ToolPort>
        })
    }

    fn system_guidance(&self, ctx: &ToolContext) -> Option<String> {
        (ctx.character == "kira").then(|| {
            "Eye Vision is the continuous live-screen input for a Gemini Live session. The microphone button starts live voice only; it does not enable Eye Vision. To share the screen live, tell the owner to turn on the Eye button beneath the character portrait. When the owner is asking about the current live screen and Eye Vision is off, do not call or retry desktop_screenshot: explain that the Eye button must be enabled first. Only use desktop_screenshot when the owner explicitly requests a separate one-time screenshot; the owner approves each capture and you receive one image plus a trusted frame_id, HWND, PID, monitor and frame-to-screen transform. Before named UIA actions, call desktop_snapshot with the returned expected_hwnd and expected_pid; the Host rejects mismatches. For coordinates, use the supplied transform rather than assuming 1:1 pixels. After every mutation, obtain a fresh screenshot or UIA snapshot and compare the requested postcondition; a dispatch result alone is not proof of success. If capture is refused or fails, say so and do not describe a screen you have not seen.".to_owned()
        })
    }
}

impl ToolPort for ScreenshotToolPort {
    fn specs(&self) -> Vec<ToolSpec> {
        vec![ToolSpec {
            name: SCREENSHOT_TOOL_NAME.to_owned(),
            description: "Take one screenshot of the owner's screen and look at it. Needs the owner's approval each time; sensitive windows are blocked by the privacy rules.".to_owned(),
            schema: json!({"type": "object", "properties": {}, "additionalProperties": false}),
        }]
    }

    fn execute(&self, call: &ToolCall, cancel: &AtomicBool) -> ToolResult {
        if call.name != SCREENSHOT_TOOL_NAME {
            return err("unknown tool");
        }
        if cancel.load(Ordering::Acquire) || self.cancel.load(Ordering::Acquire) {
            return err("cancelled");
        }
        if !(self.approve)("Take a screenshot of your screen and show it to the AI model") {
            return err("the owner did not approve this screenshot");
        }
        match (self.source)() {
            Ok((png, width, height, observation)) => {
                let b64 = base64::engine::general_purpose::STANDARD.encode(&png);
                ToolResult {
                    text: with_image(
                        &format!(
                            "Screenshot attached: {width}x{height} pixels. Trusted observation: frame_id={} hwnd={} pid={} monitor={} captured_at_ms={} screen_rect={:?} frame_size={:?}. Before a named UIA action, call desktop_snapshot with expected_hwnd={} and expected_pid={}; reject the action if the identity does not match.", observation.frame_id, observation.hwnd, observation.pid, observation.monitor_id, observation.captured_at_ms, observation.transform.screen_rect(), observation.transform.frame_size(), observation.hwnd, observation.pid
                        ),
                        "image/png",
                        &b64,
                    ),
                    is_error: false,
                }
            }
            Err(reason) => err(&format!("screenshot failed: {reason}")),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use kira_chat::tools::split_image;
    use std::sync::atomic::AtomicUsize;

    fn port(approved: bool, source: ScreenshotSource) -> (ScreenshotToolPort, Arc<AtomicUsize>) {
        let asked = Arc::new(AtomicUsize::new(0));
        let counter = Arc::clone(&asked);
        let approve: Approver = Arc::new(move |_| {
            counter.fetch_add(1, Ordering::SeqCst);
            approved
        });
        (ScreenshotToolPort { source, approve, cancel: Arc::new(AtomicBool::new(false)) }, asked)
    }

    fn observation() -> ScreenshotObservation {
        use kira_desktop::dpi::{FrameTransform, ScreenRect};
        ScreenshotObservation {
            frame_id: "frame-test".into(),
            hwnd: 10,
            pid: 20,
            monitor_id: "DISPLAY1".into(),
            captured_at_ms: 1234,
            transform: FrameTransform::new(
                ScreenRect { left: -100, top: 0, right: 100, bottom: 100 },
                200, 100,
            ).expect("valid transform"),
        }
    }

    fn call() -> ToolCall {
        ToolCall { id: "s1".into(), name: SCREENSHOT_TOOL_NAME.into(), arguments: json!({}) }
    }

    #[test]
    fn approved_capture_attaches_a_png_image() {
        let (p, asked) = port(true, Arc::new(|| Ok((vec![1, 2, 3], 4, 5, observation()))));
        let r = p.execute(&call(), &AtomicBool::new(false));
        assert!(!r.is_error);
        assert_eq!(asked.load(Ordering::SeqCst), 1);
        let (text, image) = split_image(&r.text);
        assert!(text.contains("4x5"));
        assert!(text.contains("frame_id=frame-test"));
        assert!(text.contains("hwnd=10 pid=20"));
        assert!(text.contains("expected_hwnd=10"));
        assert!(text.contains("captured_at_ms=1234"));
        assert_eq!(image, Some(("image/png", "AQID")));
    }

    #[test]
    fn declined_capture_never_touches_the_screen() {
        let touched = Arc::new(AtomicBool::new(false));
        let flag = Arc::clone(&touched);
        let (p, _) = port(false, Arc::new(move || {
            flag.store(true, Ordering::SeqCst);
            Ok((vec![1], 1, 1, observation()))
        }));
        let r = p.execute(&call(), &AtomicBool::new(false));
        assert!(r.is_error);
        assert!(!touched.load(Ordering::SeqCst));
    }

    #[test]
    fn privacy_refusal_and_cancel_are_errors_without_an_image() {
        let (p, _) = port(true, Arc::new(|| Err("blocked by privacy rules".into())));
        let r = p.execute(&call(), &AtomicBool::new(false));
        assert!(r.is_error && split_image(&r.text).1.is_none() && r.text.contains("privacy"));
        let (p, asked) = port(true, Arc::new(|| Ok((vec![1], 1, 1, observation()))));
        assert!(p.execute(&call(), &AtomicBool::new(true)).is_error);
        assert_eq!(asked.load(Ordering::SeqCst), 0, "no prompt after cancel");
    }

    #[test]
    fn only_the_kira_character_gets_the_tool() {
        let f = ScreenshotTools::new(Arc::new(|| Ok((vec![1], 1, 1, observation()))));
        let ctx = |c: &str| ToolContext::new(
            c.into(),
            "s".into(),
            "r".into(),
            String::new(),
            Arc::new(AtomicBool::new(false)),
        );
        let approve: Approver = Arc::new(|_| true);
        assert!(f.open(ctx("kira"), approve.clone()).is_some());
        assert!(f.open(ctx("ren"), approve).is_none());
    }
}
