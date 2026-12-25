//! `desktop_screenshot`: one screenshot (whole screen, or the front window on request) that the model looks at (OPT-074).
//! The image rides on the tool result and a short-lived owner-scoped Chat event; the Host also
//! archives each successful one-shot PNG in the local screenshot Library. Permitted vision-capable Chat routes may also receive the pixels for analysis. Capture profile,
//! monitor choice and allow/block privacy rules are applied by the source built in `bootstrap`.
use crate::chat_tools::{Approver, ToolContext, ToolFactory};
use base64::Engine;
use kira_chat::gateway::{ToolCall, ToolSpec};
use kira_chat::tools::{with_image, ToolPort, ToolResult};
use serde_json::json;
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use kira_desktop::dpi::FrameTransform;

pub const SCREENSHOT_TOOL_NAME: &str = "desktop_screenshot";
pub const PREVIOUS_SCREENSHOT_TOOL_NAME: &str = "desktop_previous_screenshot";
const MAX_PREVIOUS_SCREENSHOT_BYTES: usize = 4 * 1024 * 1024;
const PREVIOUS_SCREENSHOT_TTL: Duration = Duration::from_secs(5 * 60);
const PREVIOUS_SCREENSHOT_CACHE_CAPACITY: usize = 16;

type ScreenshotCacheKey = (String, String, String);
type ScreenshotCache = Arc<Mutex<HashMap<ScreenshotCacheKey, CachedScreenshot>>>;

#[derive(Clone)]
struct CachedScreenshot {
    captured_at: Instant,
    png: Vec<u8>,
}

fn cache_previous_screenshot(cache: &ScreenshotCache, key: ScreenshotCacheKey, png: &[u8]) {
    if png.is_empty() || png.len() > MAX_PREVIOUS_SCREENSHOT_BYTES {
        return;
    }
    let now = Instant::now();
    let mut entries = cache.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    entries.retain(|_, entry| now.saturating_duration_since(entry.captured_at) <= PREVIOUS_SCREENSHOT_TTL);
    if !entries.contains_key(&key) && entries.len() >= PREVIOUS_SCREENSHOT_CACHE_CAPACITY {
        if let Some(oldest_key) = entries.iter()
            .min_by_key(|(_, entry)| entry.captured_at)
            .map(|(key, _)| key.clone())
        {
            entries.remove(&oldest_key);
        }
    }
    entries.insert(key, CachedScreenshot { captured_at: now, png: png.to_vec() });
}

fn clear_previous_screenshot(cache: &ScreenshotCache, key: &ScreenshotCacheKey) {
    cache.lock().unwrap_or_else(|poisoned| poisoned.into_inner()).remove(key);
}

fn explicitly_requests_new_screenshot(text: &str) -> bool {
    let normalized = text.to_lowercase().replace('\u{200c}', " ");
    let negated = [
        "don't",
        "do not",
        "never",
        "not take",
        "without",
        "no screenshot",
        "لازم نیست",
        "نگیر",
        "نمی خواهم",
        "نمیخوام",
        "نخواهم",
        "عدم نیاز",
        "بدون گرفتن",
    ];
    if negated.iter().any(|phrase| normalized.contains(phrase)) {
        return false;
    }
    [
        "take a screenshot",
        "take screenshot",
        "capture a screenshot",
        "capture screenshot",
        "grab a screenshot",
        "screenshot my screen",
        "screenshot the screen",
        "screenshot of the screen",
        "take a screenshot of my screen",
        "take a screenshot of the screen",
        "screen capture",
        "capture my screen",
        "can you screenshot",
        "please screenshot",
        "اسکرین شات بگیر",
        "اسکرین شات از صفحه بگیر",
        "یه اسکرین شات از صفحه بگیر",
        "از صفحه اسکرین شات بگیر",
        "اسکرین شات جدید بگیر",
        "از صفحه عکس بگیر",
        "عکس از صفحه بگیر",
        "عکس صفحه بگیر",
        "از صفحه اسکرین بگیر",
        "یه اسکرین شات بگیر",
        "یک اسکرین شات بگیر",
    ].iter().any(|phrase| normalized.contains(phrase))
}

fn previous_screenshot(cache: &ScreenshotCache, key: &ScreenshotCacheKey) -> Result<(Vec<u8>, u64), &'static str> {
    let mut entries = cache.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    let Some(entry) = entries.get(key) else {
        return Err("No recent screenshot is available in this conversation. Ask for a new screenshot only when a fresh capture is requested.");
    };
    let age = entry.captured_at.elapsed();
    if age > PREVIOUS_SCREENSHOT_TTL {
        entries.remove(key);
        return Err("The previous screenshot has expired. Ask for a new screenshot only when a fresh capture is requested.");
    }
    Ok((entry.png.clone(), age.as_millis().min(u128::from(u64::MAX)) as u64))
}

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
    cache: ScreenshotCache,
}

