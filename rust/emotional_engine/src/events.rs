//! Typed inputs crossing from Python classifiers into the deterministic core.
use crate::memory::EmotionalMemory;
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

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EventProvenance {
    Classifier,
    ModelInference,
    CharacterRuntime,
    EmotionLibrary,
    System,
}

fn default_feedback_confidence() -> f64 {
    crate::policy::DEFAULT_CLASSIFIER_CONFIDENCE
}

/// Typed semantic event body. Adapters submit evidence; Rust owns its interpretation.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum EmotionEventPayload {
    UserMessage {
        signals: Vec<UserSignal>,
    },
    ModelSignals {
        signals: Vec<UserSignal>,
        weight: f64,
    },
    MemoryCreated {
        memory: EmotionalMemory,
    },
    MemoryReinforced {
        memory_id: String,
        impact_delta: f64,
    },
    MemoriesPruned,
    Feedback {
        category: FeedbackCategory,
        #[serde(default = "default_feedback_confidence")]
        evidence_confidence: f64,
    },
    Reply {
        emotions: Vec<String>,
        intensity: f64,
    },
    LibraryEvent {
        name: String,
        detail: Option<String>,
        effects: RuntimeEventEffects,
    },
    Absence {
        elapsed_seconds: f64,
    },
    Return,
    Initiative {
        #[serde(rename = "initiative_kind")]
        kind: String,
        intensity: f64,
        #[serde(default)]
        detail: Option<String>,
    },
    Reset,
}

/// Canonical event envelope used at the Rust transition boundary.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EmotionEvent {
    pub event_id: String,
    pub character_id: String,
    pub occurred_at: f64,
    pub confidence: f64,
    pub provenance: EventProvenance,
    pub payload: EmotionEventPayload,
}

/// Normalize model reply metadata at the Rust boundary, preserving the legacy adapter contract.
pub fn normalize_reply_emotions(
    emotions: Vec<String>,
    intensity: f64,
) -> Result<(Vec<String>, f64), String> {
    if !intensity.is_finite() {
        return Err("reply intensity must be finite".into());
    }
    let selected = emotions
        .into_iter()
        .filter(|name| name != "neutral" && is_allowed_reply_emotion(name))
        .take(crate::policy::MAX_REPLY_EMOTIONS)
        .collect();
    Ok((selected, intensity.clamp(0.0, crate::policy::ENERGY_MAX)))
}

fn is_allowed_reply_emotion(name: &str) -> bool {
    matches!(
        name,
        "happy"
            | "sad"
            | "angry"
            | "fearful"
            | "disgusted"
            | "surprised"
            | "curious"
            | "proud"
            | "arrogant"
            | "smug"
            | "playful"
            | "teasing"
            | "tsundere"
            | "bored"
            | "frustrated"
            | "affectionate"
            | "flirty"
            | "shy"
            | "embarrassed"
            | "jealous"
            | "laughing"
            | "annoyed"
            | "protective"
            | "excited"
            | "thinking"
            | "calm"
            | "hopeful"
            | "disappointed"
            | "lonely"
            | "guilty"
            | "grateful"
            | "nostalgic"
            | "confident"
            | "confused"
            | "relieved"
            | "content"
    )
}

