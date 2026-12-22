//! `desktop_screenshot`: one screenshot (whole screen, or the front window on request) that the model looks at (OPT-074).
//! The image rides on the tool result and a short-lived owner-scoped Chat event; the Host also
//! archives each successful one-shot PNG in the local screenshot Library. Google routes may also receive the pixels for analysis. Capture profile,
//! monitor choice and allow/block privacy rules are applied by the source built in `bootstrap`.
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
/// The argument is `true` when only the front window was asked for.
pub type ScreenshotSource = Arc<dyn Fn(bool) -> Result<(Vec<u8>, u32, u32, ScreenshotObservation), String> + Send + Sync>;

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
    cancel: Arc<AtomicBool>,
}

fn err(text: &str) -> ToolResult {
    ToolResult { text: text.into(), is_error: true }
}

impl ToolFactory for ScreenshotTools {
    fn open(&self, ctx: ToolContext, _approve: Approver) -> Option<Box<dyn ToolPort>> {
        (ctx.character == "kira").then(|| {
            Box::new(ScreenshotToolPort {
                source: Arc::clone(&self.source),
                cancel: Arc::clone(&ctx.cancel),
            }) as Box<dyn ToolPort>
        })
    }

    fn system_guidance(&self, ctx: &ToolContext) -> Option<String> {
        (ctx.character == "kira").then(|| {
            "Eye Vision is continuous live-screen input for a Gemini Live session; turning it on is required only for continuous sharing. A one-time desktop_screenshot is a separate, owner-requested snapshot: when the owner explicitly asks you to take, send, or show a screenshot, call desktop_screenshot exactly once even when Eye Vision is off. This one-shot Snapshot does not enable Eye Mode, start live sharing, or change any setting. Do not take a screenshot for a general question about the screen unless the owner explicitly asks for a fresh screenshot. The microphone button starts live voice only; it does not enable Eye Vision. To share the screen continuously, the owner must turn on the Eye button beneath the character portrait. desktop_screenshot attaches the PNG visibly in Chat only when you pass send=true (do that only when the owner asks to be sent or shown the picture, not when you just need to look), and always saves a durable local copy in Library; when the active model route supports image input, it also provides the pixels to your vision context; if the route cannot see images, do not claim you analyzed them. It runs without an extra approval prompt because the owner explicitly requested the one-shot capture; the Host still applies foreground-window, allowlist/blocklist and sensitive-window privacy checks. Capture the current screen exactly as it is by default; do not minimize or hide Kira, change the foreground app, scroll, navigate, resize, change zoom, or switch tabs to prepare a screenshot. Kira must remain visible and the foreground window must not be changed. Pass target=\"window\" only when the owner explicitly asks for one app or window (open or focus that app first). You receive a trusted frame_id, HWND, PID, monitor and frame-to-screen transform. Before named UIA actions, call desktop_snapshot with the returned expected_hwnd and expected_pid; the Host rejects mismatches. For coordinates, use the supplied transform rather than assuming 1:1 pixels. After every mutation, obtain a fresh screenshot or UIA snapshot and compare the requested postcondition; a dispatch result alone is not proof of success. If capture is refused or fails, report the exact safe reason returned by the Host and do not describe a screen you have not seen. In particular, if the reason says a protected window is present on this monitor, explain that another visible window on the same monitor triggered the full-screen privacy check; do not misattribute this to Windows permissions or Gemini Live, and do not try to bypass the privacy policy.".to_owned()
                + "\n\n"
                + crate::capability_guidance::CHAT
        })
    }
}

impl ToolPort for ScreenshotToolPort {
    fn specs(&self) -> Vec<ToolSpec> {
        vec![ToolSpec {
            name: SCREENSHOT_TOOL_NAME.to_owned(),
            description: "Take one screenshot of the owner's screen and look at it. Captures the whole screen by default; use target=window only when the owner asks for a single app or window. Sensitive windows are blocked by the privacy rules.".to_owned(),
            schema: json!({"type": "object", "properties": {"target": {"type": "string", "enum": ["screen", "window"]}, "send": {"type": "boolean", "description": "true only when the owner asked to be sent or shown the picture; omit when you only need to look at the screen."}}, "additionalProperties": false}),
        }]
    }