impl ScreenshotTools {
    pub fn new(source: ScreenshotSource) -> Self {
        Self { source, cache: Arc::new(Mutex::new(HashMap::new())) }
    }
}

struct ScreenshotToolPort {
    source: ScreenshotSource,
    cache: ScreenshotCache,
    cache_key: ScreenshotCacheKey,
    allow_new_capture: bool,
    cancel: Arc<AtomicBool>,
    live: bool,
}

/// Live voice has no reply text to carry a `[[at:…]]` marker, so it marks spots with this call;
/// the island draws it from the tool-call event.
const MARK_TOOL_NAME: &str = "desktop_mark_screen";

fn mark_spec() -> ToolSpec {
    let coordinate = json!({"type": "integer", "minimum": 0, "maximum": 1000});
    ToolSpec {
        name: MARK_TOOL_NAME.to_owned(),
        description: "Draw on the owner's screen to show a spot you are talking about. For a button, field, link or any visible text, pass just those words as target; the exact position is found for you. Only for something with no text (part of a picture, a game) estimate x1,y1 (and x2,y2 for an area) as thousandths 0-1000 of the live video frame. This draws only; it clicks nothing.".to_owned(),
        schema: json!({"type": "object", "properties": {"target": {"type": "string", "description": "Visible name of the button, field or link to mark."}, "x1": coordinate, "y1": coordinate, "x2": coordinate, "y2": coordinate, "cx": {"type": "integer"}, "cy": {"type": "integer"}, "width": {"type": "integer"}, "height": {"type": "integer"}, "label": {"type": "string", "description": "A few words shown next to the mark, in the owner's language."}}, "additionalProperties": false}),
    }
}

fn err(text: &str) -> ToolResult {
    ToolResult { text: text.into(), is_error: true }
}

impl ToolFactory for ScreenshotTools {
    fn open(&self, ctx: ToolContext, _approve: Approver) -> Option<Box<dyn ToolPort>> {
        if !ctx.character.eq_ignore_ascii_case("kira") {
            return None;
        }
        let live = ctx.session == "live";
        let cache_key = (ctx.character, ctx.session, ctx.conversation_id);
        Some(Box::new(ScreenshotToolPort {
            source: Arc::clone(&self.source),
            cache: Arc::clone(&self.cache),
            cache_key,
            allow_new_capture: explicitly_requests_new_screenshot(&ctx.user_text),
            cancel: Arc::clone(&ctx.cancel),
            live,
        }))
    }

    fn system_guidance(&self, ctx: &ToolContext) -> Option<String> {
        (ctx.character == "kira").then(|| {
            "Eye Vision is continuous live-screen input for a Gemini Live session. For a question about what is visible now, use desktop_live_frame to read the newest fresh frame already accepted by that active stream; it never captures another image. If that frame is stale or unavailable, say so and do not call desktop_screenshot as a fallback. For a follow-up about a screenshot already taken in this conversation, call desktop_previous_screenshot to reuse the exact same pixels; it does not capture or change the image. Call desktop_screenshot only when the owner explicitly requests a new one-shot screenshot, and call it exactly once even when Eye Vision is off. A one-shot screenshot does not enable Eye Mode. The previous screenshot cache is temporary, limited to this session and conversation, and expires after five minutes. The microphone button starts live voice only; it does not enable Eye Vision. To share the screen continuously, the owner must turn on the Eye button beneath the character portrait. desktop_screenshot attaches the PNG visibly in Chat only when you pass send=true (do that only when the owner asks to be sent or shown the picture, not when you just need to look), and always saves a durable local copy in Library; when the active model route supports image input, it also provides the pixels to your vision context; if the route cannot see images, do not claim you analyzed them. It runs without an extra approval prompt because the owner explicitly requested the one-shot capture; the Host still applies foreground-window, allowlist/blocklist and sensitive-window privacy checks to the foreground window. Capture the current screen exactly as it is by default; do not minimize or hide Kira, change the foreground app, scroll, navigate, resize, change zoom, or switch tabs to prepare a screenshot. Kira must remain visible and the foreground window must not be changed. Pass target=\"window\" only when the owner explicitly asks for one app or window (open or focus that app first). You receive a trusted frame_id, HWND, PID, monitor and frame-to-screen transform. Before named UIA actions, call desktop_snapshot with the returned expected_hwnd and expected_pid; the Host rejects mismatches. For coordinates, use the supplied transform rather than assuming 1:1 pixels. After every mutation, obtain a fresh screenshot or UIA snapshot and compare the requested postcondition; a dispatch result alone is not proof of success. If capture is refused or fails, report the exact safe reason returned by the Host and do not describe a screen you have not seen.".to_owned()
                + " When your answer is about one particular spot in a whole-screen image you looked at, end the reply with [[at:X,Y]], where X and Y are thousandths (0-1000) of the image width and height, so that spot is ringed on screen with your answer beside it. To outline an area instead, use [[box:X1,Y1,X2,Y2]] (left, top, right, bottom). For a button, field or link, do not estimate: call desktop_scan and use [[px:CX,CY,WIDTH,HEIGHT]] with its exact centre and size in screen pixels. Use at most one, and none for a single-window capture or a general answer. The owner does not see the marker."
                + "\n\n"
                + crate::capability_guidance::CHAT
        })
    }
}