impl EmotionEvent {
    pub fn validate(&self) -> Result<(), String> {
        if self.event_id.trim().is_empty()
            || self.event_id.chars().count() > crate::policy::MAX_EVENT_ID_CHARS
        {
            return Err("event_id must contain 1..=128 non-whitespace characters".into());
        }
        if self.character_id.is_empty()
            || self.character_id.len() > crate::policy::MAX_CHARACTER_ID_CHARS
            || !self
                .character_id
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || byte == b'_' || byte == b'-')
        {
            return Err("character_id must be a canonical ASCII ID of 1..=80 characters".into());
        }
        if !self.occurred_at.is_finite()
            || self.occurred_at < 0.0
            || self.occurred_at >= i64::MAX as f64
        {
            return Err(
                "event timestamp must be finite, non-negative and within the supported clock range"
                    .into(),
            );
        }
        if !self.confidence.is_finite() || !(0.0..=1.0).contains(&self.confidence) {
            return Err("event confidence must be finite and within [0, 1]".into());
        }
        let expected = match &self.payload {
            EmotionEventPayload::UserMessage { .. } => EventProvenance::Classifier,
            EmotionEventPayload::ModelSignals { .. } => EventProvenance::ModelInference,
            EmotionEventPayload::Feedback { .. } => EventProvenance::Classifier,
            EmotionEventPayload::MemoryCreated { .. }
            | EmotionEventPayload::MemoryReinforced { .. }
            | EmotionEventPayload::MemoriesPruned => EventProvenance::System,
            EmotionEventPayload::Reply { .. } => EventProvenance::CharacterRuntime,
            EmotionEventPayload::LibraryEvent { .. } => EventProvenance::EmotionLibrary,
            EmotionEventPayload::Absence { .. }
            | EmotionEventPayload::Return
            | EmotionEventPayload::Initiative { .. }
            | EmotionEventPayload::Reset => EventProvenance::System,
        };
        let provenance_matches = match (&self.payload, self.provenance) {
            (
                EmotionEventPayload::LibraryEvent { .. },
                EventProvenance::EmotionLibrary | EventProvenance::System,
            ) => true,
            _ => self.provenance == expected,
        };
        if !provenance_matches {
            return Err("event provenance does not match its payload kind".into());
        }
        match &self.payload {
            EmotionEventPayload::UserMessage { signals }
                if signals.len() > crate::policy::MAX_EVENT_SIGNALS =>
            {
                Err("user message may contain at most 16 typed signals".into())
            }
            EmotionEventPayload::ModelSignals { signals, weight }
                if signals.len() > crate::policy::MAX_EVENT_SIGNALS
                    || !weight.is_finite()
                    || !(0.0..=1.0).contains(weight) =>
            {
                Err("model signals must be <=16 and weight must be within [0, 1]".into())
            }
            EmotionEventPayload::MemoryCreated { memory } => {
                if memory.character_id.as_str() != self.character_id
                    || !memory.validate()
                    || memory.created_at as f64 > self.occurred_at
                    || memory.reinforced_at as f64 > self.occurred_at
                {
                    return Err("memory event scope, record or timestamp is invalid".into());
                }
                Ok(())
            }
            EmotionEventPayload::MemoryReinforced {
                memory_id,
                impact_delta,
            } if memory_id.trim().is_empty()
                || memory_id.chars().count() > crate::policy::MAX_MEMORY_ID_CHARS
                || !impact_delta.is_finite()
                || !(0.0..=crate::policy::MAX_RUNTIME_EVENT_EFFECT).contains(impact_delta) =>
            {
                Err("memory reinforcement payload is invalid or exceeds the 100-point bound".into())
            }
            EmotionEventPayload::Feedback {
                evidence_confidence,
                ..
            } if !evidence_confidence.is_finite() || !(0.0..=1.0).contains(evidence_confidence) => {
                Err("feedback evidence confidence must be finite and within [0, 1]".into())
            }
            EmotionEventPayload::Reply {
                emotions,
                intensity,
            } if emotions.len() > crate::policy::MAX_REPLY_EMOTIONS
                || !intensity.is_finite()
                || !(0.0..=crate::policy::MAX_RUNTIME_EVENT_EFFECT).contains(intensity)
                || emotions.iter().any(|name| !is_allowed_reply_emotion(name)) =>
            {
                Err("reply emotions or intensity are outside the supported bounds".into())
            }
            EmotionEventPayload::LibraryEvent {
                name,
                detail,
                effects,
            } => {
                if name.trim().is_empty()
                    || name.chars().count() > crate::policy::MAX_LIBRARY_EVENT_NAME_CHARS
                {
                    return Err("library event name must contain 1..=80 characters".into());
                }
                if detail.as_ref().is_some_and(|value| {
                    value.chars().count() > crate::policy::MAX_LIBRARY_EVENT_DETAIL_CHARS
                }) {
                    return Err("library event detail must not exceed 180 characters".into());
                }
                effects.validate()
            }
            EmotionEventPayload::Absence { elapsed_seconds }
                if !elapsed_seconds.is_finite() || *elapsed_seconds < 0.0 =>
            {
                Err("absence duration must be finite and non-negative".into())
            }
            EmotionEventPayload::Initiative {
                kind,
                intensity,
                detail,
            } if !matches!(
                kind.as_str(),
                "check_in"
                    | "comfort"
                    | "celebrate"
                    | "playful_prompt"
                    | "curiosity_prompt"
                    | "protect"
            ) || !intensity.is_finite()
                || !(0.0..=crate::policy::ENERGY_MAX).contains(intensity)
                || detail.as_ref().is_some_and(|value| {
                    value.chars().count() > crate::policy::MAX_INITIATIVE_DETAIL_CHARS
                }) =>
            {
                Err("initiative kind or intensity is invalid".into())
            }
            _ => Ok(()),
        }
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
            && (0.0..=crate::policy::MAX_RUNTIME_EVENT_EFFECT).contains(&self.intensity)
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
    if !value.is_finite()
        || !(-crate::policy::MAX_RUNTIME_EVENT_EFFECT..=crate::policy::MAX_RUNTIME_EVENT_EFFECT)
            .contains(&value)
    {
        return Err(format!(
            "runtime event effect '{name}' must be finite and within [-100, 100]"
        ));
    }
    Ok(())
}

