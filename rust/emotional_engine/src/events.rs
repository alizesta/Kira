//! Typed inputs crossing from Python classifiers into the deterministic core.
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum UserSignal {
    Down, Stressed, Hostile, Frustrated, Praise, Flirt, Thanks, Excited,
    Joke, Apology, Goodbye, Jealous, Bored, Achievement, Hurt, Gaming,
}
impl UserSignal {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Down => "down", Self::Stressed => "stressed", Self::Hostile => "hostile",
            Self::Frustrated => "frustrated", Self::Praise => "praise", Self::Flirt => "flirt",
            Self::Thanks => "thanks", Self::Excited => "excited", Self::Joke => "joke",
            Self::Apology => "apology", Self::Goodbye => "goodbye", Self::Jealous => "jealous",
            Self::Bored => "bored", Self::Achievement => "achievement", Self::Hurt => "hurt",
            Self::Gaming => "gaming",
        }
    }
    pub fn parse(value: &str) -> Option<Self> {
        Some(match value {
            "down" => Self::Down, "stressed" => Self::Stressed, "hostile" => Self::Hostile,
            "frustrated" => Self::Frustrated, "praise" => Self::Praise, "flirt" => Self::Flirt,
            "thanks" => Self::Thanks, "excited" => Self::Excited, "joke" => Self::Joke,
            "apology" => Self::Apology, "goodbye" => Self::Goodbye, "jealous" => Self::Jealous,
            "bored" => Self::Bored, "achievement" => Self::Achievement, "hurt" => Self::Hurt,
            "gaming" => Self::Gaming, _ => return None,
        })
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FeedbackCategory {
    DislikedTeasing,
    LikedTeasing,
    LikedSupport,
    DislikedFormality,
    LikedCuriosity,
    AccuracyCorrection,
}
impl FeedbackCategory {
    pub fn parse(value: &str) -> Option<Self> {
        Some(match value {
            "disliked_teasing" => Self::DislikedTeasing,
            "liked_teasing" => Self::LikedTeasing,
            "liked_support" => Self::LikedSupport,
            "disliked_formality" => Self::DislikedFormality,
            "liked_curiosity" => Self::LikedCuriosity,
            "accuracy_correction" => Self::AccuracyCorrection,
            _ => return None,
        })
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct ReplyEmotion {
    pub name: String,
    pub intensity: f64,
}
impl ReplyEmotion {
    pub fn validate(&self, allowed: &[&str]) -> bool {
        allowed.contains(&self.name.as_str()) && self.name != "neutral"
            && self.intensity.is_finite() && (0.0..=100.0).contains(&self.intensity)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test] fn all_legacy_signals_round_trip() {
        let names = ["down","stressed","hostile","frustrated","praise","flirt","thanks","excited",
            "joke","apology","goodbye","jealous","bored","achievement","hurt","gaming"];
        for name in names { assert_eq!(UserSignal::parse(name).unwrap().as_str(), name); }
        assert!(UserSignal::parse("guess").is_none());
    }
}