impl ToolPort for ScreenshotToolPort {
    fn specs(&self) -> Vec<ToolSpec> {
        let mut specs = vec![
            ToolSpec {
                name: SCREENSHOT_TOOL_NAME.to_owned(),
                description: "Take one new screenshot only when the owner explicitly requests a fresh one-shot capture. Captures the whole screen by default; use target=window only when the owner asks for a single app or window. Sensitive windows are blocked by the privacy rules.".to_owned(),
                schema: json!({"type": "object", "properties": {"target": {"type": "string", "enum": ["screen", "window"]}, "send": {"type": "boolean", "description": "true only when the owner asked to be sent or shown the picture; omit when you only need to look at the screen."}}, "additionalProperties": false}),
            },
            ToolSpec {
                name: PREVIOUS_SCREENSHOT_TOOL_NAME.to_owned(),
                description: "Reuse the exact most recent owner-requested screenshot from this same conversation. This never captures a new image.".to_owned(),
                schema: json!({"type": "object", "properties": {}, "additionalProperties": false}),
            },
        ];
        if self.live {
            // Live watches the video and has no user text to authorise a new capture, so offering
            // the one-shot screenshot there only produces refused calls.
            specs.retain(|spec| spec.name != SCREENSHOT_TOOL_NAME);
            specs.push(mark_spec());
        }
        specs
    }