    fn execute(&self, call: &ToolCall, cancel: &AtomicBool) -> ToolResult {
        if call.name != SCREENSHOT_TOOL_NAME {
            return err("unknown tool");
        }
        if cancel.load(Ordering::Acquire) || self.cancel.load(Ordering::Acquire) {
            return err("cancelled");
        }
        let window_only = call.arguments.get("target").and_then(|v| v.as_str()) == Some("window");
        match (self.source)(window_only) {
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

    fn port(source: ScreenshotSource) -> ScreenshotToolPort {
        ScreenshotToolPort { source, cancel: Arc::new(AtomicBool::new(false)) }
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
    fn capture_attaches_a_png_image() {
        let p = port(Arc::new(|_| Ok((vec![1, 2, 3], 4, 5, observation()))));
        let r = p.execute(&call(), &AtomicBool::new(false));
        assert!(!r.is_error);
        let (text, image) = split_image(&r.text);
        assert!(text.contains("4x5"));
        assert!(text.contains("frame_id=frame-test"));
        assert!(text.contains("hwnd=10 pid=20"));
        assert!(text.contains("expected_hwnd=10"));
        assert!(text.contains("captured_at_ms=1234"));
        assert_eq!(image, Some(("image/png", "AQID")));
    }

    #[test]
    fn whole_screen_unless_a_window_is_asked_for() {
        let seen = Arc::new(std::sync::Mutex::new(Vec::new()));
        let log = Arc::clone(&seen);
        let p = port(Arc::new(move |window_only| {
            log.lock().unwrap().push(window_only);
            Ok((vec![1], 1, 1, observation()))
        }));
        p.execute(&call(), &AtomicBool::new(false));
        let mut window = call();
        window.arguments = json!({"target": "window"});
        p.execute(&window, &AtomicBool::new(false));
        assert_eq!(*seen.lock().unwrap(), [false, true]);
    }

    #[test]
    fn privacy_refusal_and_cancel_are_errors_without_an_image() {
        let p = port(Arc::new(|_| Err("blocked by privacy rules".into())));
        let r = p.execute(&call(), &AtomicBool::new(false));
        assert!(r.is_error && split_image(&r.text).1.is_none() && r.text.contains("privacy"));
        let p = port(Arc::new(|_| Ok((vec![1], 1, 1, observation()))));
        assert!(p.execute(&call(), &AtomicBool::new(true)).is_error);
    }

    #[test]
    fn one_shot_screenshot_is_separate_from_continuous_eye_mode() {
        let tools = ScreenshotTools::new(Arc::new(|_| Err("not used".into())));
        let context = ToolContext::new(
            "kira".into(),
            "session".into(),
            "request".into(),
            String::new(),
            Arc::new(AtomicBool::new(false)),
        );
        let guidance = tools.system_guidance(&context).expect("Kira gets screenshot guidance");
        assert!(guidance.contains("exactly once even when Eye Vision is off"));
        assert!(guidance.contains("attaches the PNG visibly in Chat only when you pass send=true"));
        assert!(guidance.contains("saves a durable local copy in Library"));
        assert!(guidance.contains("does not enable Eye Mode"));
        assert!(guidance.contains("do not minimize or hide Kira, change the foreground app, scroll, navigate, resize, change zoom, or switch tabs"));
        assert!(guidance.contains("do not minimize or hide Kira"));
        assert!(guidance.contains("Kira must remain visible"));
        assert!(guidance.contains("another visible window on the same monitor"));
        assert!(guidance.contains("do not misattribute this to Windows permissions or Gemini Live"));
        assert!(!guidance.contains("do not call or retry desktop_screenshot"));
    }

    #[test]
    fn only_the_kira_character_gets_the_tool() {
        let f = ScreenshotTools::new(Arc::new(|_| Ok((vec![1], 1, 1, observation()))));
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
