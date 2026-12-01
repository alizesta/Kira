//! Canonical signal vocabulary; numeric signal effects live in the versioned policy registry.
pub(super) const EMOTIONS: &[&str] = &[
    "neutral", "happy", "sad", "angry", "fearful", "disgusted", "surprised", "curious",
    "proud", "arrogant", "smug", "playful", "teasing", "tsundere", "bored", "frustrated",
    "affectionate", "flirty", "shy", "embarrassed", "jealous", "laughing", "annoyed",
    "protective", "excited", "thinking", "calm", "hopeful", "disappointed", "lonely",
    "guilty", "grateful", "nostalgic", "confident", "confused", "relieved", "content",
];
pub(super) const BEHAVIORS: &[&str] = &[
    "playful", "teasing", "tsundere", "sarcastic", "quiet", "affectionate", "clingy",
    "stubborn", "sulking", "cheerful", "reserved", "protective", "focused", "flirty",
    "curious", "gentle", "formal", "energetic",
];
pub(super) type SignalValues = crate::policy::SignalValues;
pub(super) type SignalEffects = crate::policy::SignalEffects;

pub(super) fn signal_effects(signal: &str) -> Option<SignalEffects> {
    crate::policy::signal_effects(signal)
}
