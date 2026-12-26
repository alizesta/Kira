//! Cadence and unchanged-frame suppression; keeps only a small signature, never image buffers.
use std::time::Duration;

#[derive(Clone, Debug)]
pub struct VisionPolicy {
    pub name: &'static str,
    pub interval: Duration,
    /// Maximum time an unchanged view may remain unrefreshed for the consumer.
    pub heartbeat: Duration,
    pub change_threshold: f64,
    pub max_width: u32,
    pub max_height: u32,
    pub jpeg_quality: u8,
}

pub fn policy_for(name: &str) -> VisionPolicy {
    let p = |name, secs: f64, heartbeat_secs: f64, th, w, h, q| VisionPolicy {
        name,
        interval: Duration::from_secs_f64(secs),
        heartbeat: Duration::from_secs_f64(heartbeat_secs),
        change_threshold: th,
        max_width: w,
        max_height: h,
        jpeg_quality: q,
    };
    match name.trim().to_lowercase().as_str() {
        // Full resolution for reading screen text on demand; never streamed.
        "ocr" => p("ocr", 1.0, 3.0, 0.035, 2560, 1440, 92),
        "smart" => p("smart", 1.0, 3.0, 0.035, 768, 432, 78),
        "fast" => p("fast", 0.5, 1.0, 0.025, 960, 540, 80),
        _ => p("economic", 5.0, 10.0, 0.045, 768, 432, 75),
    }
}

fn signature(bytes: &[u8]) -> u64 {
    // FNV-1a: a cheap change signature, not a security hash.
    bytes.iter().fold(0xcbf2_9ce4_8422_2325, |h, b| {
        (h ^ u64::from(*b)).wrapping_mul(0x0100_0000_01b3)
    })
}

pub struct FrameGate {
    policy: VisionPolicy,
    last_at: Option<Duration>,
    last_kept_at: Option<Duration>,
    last_sig: Option<u64>,
    last_sample: Vec<u8>,
    pub captured: u64,
    pub analyzed: u64,
    pub skipped_unchanged: u64,
}

impl FrameGate {
    pub fn new(policy: VisionPolicy) -> Self {
        Self {
            policy,
            last_at: None,
            last_kept_at: None,
            last_sig: None,
            last_sample: Vec::new(),
            captured: 0,
            analyzed: 0,
            skipped_unchanged: 0,
        }
    }

    pub fn set_policy(&mut self, policy: VisionPolicy) {
        self.policy = policy;
        self.last_at = None;
        self.last_kept_at = None;
        self.last_sig = None;
        self.last_sample.clear();
    }

    pub fn accept(&mut self, now: Duration, frame: &[u8], force: bool, sample: &[u8]) -> bool {
        self.captured += 1;
        if frame.is_empty() {
            return false;
        }
        if !force
            && self
                .last_at
                .is_some_and(|t| now.saturating_sub(t) < self.policy.interval)
        {
            return false;
        }
        self.last_at = Some(now);
        // Hashed only for frames that pass the cadence check: a frame can be megabytes.
        let sig = signature(frame);
        let unchanged = if !force && !sample.is_empty() && sample.len() == self.last_sample.len() {
            let delta: u64 = sample
                .iter()
                .zip(&self.last_sample)
                .map(|(a, b)| u64::from(a.abs_diff(*b)))
                .sum();
            (delta as f64) / (255.0 * sample.len() as f64) < self.policy.change_threshold
        } else {
            !force && self.last_sig == Some(sig)
        };
        let heartbeat_due = self.last_kept_at
            .is_none_or(|last| now.saturating_sub(last) >= self.policy.heartbeat);
        if unchanged && !force && !heartbeat_due {
            self.skipped_unchanged += 1;
            return false;
        }
        self.last_kept_at = Some(now);
        self.last_sig = Some(sig);
        if !sample.is_empty() {
            self.last_sample = sample.to_vec();
        }
        self.analyzed += 1;
        true
    }
}
