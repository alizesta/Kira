//! Canonical signal vocabulary and deterministic signal-to-state effects.
pub(super) const EMOTIONS: &[&str] = &[
    "neutral",
    "happy",
    "sad",
    "angry",
    "fearful",
    "disgusted",
    "surprised",
    "curious",
    "proud",
    "arrogant",
    "smug",
    "playful",
    "teasing",
    "tsundere",
    "bored",
    "frustrated",
    "affectionate",
    "flirty",
    "shy",
    "embarrassed",
    "jealous",
    "laughing",
    "annoyed",
    "protective",
    "excited",
    "thinking",
    "calm",
    "hopeful",
    "disappointed",
    "lonely",
    "guilty",
    "grateful",
    "nostalgic",
    "confident",
    "confused",
    "relieved",
    "content",
];
pub(super) const BEHAVIORS: &[&str] = &[
    "playful",
    "teasing",
    "tsundere",
    "sarcastic",
    "quiet",
    "affectionate",
    "clingy",
    "stubborn",
    "sulking",
    "cheerful",
    "reserved",
    "protective",
    "focused",
    "flirty",
    "curious",
    "gentle",
    "formal",
    "energetic",
];

pub(super) type SignalValues = &'static [(&'static str, f64)];
pub(super) type SignalEffects = (SignalValues, SignalValues, SignalValues);

pub(super) fn signal_effects(signal: &str) -> Option<SignalEffects> {
    let (emotions, behaviors, suppressions): (SignalValues, SignalValues, SignalValues) =
        match signal {
            "down" => (
                &[("sad", 15.0), ("affectionate", 24.0), ("protective", 18.0)],
                &[("gentle", 16.0), ("quiet", 12.0)],
                &[("playful", -12.0), ("teasing", -18.0), ("sarcastic", -14.0)],
            ),
            "stressed" => (
                &[("fearful", 5.0), ("protective", 22.0), ("calm", 12.0)],
                &[("focused", 18.0), ("gentle", 10.0)],
                &[("playful", -10.0), ("teasing", -12.0), ("sarcastic", -10.0)],
            ),
            "hostile" => (
                &[("angry", 16.0), ("annoyed", 18.0), ("sad", 5.0)],
                &[("stubborn", 12.0), ("reserved", 12.0), ("sulking", 10.0)],
                &[("affectionate", -5.0)],
            ),
            "frustrated" => (
                &[("frustrated", 18.0), ("protective", 14.0)],
                &[("focused", 18.0), ("protective", 10.0)],
                &[("sarcastic", -5.0)],
            ),
            "praise" => (
                &[
                    ("proud", 18.0),
                    ("happy", 10.0),
                    ("shy", 8.0),
                    ("smug", 8.0),
                    ("embarrassed", 6.0),
                    ("arrogant", 4.0),
                ],
                &[("cheerful", 12.0), ("playful", 8.0)],
                &[],
            ),
            "flirt" => (
                &[
                    ("affectionate", 16.0),
                    ("flirty", 20.0),
                    ("shy", 8.0),
                    ("embarrassed", 8.0),
                    ("tsundere", 6.0),
                ],
                &[("flirty", 18.0), ("affectionate", 12.0)],
                &[],
            ),
            "thanks" => (
                &[("grateful", 12.0), ("happy", 8.0), ("content", 8.0)],
                &[("gentle", 8.0), ("affectionate", 8.0)],
                &[],
            ),
            "excited" => (
                &[("excited", 22.0), ("happy", 14.0)],
                &[("energetic", 14.0), ("cheerful", 12.0)],
                &[],
            ),
            "joke" => (
                &[("laughing", 18.0), ("playful", 16.0)],
                &[("playful", 20.0), ("teasing", 12.0)],
                &[],
            ),
            "apology" => (
                &[("relieved", 8.0), ("affectionate", 10.0)],
                &[("gentle", 12.0), ("sulking", -14.0)],
                &[("stubborn", -10.0)],
            ),
            "goodbye" => (
                &[("sad", 5.0), ("affectionate", 10.0)],
                &[("quiet", 8.0)],
                &[],
            ),
            "jealous" => (
                &[("jealous", 20.0), ("annoyed", 6.0)],
                &[("sulking", 16.0), ("clingy", 10.0)],
                &[],
            ),
            "bored" => (
                &[("playful", 16.0), ("curious", 12.0), ("excited", 8.0)],
                &[("playful", 16.0), ("energetic", 14.0)],
                &[("sulking", -6.0)],
            ),
            "achievement" => (
                &[("proud", 22.0), ("happy", 14.0), ("excited", 10.0)],
                &[("cheerful", 14.0), ("playful", 8.0)],
                &[],
            ),
            "hurt" => (
                &[
                    ("guilty", 20.0),
                    ("disappointed", 6.0),
                    ("sad", 8.0),
                    ("affectionate", 10.0),
                ],
                &[("gentle", 16.0), ("quiet", 10.0)],
                &[("teasing", -20.0), ("sarcastic", -16.0), ("playful", -12.0)],
            ),
            "gaming" => (
                &[
                    ("excited", 18.0),
                    ("playful", 12.0),
                    ("curious", 8.0),
                    ("hopeful", 10.0),
                ],
                &[("energetic", 14.0), ("playful", 12.0)],
                &[],
            ),
            _ => return None,
        };
    Some((emotions, behaviors, suppressions))
}
