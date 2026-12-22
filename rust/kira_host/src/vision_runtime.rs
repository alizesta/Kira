//! Per-turn, read-only Eye Vision runtime truth for Kira's model context.
//!
//! Unlike keyword-triggered diagnostics, this guidance is attached to every Kira turn.
//! It reads the existing Settings, Capture, Voice and Vision owners; it creates no second
//! runtime, session, worker, store or permission path.

use crate::capture::CaptureHandle;
use crate::chat_tools::{Approver, ToolContext, ToolFactory};
use crate::vision_live::{VisionLiveController, VisionLiveStatus};
use kira_app::voice::{VoiceHandle, VoicePhase, VoiceRuntimeStatus};
use kira_chat::tools::ToolPort;
use kira_voice_runtime::routing::VoiceRoute;
use serde_json::{json, Value};
use std::sync::Arc;

/// Read-only projection of the existing protected Eye Mode setting.
pub type EyeModeEnabledReader = Arc<dyn Fn() -> Result<bool, String> + Send + Sync>;

pub struct VisionRuntimeGuidance {
    voice: VoiceHandle,
    vision: VisionLiveController,
    capture: CaptureHandle,
    eye_mode_enabled: EyeModeEnabledReader,
}

impl VisionRuntimeGuidance {
    pub fn new(
        voice: VoiceHandle,
        vision: VisionLiveController,
        capture: CaptureHandle,
        eye_mode_enabled: EyeModeEnabledReader,
    ) -> Self {
        Self { voice, vision, capture, eye_mode_enabled }
    }

    fn snapshot(&self) -> Value {
        // Read each source exactly once so the model receives one coherent best-effort
        // snapshot, rather than a mixture of values from repeated IPC/poll calls.
        let eye_mode = (self.eye_mode_enabled)();
        let capture_available = self.capture.available();
        let vision = self.vision.status();
        let voice = self.voice.status();

        let now_ms = unix_now_ms();
        let state = classify_state(
            eye_mode.as_ref().ok().copied(),
            capture_available,
            voice.as_ref().ok(),
            &vision,
            now_ms,
        );
        let voice_json = match &voice {
            Ok(status) => json!({
                "available": true,
                "phase": voice_phase_name(status.phase),
                "opening": status.opening,
                "active_route": status.active_route.map(VoiceRoute::as_str),
                "last_error_code": status.last_error_code,
            }),
            Err(_) => json!({
                "available": false,
                "error": "voice_status_unavailable",
            }),
        };
        let eye_error = eye_mode.as_ref().err().map(String::as_str);
        let last_frame_age_ms = vision.last_frame_sent_unix_ms.map(|sent_at| {
            now_ms.saturating_sub(sent_at)
        });

        json!({
            "state": state,
            "eye_mode_enabled": eye_mode.as_ref().ok(),
            "eye_mode_error": eye_error,
            "capture_available": capture_available,
            "voice": voice_json,
            "vision": {
                "worker_running": vision.running,
                "frames_sent_this_run": vision.frames_sent,
                "last_frame_sent_unix_ms": vision.last_frame_sent_unix_ms,
                "last_frame_age_ms": last_frame_age_ms,
                "expected_frame_interval_ms": vision.expected_frame_interval_ms,
                "last_error": vision.last_error,
            },
        })
    }
}

impl ToolFactory for VisionRuntimeGuidance {
    fn open(&self, _ctx: ToolContext, _approve: Approver) -> Option<Box<dyn ToolPort>> {
        // No model-callable mutation or extra capability is needed. The live status is
        // sampled by system_guidance for every Kira turn before the model request is built.
        None
    }