const RUNTIME_EMOTIONS: &[&str] = &[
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
const RUNTIME_BEHAVIORS: &[&str] = &[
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

impl RuntimeEventEffects {
    pub fn from_json(payload: &str) -> Result<Self, String> {
        let raw: serde_json::Value = serde_json::from_str(payload)
            .map_err(|error| format!("invalid runtime event effects JSON: {error}"))?;
        let object = raw
            .as_object()
            .ok_or_else(|| "runtime event effects must be a JSON object".to_string())?;
        let parse_map = |field: &str, allowed: &[&str]| -> Result<BTreeMap<String, f64>, String> {
            let Some(value) = object.get(field) else {
                return Ok(BTreeMap::new());
            };
            if value.is_null() {
                return Ok(BTreeMap::new());
            }
            let values = value
                .as_object()
                .ok_or_else(|| format!("{field} must be a mapping"))?;
            let mut parsed = BTreeMap::new();
            for (name, amount) in values {
                if !allowed.contains(&name.as_str()) {
                    continue;
                }
                let number = amount
                    .as_f64()
                    .ok_or_else(|| format!("{field}.{name} must be numeric"))?;
                validate_effect(name, number)?;
                parsed.insert(name.clone(), number);
            }
            Ok(parsed)
        };
        let effects = Self {
            runtime_emotions: parse_map("runtime_emotions", RUNTIME_EMOTIONS)?,
            runtime_behaviors: parse_map("runtime_behaviors", RUNTIME_BEHAVIORS)?,
        };
        effects.validate()?;
        Ok(effects)
    }

    pub fn validate(&self) -> Result<(), String> {
        for (name, value) in &self.runtime_emotions {
            if !RUNTIME_EMOTIONS.contains(&name.as_str()) {
                return Err(format!("runtime event emotion '{name}' is not allowlisted"));
            }
            validate_effect(name, *value)?;
        }
        for (name, value) in &self.runtime_behaviors {
            if !RUNTIME_BEHAVIORS.contains(&name.as_str()) {
                return Err(format!(
                    "runtime event behavior '{name}' is not allowlisted"
                ));
            }
            validate_effect(name, *value)?;
        }
        Ok(())
    }
}

/// Result distinguishes a successful transition from an idempotent redelivery.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum EventApplyOutcome {
    Applied,
    Duplicate,
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn reply_metadata_normalization_filters_and_bounds_in_rust() {
        let (emotions, intensity) = normalize_reply_emotions(
            vec![
                "neutral".into(),
                "unsupported".into(),
                "happy".into(),
                "sad".into(),
                "angry".into(),
                "excited".into(),
            ],
            120.0,
        )
        .unwrap();
        assert_eq!(emotions, vec!["happy", "sad", "angry"]);
        assert_eq!(intensity, 100.0);
        assert!(normalize_reply_emotions(vec!["happy".into()], f64::NAN).is_err());
    }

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
    fn typed_feedback_event_requires_classifier_provenance_and_round_trips() {
        let event = EmotionEvent {
            event_id: "feedback-1".into(),
            character_id: "kira".into(),
            occurred_at: 42.0,
            confidence: 1.0,
            provenance: EventProvenance::Classifier,
            payload: EmotionEventPayload::Feedback {
                category: FeedbackCategory::LikedSupport,
                evidence_confidence: 1.0,
            },
        };
        assert!(event.validate().is_ok());
        let encoded = serde_json::to_string(&event).unwrap();
        let decoded: EmotionEvent = serde_json::from_str(&encoded).unwrap();
        assert_eq!(decoded, event);

        let mut invalid = event;
        invalid.provenance = EventProvenance::System;
        assert!(invalid.validate().is_err());
    }

    #[test]
    fn memory_reinforcement_event_is_system_scoped_and_bounded() {
        let mut event = EmotionEvent {
            event_id: "memory-reinforce-1".into(),
            character_id: "kira".into(),
            occurred_at: 42.0,
            confidence: 1.0,
            provenance: EventProvenance::System,
            payload: EmotionEventPayload::MemoryReinforced {
                memory_id: "memory-1".into(),
                impact_delta: 4.0,
            },
        };
        assert!(event.validate().is_ok());
        if let EmotionEventPayload::MemoryReinforced { impact_delta, .. } = &mut event.payload {
            *impact_delta = 100.1;
        }
        assert!(event.validate().is_err());
        event.provenance = EventProvenance::Classifier;
        assert!(event.validate().is_err());
    }

    #[test]
    fn runtime_event_effects_validate_allowlists_and_bounded_magnitudes() {
        let effects = RuntimeEventEffects::from_json(
            r#"{"runtime_emotions":{"happy":12.0},"runtime_behaviors":null}"#,
        )
        .unwrap();
        assert_eq!(effects.runtime_emotions["happy"], 12.0);
        assert!(effects.runtime_behaviors.is_empty());
        let ignored = RuntimeEventEffects::from_json(
            r#"{"runtime_emotions":{"unknown_emotion":"ignored"},"runtime_behaviors":{"unknown_behavior":99}}"#,
        ).unwrap();
        assert!(ignored.runtime_emotions.is_empty());
        assert!(ignored.runtime_behaviors.is_empty());
        for invalid in [
            r#"{"runtime_emotions":{"happy":1e999}}"#,
            r#"{"runtime_emotions":{"happy":100.1}}"#,
        ] {
            assert!(
                RuntimeEventEffects::from_json(invalid).is_err(),
                "{invalid}"
            );
        }
    }

    #[test]
    fn canonical_event_envelope_checks_provenance_confidence_and_payload_bounds() {
        let base = EmotionEvent {
            event_id: "evt-1".into(),
            character_id: "kira".into(),
            occurred_at: 10.0,
            confidence: 0.8,
            provenance: EventProvenance::ModelInference,
            payload: EmotionEventPayload::ModelSignals {
                signals: vec![UserSignal::Praise],
                weight: 0.6,
            },
        };
        assert!(base.validate().is_ok());
        let mut invalid = base.clone();
        invalid.confidence = 1.01;
        assert!(invalid.validate().is_err());
        let mut invalid = base.clone();
        invalid.provenance = EventProvenance::Classifier;
        assert!(invalid.validate().is_err());
        let mut invalid = base;
        invalid.event_id = " ".into();
        assert!(invalid.validate().is_err());
    }
}