    fn execute(&self, call: &ToolCall, cancel: &AtomicBool) -> ToolResult {
        if cancel.load(Ordering::Acquire) || self.cancel.load(Ordering::Acquire) {
            return err("cancelled");
        }
        if self.live && call.name == MARK_TOOL_NAME {
            return ToolResult { text: "Marked on the screen.".into(), is_error: false };
        }
        if call.name == PREVIOUS_SCREENSHOT_TOOL_NAME {
            return match previous_screenshot(&self.cache, &self.cache_key) {
                Ok((png, age_ms)) => {
                    let b64 = base64::engine::general_purpose::STANDARD.encode(&png);
                    ToolResult {
                        text: with_image(
                            &format!("Reusing the exact screenshot previously captured in this conversation; no new capture was made. Screenshot age: {age_ms} ms."),
                            "image/png",
                            &b64,
                        ),
                        is_error: false,
                    }
                }
                Err(reason) => err(reason),
            };
        }
        if call.name != SCREENSHOT_TOOL_NAME {
            return err("unknown tool");
        }
        if !self.allow_new_capture {
            return err("A new screenshot was not explicitly requested. Use desktop_live_frame for the current screen or desktop_previous_screenshot for the earlier image.");
        }
        clear_previous_screenshot(&self.cache, &self.cache_key);
        let window_only = call.arguments.get("target").and_then(|v| v.as_str()) == Some("window");
        match (self.source)(window_only) {
            Ok((png, width, height, observation)) => {
                if cancel.load(Ordering::Acquire) || self.cancel.load(Ordering::Acquire) {
                    return err("cancelled");
                }
                cache_previous_screenshot(&self.cache, self.cache_key.clone(), &png);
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
        ScreenshotToolPort {
            source,
            cache: Arc::new(Mutex::new(HashMap::new())),
            cache_key: ("kira".into(), "session-test".into(), "conversation-test".into()),
            allow_new_capture: true,
            cancel: Arc::new(AtomicBool::new(false)),
            live: false,
        }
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
    fn general_screen_question_cannot_trigger_an_implicit_new_capture() {
        let calls = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let seen = Arc::clone(&calls);
        let mut p = port(Arc::new(move |_| {
            seen.fetch_add(1, Ordering::SeqCst);
            Ok((vec![1, 2, 3], 4, 5, observation()))
        }));
        p.allow_new_capture = false;
        let result = p.execute(&call(), &AtomicBool::new(false));
        assert!(result.is_error);
        assert!(result.text.contains("was not explicitly requested"));
        assert_eq!(calls.load(Ordering::SeqCst), 0);
    }

    #[test]
    fn screenshot_capture_intent_requires_a_new_capture_command() {
        assert!(explicitly_requests_new_screenshot("الان اسکرین‌شات بگیر"));
        assert!(explicitly_requests_new_screenshot("Please take a screenshot"));
        assert!(!explicitly_requests_new_screenshot("توی اسکرین‌شاتی که گرفتی چی بود؟"));
        assert!(!explicitly_requests_new_screenshot("What's on the screen right now?"));
        assert!(!explicitly_requests_new_screenshot("Don't take a screenshot; reuse the previous one."));
        assert!(!explicitly_requests_new_screenshot("اسکرین شات نگیر، همون قبلی رو بخون"));
    }

    #[test]
    fn previous_screenshot_reuses_exact_pixels_without_calling_capture_again() {
        let calls = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let seen = Arc::clone(&calls);
        let mut p = port(Arc::new(move |_| {
            seen.fetch_add(1, Ordering::SeqCst);
            Ok((vec![1, 2, 3], 4, 5, observation()))
        }));
        let captured = p.execute(&call(), &AtomicBool::new(false));
        assert!(!captured.is_error);
        let mut previous = call();
        previous.name = PREVIOUS_SCREENSHOT_TOOL_NAME.to_owned();
        let reused = p.execute(&previous, &AtomicBool::new(false));
        assert!(!reused.is_error);
        let (text, image) = split_image(&reused.text);
        assert!(text.contains("no new capture was made"));
        assert_eq!(image, Some(("image/png", "AQID")));
        assert_eq!(calls.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn previous_screenshot_isolated_by_conversation_and_expires() {
        let cache: ScreenshotCache = Arc::new(Mutex::new(HashMap::new()));
        let first = ("kira".to_owned(), "session".to_owned(), "conversation-a".to_owned());
        let other = ("kira".to_owned(), "session".to_owned(), "conversation-b".to_owned());
        cache_previous_screenshot(&cache, first.clone(), b"png");
        assert!(previous_screenshot(&cache, &other).is_err());
        assert_eq!(previous_screenshot(&cache, &first).map(|(png, _)| png), Ok(b"png".to_vec()));

        {
            let mut entries = cache.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
            if let Some(entry) = entries.get_mut(&first) {
                entry.captured_at = Instant::now() - PREVIOUS_SCREENSHOT_TTL - Duration::from_secs(1);
            }
        }
        assert!(previous_screenshot(&cache, &first).is_err());
        assert!(!cache.lock().unwrap_or_else(|poisoned| poisoned.into_inner()).contains_key(&first));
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
        let context = ToolContext::new_for_conversation(
            "kira".into(),
            "session".into(),
            "conversation".into(),
            "request".into(),
            String::new(),
            Arc::new(AtomicBool::new(false)),
        );
        let guidance = tools.system_guidance(&context).expect("Kira gets screenshot guidance");
        assert!(guidance.contains("desktop_live_frame"));
        assert!(guidance.contains("desktop_previous_screenshot"));
        assert!(guidance.contains("exactly once"));
        assert!(guidance.contains("exactly once even when Eye Vision is off"));
        assert!(guidance.contains("attaches the PNG visibly in Chat only when you pass send=true"));
        assert!(guidance.contains("saves a durable local copy in Library"));
        assert!(guidance.contains("does not enable Eye Mode"));
        assert!(guidance.contains("do not minimize or hide Kira, change the foreground app, scroll, navigate, resize, change zoom, or switch tabs"));
        assert!(guidance.contains("do not minimize or hide Kira"));
        assert!(guidance.contains("Kira must remain visible"));
        assert!(!guidance.contains("do not call or retry desktop_screenshot"));
    }

    #[test]
    fn only_the_kira_character_gets_the_tool() {
        let f = ScreenshotTools::new(Arc::new(|_| Ok((vec![1], 1, 1, observation()))));
        let ctx = |c: &str| ToolContext::new_for_conversation(
            c.into(),
            "s".into(),
            "conversation".into(),
            "r".into(),
            String::new(),
            Arc::new(AtomicBool::new(false)),
        );
        let approve: Approver = Arc::new(|_| true);
        assert!(f.open(ctx("kira"), approve.clone()).is_some());
        assert!(f.open(ctx("ren"), approve).is_none());
    }
}
