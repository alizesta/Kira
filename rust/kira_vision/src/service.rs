//! The single vision authority: Eye/Game modes compose consent, foreground-window privacy,
//! cadence gating, freshness/budget routing and a safe-action allowlist. Frames stay in
//! memory only; nothing here persists raw screen data.
use std::collections::HashMap;
use std::time::Duration;

use crate::consent::{Consent, Purpose};
use crate::gate::{policy_for, FrameGate};
use crate::orchestrator::{Budget, FrameJob, Orchestrator, Route, MAX_PAYLOAD_BYTES};
use crate::privacy::{Verdict, WindowInfo, WindowPolicy};

/// Longest OCR text that may leave this service.
pub const MAX_OCR_CHARS: usize = 8_000;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Mode {
    Off,
    /// Desktop Eye Mode: observe the screen and answer; never act.
    Eye,
    /// Game Mode: observe and comment; never act.
    Game,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Action {
    Observe,
    Comment,
    ReadText,
    Click,
    TypeText,
    LaunchProcess,
}

#[derive(Debug, Eq, PartialEq)]
pub enum Admission {
    Accepted { frame_id: String, route: Route },
    Dropped(String),
}

pub struct VisionService {
    consent: Consent,
    windows: WindowPolicy,
    orchestrator: Orchestrator,
    gates: HashMap<String, FrameGate>,
    modes: HashMap<String, Mode>,
    policy_name: String,
}

impl VisionService {
    pub fn new(windows: WindowPolicy, max_age: Duration, budget: Budget) -> Self {
        Self {
            consent: Consent::default(),
            windows,
            orchestrator: Orchestrator::new(2, max_age, budget),
            gates: HashMap::new(),
            modes: HashMap::new(),
            policy_name: "economic".into(),
        }
    }

    pub fn consent_mut(&mut self) -> &mut Consent {
        &mut self.consent
    }

    pub fn mode(&self, session: &str) -> Mode {
        self.modes.get(session).copied().unwrap_or(Mode::Off)
    }

    /// Cadence profile ("economic" | "smart" | "fast"); applies to every session's gate.
    pub fn set_cadence(&mut self, name: &str) {
        self.policy_name = name.to_owned();
        for g in self.gates.values_mut() {
            g.set_policy(policy_for(name));
        }
    }

    /// Update the bounded frame budget for subsequent admissions.
    pub fn set_budget(&mut self, budget: Budget) {
        self.orchestrator.set_budget(budget);
    }

    /// Enabling a mode needs per-session consent; turning it off is always allowed and
    /// cancels in-flight work for that session.
    pub fn set_mode(&mut self, session: &str, mode: Mode) -> Result<(), String> {
        if mode == Mode::Off {
            self.modes.remove(session);
            self.orchestrator.cancel_session(session);
            self.gates.remove(session);
            return Ok(());
        }
        if !self.consent.has(session, Purpose::ContinuousDesktop) {
            return Err("capture_consent_missing".into());
        }
        self.modes.insert(session.to_owned(), mode);
        Ok(())
    }

    /// Revoking consent stops the mode immediately and drops queued frames.
    pub fn revoke(&mut self, session: &str) {
        self.consent.revoke_all(session);
        let _ = self.set_mode(session, Mode::Off);
    }

    /// Observation and commentary are the only actions any vision mode may take.
    pub fn authorize_action(&self, session: &str, action: Action) -> Result<(), String> {
        match (self.mode(session), action) {
            (Mode::Off, _) => Err("vision_mode_off".into()),
            (_, Action::Observe | Action::Comment) => Ok(()),
            (_, Action::ReadText) => {
                if self.consent.has(session, Purpose::Snapshot)
                    || self.consent.has(session, Purpose::ContinuousDesktop)
                {
                    Ok(())
                } else {
                    Err("capture_consent_missing".into())
                }
            }
            (_, Action::Click | Action::TypeText | Action::LaunchProcess) => {
                Err("vision_modes_cannot_act".into())
            }
        }
    }

    /// Admit one captured frame, or say exactly why it was dropped.
    #[allow(clippy::too_many_arguments)]
    pub fn submit(
        &mut self,
        session: &str,
        window: Option<&WindowInfo>,
        frame: Vec<u8>,
        sample: &[u8],
        live_ready: bool,
        cloud: bool,
        now: Duration,
    ) -> Admission {
        let drop = |why: &str| Admission::Dropped(why.to_owned());
        if self.mode(session) == Mode::Off {
            return drop("vision_mode_off");
        }
        if !self.consent.has(session, Purpose::ContinuousDesktop) {
            return drop("capture_consent_missing");
        }
        if cloud && !self.consent.has(session, Purpose::CloudUpload) {
            return drop("cloud_consent_missing");
        }
        if live_ready && !self.consent.has(session, Purpose::LiveStream) {
            return drop("live_consent_missing");
        }
        if let Verdict::Denied(why) = self.windows.evaluate(window) {
            return Admission::Dropped(why);
        }
        if frame.is_empty() || frame.len() > MAX_PAYLOAD_BYTES {
            return drop("frame_size_invalid");
        }
        let policy = policy_for(&self.policy_name);
        let gate = self
            .gates
            .entry(session.to_owned())
            .or_insert_with(|| FrameGate::new(policy));
        if !gate.accept(now, &frame, false, sample) {
            return drop("cadence_or_unchanged");
        }
        let context = self.orchestrator.context(session, now);
        match self.orchestrator.decide(&context, live_ready, true, now) {
            Route::Drop(why) => Admission::Dropped(why.to_owned()),
            route => {
                let frame_id = context.frame_id.clone();
                if self.orchestrator.enqueue(FrameJob {
                    context,
                    payload: frame,
                }) {
                    Admission::Accepted { frame_id, route }
                } else {
                    self.orchestrator.abandon(&frame_id);
                    drop("queue_rejected")
                }
            }
        }
    }

    pub fn take(&mut self) -> Option<FrameJob> {
        self.orchestrator.take()
    }

    /// Route chosen at admission time; consumers use it to dispatch the frame
    /// to Live transport or the analysis worker without re-running policy.
    pub fn route_for(&self, frame_id: &str) -> Option<&Route> {
        self.orchestrator.route_for(frame_id)
    }

    pub fn finish(&mut self, frame_id: &str) {
        self.orchestrator.finish(frame_id);
    }

    /// OCR output is only released for a currently allowed window, and bounded.
    pub fn release_ocr(
        &self,
        session: &str,
        window: Option<&WindowInfo>,
        text: &str,
    ) -> Result<String, String> {
        self.authorize_action(session, Action::ReadText)?;
        if let Verdict::Denied(why) = self.windows.evaluate(window) {
            return Err(why);
        }
        Ok(text.chars().take(MAX_OCR_CHARS).collect())
    }
}


#[cfg(test)]
mod tests {
    use super::*;

    fn test_window() -> WindowInfo {
        WindowInfo {
            hwnd: 1,
            pid: 2,
            rect: Some((0, 0, 640, 480)),
            exe: "game.exe".to_owned(),
            title: "Game".to_owned(),
            path: r"C:\Games\game.exe".to_owned(),
        }
    }

    #[test]
    fn live_admission_requires_separate_continuous_cloud_and_stream_consent() {
        let session = "kira";
        let mut service = VisionService::new(
            WindowPolicy::new(&[]),
            Duration::from_secs(5),
            Budget {
                per_minute: 12,
                min_interval: Duration::ZERO,
            },
        );

        assert_eq!(
            service.set_mode(session, Mode::Eye),
            Err("capture_consent_missing".to_owned())
        );

        service.consent_mut().grant(session, Purpose::ContinuousDesktop);
        service.set_mode(session, Mode::Eye).expect("continuous consent permits Eye mode");

        let frame = vec![0x42; 64];
        let sample = [0x10, 0x20, 0x30, 0x40];
        let window = test_window();

        assert_eq!(
            service.submit(session, Some(&window), frame.clone(), &sample, true, true, Duration::ZERO),
            Admission::Dropped("cloud_consent_missing".to_owned())
        );

        service.consent_mut().grant(session, Purpose::CloudUpload);
        assert_eq!(
            service.submit(session, Some(&window), frame.clone(), &sample, true, true, Duration::ZERO),
            Admission::Dropped("live_consent_missing".to_owned())
        );

        service.consent_mut().grant(session, Purpose::LiveStream);
        assert!(matches!(
            service.submit(session, Some(&window), frame, &sample, true, true, Duration::ZERO),
            Admission::Accepted { route: Route::Live, .. }
        ));
    }

    #[test]
    fn revoking_live_vision_consent_cancels_queued_frames() {
        let session = "kira";
        let mut service = VisionService::new(
            WindowPolicy::new(&[]),
            Duration::from_secs(5),
            Budget {
                per_minute: 12,
                min_interval: Duration::ZERO,
            },
        );
        for purpose in [Purpose::ContinuousDesktop, Purpose::CloudUpload, Purpose::LiveStream] {
            service.consent_mut().grant(session, purpose);
        }
        service.set_mode(session, Mode::Eye).expect("all required consent was granted");

        let admission = service.submit(
            session,
            Some(&test_window()),
            vec![0x42; 64],
            &[0x10, 0x20, 0x30, 0x40],
            true,
            true,
            Duration::ZERO,
        );
        assert!(matches!(admission, Admission::Accepted { route: Route::Live, .. }));

        service.revoke(session);
        assert_eq!(service.mode(session), Mode::Off);
        assert!(service.take().is_none());
    }
}