    fn system_guidance(&self, ctx: &ToolContext) -> Option<String> {
        if !ctx.character.eq_ignore_ascii_case("kira") {
            return None;
        }

        let snapshot = self.snapshot();
        Some(format!(
            concat!(
                "KIRA EYE VISION — AUTHORITATIVE RUNTIME SNAPSHOT FOR THIS TURN\n{snapshot}\n\n",
                "Mandatory interpretation: Use this snapshot, not assumptions about your model identity, ",
                "to answer questions about Eye Vision, real-time viewing, or screen streaming. Do not claim ",
                "that Vision or a real-time channel is absent or unsupported when this runtime reports it ",
                "enabled or running. State 'active' only when the snapshot state is 'active': Eye Mode is ",
                "enabled, capture is available, Gemini Live Voice is ready, the Vision worker is running, ",
                "and at least one frame has been accepted by the Live transport in this run within two times ",
                "the reported expected_frame_interval_ms. A 'stalled' state means the last accepted frame ",
                "is older than that freshness budget; never call a stalled stream active. ",
                "'starting_no_frame_yet' means the worker has started but no frame has yet been accepted. ",
                "Report disabled, unavailable, waiting, not-started, and error states distinctly; if a ",
                "source is unknown, say its status could not be read instead of guessing. This metadata ",
                "proves runtime/transport state only; do not describe screen contents unless visual pixels ",
                "are actually present in the current model input. The stream is routed to the Gemini Live ",
                "Voice session and is not necessarily attached as pixels to a separate text-chat request. ",
                "An HTTP 503 is a provider/transport failure, not proof that Eye Mode is disabled or ",
                "that Vision is unsupported."
            ),
            snapshot = snapshot
        ))
    }
}

fn classify_state(
    eye_mode_enabled: Option<bool>,
    capture_available: bool,
    voice: Option<&VoiceRuntimeStatus>,
    vision: &VisionLiveStatus,
    now_ms: u64,
) -> &'static str {
    match eye_mode_enabled {
        None => return "status_unknown",
        Some(false) => return "disabled",
        Some(true) => {}
    }
    if !capture_available {
        return "capture_unavailable";
    }
    if vision.last_error.is_some() {
        return "error";
    }
    let Some(voice) = voice else {
        return "voice_status_unavailable";
    };
    if voice.opening {
        return "connecting";
    }
    if voice.phase != VoicePhase::Ready {
        return "voice_not_ready";
    }
    if voice.active_route != Some(VoiceRoute::GeminiLive) {
        return "voice_route_not_gemini_live";
    }
    if !vision.running {
        return "not_started";
    }
    if vision.frames_sent == 0 {
        return "starting_no_frame_yet";
    }
    let Some(last_frame_sent) = vision.last_frame_sent_unix_ms else {
        return "status_unknown";
    };
    let expected_interval = vision.expected_frame_interval_ms;
    if expected_interval == 0 {
        return "status_unknown";
    }
    if now_ms.saturating_sub(last_frame_sent) > expected_interval.saturating_mul(2) {
        return "stalled";
    }
    "active"
}

fn voice_phase_name(phase: VoicePhase) -> &'static str {
    match phase {
        VoicePhase::Built => "built",
        VoicePhase::Recovered => "recovered",
        VoicePhase::Ready => "ready",
        VoicePhase::Stopping => "stopping",
        VoicePhase::Stopped => "stopped",
    }
}

