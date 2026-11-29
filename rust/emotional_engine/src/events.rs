//! Typed inputs crossing from Python classifiers into the deterministic core.
use serde::{Deserialize, Deserializer, Serialize};
use std::collections::BTreeMap;

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum UserSignal {
    Down,
    Stressed,
    Hostile,
    Frustrated,
    Praise,
    Flirt,
    Thanks,
    Excited,
    Joke,
    Apology,
    Goodbye,
    Jealous,
    Bored,
    Achievement,
    Hurt,
    Gaming,
}
impl UserSignal {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Down => "down",
            Self::Stressed => "stressed",
            Self::Hostile => "hostile",
            Self::Frustrated => "frustrated",
            Self::Praise => "praise",
            Self::Flirt => "flirt",
            Self::Thanks => "thanks",
            Self::Excited => "excited",
            Self::Joke => "joke",
            Self::Apology => "apology",
            Self::Goodbye => "goodbye",
            Self::Jealous => "jealous",
            Self::Bored => "bored",
            Self::Achievement => "achievement",
            Self::Hurt => "hurt",
            Self::Gaming => "gaming",
        }
    }
    pub fn parse(value: &str) -> Option<Self> {
        Some(match value {
            "down" => Self::Down,
            "stressed" => Self::Stressed,
            "hostile" => Self::Hostile,
            "frustrated" => Self::Frustrated,
            "praise" => Self::Praise,
            "flirt" => Self::Flirt,
            "thanks" => Self::Thanks,
            "excited" => Self::Excited,
            "joke" => Self::Joke,
            "apology" => Self::Apology,
            "goodbye" => Self::Goodbye,
            "jealous" => Self::Jealous,
            "bored" => Self::Bored,
            "achievement" => Self::Achievement,
            "hurt" => Self::Hurt,
            "gaming" => Self::Gaming,
            _ => return None,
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
    pub fn as_str(self) -> &'static str {
        match self {
            Self::DislikedTeasing => "disliked_teasing",
            Self::LikedTeasing => "liked_teasing",
            Self::LikedSupport => "liked_support",
            Self::DislikedFormality => "disliked_formality",
            Self::LikedCuriosity => "liked_curiosity",
            Self::AccuracyCorrection => "accuracy_correction",
        }
    }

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
        allowed.contains(&self.name.as_str())
            && self.name != "neutral"
            && self.intensity.is_finite()
            && (0.0..=100.0).contains(&self.intensity)
    }
}

/// Numeric runtime effects from one trusted emotion-library event definition.
/// Keys and magnitudes are validated before any character state can be mutated.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct RuntimeEventEffects {
    #[serde(deserialize_with = "deserialize_map_or_empty")]
    pub runtime_emotions: BTreeMap<String, f64>,
    #[serde(deserialize_with = "deserialize_map_or_empty")]
    pub runtime_behaviors: BTreeMap<String, f64>,
}

fn deserialize_map_or_empty<'de, D>(deserializer: D) -> Result<BTreeMap<String, f64>, D::Error>
where
    D: Deserializer<'de>,
{
    Ok(Option::<BTreeMap<String, f64>>::deserialize(deserializer)?.unwrap_or_default())
}

fn validate_effect(name: &str, value: f64) -> Result<(), String> {
    if !value.is_finite() || !(-100.0..=100.0).contains(&value) {
        return Err(format!("runtime event effect '{name}' must be finite and within [-100, 100]"));
    }
    Ok(())
}

impl RuntimeEventEffects {
    pub fn from_json(payload: &str) -> Result<Self, String> {
        let effects: Self = serde_json::from_str(payload)
            .map_err(|error| format!("invalid runtime event effects JSON: {error}"))?;
        effects.validate()?;
        Ok(effects)
    }

    pub fn validate(&self) -> Result<(), String> {
        const EMOTIONS: &[&str] = &[
            "happy", "sad", "angry", "fearful", "disgusted", "surprised", "curious",
            "proud", "arrogant", "smug", "playful", "teasing", "tsundere", "bored",
            "frustrated", "affectionate", "flirty", "shy", "embarrassed", "jealous",
            "laughing", "annoyed", "protective", "excited", "thinking", "calm", "hopeful",
            "disappointed", "lonely", "guilty", "grateful", "nostalgic", "confident",
            "confused", "relieved", "content",
        ];
        const BEHAVIORS: &[&str] = &[
            "playful", "teasing", "tsundere", "sarcastic", "quiet", "affectionate", "clingy",
            "stubborn", "sulking", "cheerful", "reserved", "protective", "focused", "flirty",
            "curious", "gentle", "formal", "energetic",
        ];
        for (name, value) in &self.runtime_emotions {
            if !EMOTIONS.contains(&name.as_str()) {
                return Err(format!("runtime event emotion '{name}' is not allowlisted"));
            }
            validate_effect(name, *value)?;
        }
        for (name, value) in &self.runtime_behaviors {
            if !BEHAVIORS.contains(&name.as_str()) {
                return Err(format!("runtime event behavior '{name}' is not allowlisted"));
            }
            validate_effect(name, *value)?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn all_legacy_signals_round_trip() {
        let names = [
            "down",
            "stressed",
            "hostile",
            "frustrated",
            "praise",
            "flirt",
            "thanks",
            "excited",
            "joke",
            "apology",
            "goodbye",
            "jealous",
            "bored",
            "achievement",
            "hurt",
            "gaming",
        ];
        for name in names {
            assert_eq!(UserSignal::parse(name).unwrap().as_str(), name);
        }
        assert!(UserSignal::parse("guess").is_none());
    }

    #[test]
    fn runtime_event_effects_validate_allowlists_and_bounded_magnitudes() {
        let effects = RuntimeEventEffects::from_json(
            r#"{"runtime_emotions":{"happy":12.0},"runtime_behaviors":null}"#,
        ).unwrap();
        assert_eq!(effects.runtime_emotions["happy"], 12.0);
        assert!(effects.runtime_behaviors.is_empty());
        for invalid in [
            r#"{"runtime_emotions":{"happy":1e999}}"#,
            r#"{"runtime_emotions":{"happy":100.1}}"#,
            r#"{"runtime_emotions":{"unknown_emotion":10.0}}"#,
            r#"{"runtime_behaviors":{"unknown_behavior":10.0}}"#,
        ] {
            assert!(RuntimeEventEffects::from_json(invalid).is_err(), "{invalid}");
        }
    }
}
