//! Worker-side transcript hold/merge policy shared with the Python speech front-end.
use kira_voice_text::{grace_for, merge_text};
use std::time::{Duration, Instant};

pub const DEFAULT_MAX_HOLD: Duration = Duration::from_secs(40);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TurnHoldConfig { pub max_hold: Duration }
impl Default for TurnHoldConfig {
    fn default() -> Self { Self { max_hold: DEFAULT_MAX_HOLD } }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TurnHoldStatus {
    pub has_pending_text: bool,
    pub flush_at: Option<Instant>,
    pub max_deadline: Option<Instant>,
}

/// Aggregates recognized segments across brief pauses. It deliberately keeps
/// ASR/text ownership outside the audio callback and preserves the existing
/// grace_for, merge_text, and 40-second maximum-hold policy.
#[derive(Debug)]
pub struct TurnHoldBuffer {
    config: TurnHoldConfig,
    pending: String,
    first_segment_at: Option<Instant>,
    flush_at: Option<Instant>,
}
impl TurnHoldBuffer {
    pub fn new(config: TurnHoldConfig) -> Self {
        Self { config, pending: String::new(), first_segment_at: None, flush_at: None }
    }
    pub fn pending(&self) -> &str { &self.pending }
    pub fn is_empty(&self) -> bool { self.pending.is_empty() }

    pub fn status(&self) -> TurnHoldStatus {
        TurnHoldStatus {
            has_pending_text: !self.pending.is_empty(),
            flush_at: self.flush_at,
            max_deadline: self.first_segment_at.and_then(|start| start.checked_add(self.config.max_hold)),
        }
    }

    /// Merge one final ASR segment and calculate the same sentence/connector
    /// grace interval as the current Python speech-text implementation.
    /// Empty segments do not extend the hold deadline.
    pub fn push_segment(&mut self, text: &str, now: Instant) {
        let segment = text.trim();
        if segment.is_empty() { return; }
        self.pending = merge_text(&self.pending, segment);
        let first = *self.first_segment_at.get_or_insert(now);
        let grace_seconds = grace_for(&self.pending);
        let grace = if grace_seconds.is_finite() && grace_seconds > 0.0 {
            Duration::from_secs_f32(grace_seconds.min(10.0))
        } else {
            Duration::ZERO
        };
        let requested = now.checked_add(grace).unwrap_or(now);
        let maximum = first.checked_add(self.config.max_hold).unwrap_or(requested);
        self.flush_at = Some(requested.min(maximum));
    }

    pub fn is_due(&self, now: Instant) -> bool {
        if self.pending.is_empty() { return false; }
        self.flush_at.map(|deadline| now >= deadline).unwrap_or(false)
            || self.first_segment_at
                .and_then(|start| start.checked_add(self.config.max_hold))
                .map(|deadline| now >= deadline)
                .unwrap_or(false)
    }

    /// Return the completed user turn if its grace or maximum-hold deadline elapsed.
    pub fn take_due(&mut self, now: Instant) -> Option<String> {
        if !self.is_due(now) { return None; }
        Some(self.take_pending())
    }
    /// Explicitly flush regardless of grace, e.g. shutdown or route change.
    pub fn flush(&mut self) -> Option<String> {
        if self.pending.is_empty() { return None; }
        Some(self.take_pending())
    }
    fn take_pending(&mut self) -> String {
        self.first_segment_at = None;
        self.flush_at = None;
        std::mem::take(&mut self.pending)
    }
    pub fn reset(&mut self) {
        self.pending.clear();
        self.first_segment_at = None;
        self.flush_at = None;
    }
}
impl Default for TurnHoldBuffer {
    fn default() -> Self { Self::new(TurnHoldConfig::default()) }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn short_sentence_merges_following_segment() {
        let start = Instant::now();
        let mut hold = TurnHoldBuffer::default();
        hold.push_segment("سلام،", start);
        assert!(!hold.is_due(start + Duration::from_millis(500)));
        hold.push_segment("خوبی؟", start + Duration::from_millis(400));
        assert_eq!(hold.pending(), "سلام، خوبی؟");
        assert!(!hold.is_due(start + Duration::from_millis(600)));
        assert!(hold.is_due(start + Duration::from_secs(1)));
    }
    #[test]
    fn maximum_hold_is_hard_cap() {
        let start = Instant::now();
        let mut hold = TurnHoldBuffer::new(TurnHoldConfig { max_hold: Duration::from_secs(2) });
        hold.push_segment("و", start);
        hold.push_segment("ادامه", start + Duration::from_secs(1));
        assert_eq!(hold.take_due(start + Duration::from_secs(2)).as_deref(), Some("و ادامه"));
    }
    #[test]
    fn empty_segments_do_not_create_or_extend_a_turn() {
        let now = Instant::now();
        let mut hold = TurnHoldBuffer::default();
        hold.push_segment("  ", now);
        assert!(hold.is_empty());
        assert_eq!(hold.flush(), None);
    }
}