fn unix_now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|duration| duration.as_millis().min(u128::from(u64::MAX)) as u64)
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::vision_live::VisionLiveStatus;

    fn live_voice() -> VoiceRuntimeStatus {
        VoiceRuntimeStatus {
            phase: VoicePhase::Ready,
            opening: false,
            active_route: Some(VoiceRoute::GeminiLive),
            last_error_code: None,
            last_error_message: None,
            last_error_detail: None,
        }
    }

    fn active_vision() -> VisionLiveStatus {
        VisionLiveStatus {
            running: true,
            last_error: None,
            frames_sent: 3,
            last_frame_sent_unix_ms: Some(1_800_000_000_000),
            expected_frame_interval_ms: 10_000,
        }
    }

    #[test]
    fn only_reports_active_after_live_transport_accepts_a_frame() {
        assert_eq!(
            classify_state(Some(true), true, Some(&live_voice()), &active_vision(), 1_800_000_000_500),
            "active"
        );
        let mut starting = active_vision();
        starting.frames_sent = 0;
        starting.last_frame_sent_unix_ms = None;
        assert_eq!(
            classify_state(Some(true), true, Some(&live_voice()), &starting, 1_800_000_000_500),
            "starting_no_frame_yet"
        );
    }

    #[test]
    fn stale_frame_delivery_is_not_reported_as_active() {
        let vision = active_vision();
        assert_eq!(
            classify_state(Some(true), true, Some(&live_voice()), &vision, 1_800_000_021_000),
            "stalled"
        );
    }

    #[test]
    fn distinguishes_disabled_unavailable_waiting_and_failed_states() {
        let vision = active_vision();
        assert_eq!(classify_state(Some(false), true, Some(&live_voice()), &vision, 1_800_000_000_500), "disabled");
        assert_eq!(classify_state(Some(true), false, Some(&live_voice()), &vision, 1_800_000_000_500), "capture_unavailable");
        assert_eq!(classify_state(Some(true), true, None, &vision, 1_800_000_000_500), "voice_status_unavailable");

        let mut opening = live_voice();
        opening.opening = true;
        assert_eq!(classify_state(Some(true), true, Some(&opening), &vision, 1_800_000_000_500), "connecting");

        let mut failed = active_vision();
        failed.last_error = Some("gemini_live_video_rejected_frame".to_owned());
        assert_eq!(classify_state(Some(true), true, Some(&live_voice()), &failed, 1_800_000_000_500), "error");
    }

    #[test]
    fn unknown_settings_never_become_a_false_disabled_or_unsupported_claim() {
        assert_eq!(classify_state(None, true, Some(&live_voice()), &active_vision(), 1_800_000_000_500), "status_unknown");
    }

    #[test]
    fn runtime_status_is_injected_for_plain_realtime_questions_without_keyword_gating() {
        let voice_service = kira_app::voice::VoiceRuntimeService::new();
        let voice = voice_service.handle();
        let capture_service = crate::capture::CaptureWorkerService::new();
        let capture = capture_service.handle();
        let vision = VisionLiveController::new(capture.clone(), voice.clone());
        let enabled: EyeModeEnabledReader = Arc::new(|| Ok(true));
        let guidance = VisionRuntimeGuidance::new(voice, vision, capture, enabled);
        let context = ToolContext::new(
            "kira".to_owned(),
            "session".to_owned(),
            "request".to_owned(),
            "الان ریل تایمت فعاله؟".to_owned(),
            Arc::new(std::sync::atomic::AtomicBool::new(false)),
        );
        let prompt = guidance.system_guidance(&context).expect("Kira gets runtime state every turn");
        assert!(prompt.contains("KIRA EYE VISION"));
        assert!(prompt.contains("frames_sent_this_run"));
        assert!(prompt.contains("HTTP 503"));
    }

    #[test]
    fn other_characters_do_not_receive_kira_runtime_guidance() {
        let voice_service = kira_app::voice::VoiceRuntimeService::new();
        let voice = voice_service.handle();
        let capture_service = crate::capture::CaptureWorkerService::new();
        let capture = capture_service.handle();
        let vision = VisionLiveController::new(capture.clone(), voice.clone());
        let enabled: EyeModeEnabledReader = Arc::new(|| Ok(true));
        let guidance = VisionRuntimeGuidance::new(voice, vision, capture, enabled);
        let context = ToolContext::new(
            "ren".to_owned(),
            "session".to_owned(),
            "request".to_owned(),
            "Is real time active?".to_owned(),
            Arc::new(std::sync::atomic::AtomicBool::new(false)),
        );
        assert!(guidance.system_guidance(&context).is_none());
    }
}
