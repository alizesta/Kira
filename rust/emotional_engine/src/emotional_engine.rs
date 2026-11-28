//! Deterministic emotional-state core shared by Kira, Ren, and Mika.
//!
//! The engine owns numerical state transitions. Language models may interpret
//! context and suggest expression, but they never directly mutate this state.

use std::collections::BTreeMap;
use pyo3::prelude::*;
use pyo3::types::{PyDict, PyList};
use serde::{Deserialize, Serialize};
use crate::events::{FeedbackCategory, UserSignal};
use crate::relationship::RelationshipDeltas;
use crate::RelationshipState;

const EMOTIONS: &[&str] = &[
    "neutral", "happy", "sad", "angry", "fearful", "disgusted", "surprised",
    "curious", "proud", "arrogant", "smug", "playful", "teasing", "tsundere",
    "bored", "frustrated", "affectionate", "flirty", "shy", "embarrassed",
    "jealous", "laughing", "annoyed", "protective", "excited", "thinking",
    "calm", "hopeful", "disappointed", "lonely", "guilty", "grateful",
    "nostalgic", "confident", "confused", "relieved", "content",
];
const BEHAVIORS: &[&str] = &[
    "playful", "teasing", "tsundere", "sarcastic", "quiet", "affectionate",
    "clingy", "stubborn", "sulking", "cheerful", "reserved", "protective",
    "focused", "flirty", "curious", "gentle", "formal", "energetic",
];

type SignalValues = &'static [(&'static str, f64)];
type SignalEffects = (SignalValues, SignalValues, SignalValues);

fn signal_effects(signal: &str) -> Option<SignalEffects> {
    let (emotions, behaviors, suppressions): (SignalValues, SignalValues, SignalValues) = match signal {
        "down" => (&[("sad", 15.0), ("affectionate", 24.0), ("protective", 18.0)], &[("gentle", 16.0), ("quiet", 12.0)], &[("playful", -12.0), ("teasing", -18.0), ("sarcastic", -14.0)]),
        "stressed" => (&[("fearful", 5.0), ("protective", 22.0), ("calm", 12.0)], &[("focused", 18.0), ("gentle", 10.0)], &[("playful", -10.0), ("teasing", -12.0), ("sarcastic", -10.0)]),
        "hostile" => (&[("angry", 16.0), ("annoyed", 18.0), ("sad", 5.0)], &[("stubborn", 12.0), ("reserved", 12.0), ("sulking", 10.0)], &[("affectionate", -5.0)]),
        "frustrated" => (&[("frustrated", 18.0), ("protective", 14.0)], &[("focused", 18.0), ("protective", 10.0)], &[("sarcastic", -5.0)]),
        "praise" => (&[("proud", 18.0), ("happy", 10.0), ("shy", 8.0), ("smug", 8.0), ("embarrassed", 6.0), ("arrogant", 4.0)], &[("cheerful", 12.0), ("playful", 8.0)], &[]),
        "flirt" => (&[("affectionate", 16.0), ("flirty", 20.0), ("shy", 8.0), ("embarrassed", 8.0), ("tsundere", 6.0)], &[("flirty", 18.0), ("affectionate", 12.0)], &[]),
        "thanks" => (&[("grateful", 12.0), ("happy", 8.0), ("content", 8.0)], &[("gentle", 8.0), ("affectionate", 8.0)], &[]),
        "excited" => (&[("excited", 22.0), ("happy", 14.0)], &[("energetic", 14.0), ("cheerful", 12.0)], &[]),
        "joke" => (&[("laughing", 18.0), ("playful", 16.0)], &[("playful", 20.0), ("teasing", 12.0)], &[]),
        "apology" => (&[("relieved", 8.0), ("affectionate", 10.0)], &[("gentle", 12.0), ("sulking", -14.0)], &[("stubborn", -10.0)]),
        "goodbye" => (&[("sad", 5.0), ("affectionate", 10.0)], &[("quiet", 8.0)], &[]),
        "jealous" => (&[("jealous", 20.0), ("annoyed", 6.0)], &[("sulking", 16.0), ("clingy", 10.0)], &[]),
        "bored" => (&[("playful", 16.0), ("curious", 12.0), ("excited", 8.0)], &[("playful", 16.0), ("energetic", 14.0)], &[("sulking", -6.0)]),
        "achievement" => (&[("proud", 22.0), ("happy", 14.0), ("excited", 10.0)], &[("cheerful", 14.0), ("playful", 8.0)], &[]),
        "hurt" => (&[("guilty", 20.0), ("disappointed", 6.0), ("sad", 8.0), ("affectionate", 10.0)], &[("gentle", 16.0), ("quiet", 10.0)], &[("teasing", -20.0), ("sarcastic", -16.0), ("playful", -12.0)]),
        "gaming" => (&[("excited", 18.0), ("playful", 12.0), ("curious", 8.0), ("hopeful", 10.0)], &[("energetic", 14.0), ("playful", 12.0)], &[]),
        _ => return None,
    };
    Some((emotions, behaviors, suppressions))
}

#[derive(Clone, Debug, Serialize, Deserialize)]
struct RecentEvent {
    name: String,
    at: f64,
    detail: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
struct EmotionalState {
    schema: u32,
    updated_at: f64,
    emotions: BTreeMap<String, f64>,
    behaviors: BTreeMap<String, f64>,
    energy: f64,
    relationship: RelationshipState,
    last_signal: String,
    #[serde(default)]
    last_interaction: f64,
    #[serde(default)]
    last_user_signals: Vec<String>,
    #[serde(default)]
    recent_events: Vec<RecentEvent>,
}

impl Default for EmotionalState {
    fn default() -> Self {
        Self {
            schema: 1,
            updated_at: 0.0,
            emotions: BTreeMap::new(),
            behaviors: BTreeMap::from([
                ("playful".to_string(), 15.0),
                ("affectionate".to_string(), 14.0),
                ("teasing".to_string(), 8.0),
                ("sarcastic".to_string(), 6.0),
            ]),
            energy: 76.0,
            relationship: RelationshipState::default(),
            last_signal: String::new(),
            last_interaction: 0.0,
            last_user_signals: Vec::new(),
            recent_events: Vec::new(),
        }
    }
}

fn clamp(value: f64) -> f64 {
    if value.is_finite() { value.clamp(0.0, 100.0) } else { 0.0 }
}

fn decay(values: &mut BTreeMap<String, f64>, elapsed: f64, half_life: f64, baseline: &[(&str, f64)]) {
    let factor = 0.5_f64.powf(elapsed.max(0.0) / half_life);
    values.retain(|name, value| {
        let floor = baseline.iter().find(|(key, _)| *key == name.as_str()).map(|(_, floor)| *floor).unwrap_or(0.0);
        *value = ((*value * factor).max(floor) * 1000.0).round() / 1000.0;
        *value >= 0.8
    });
    for (name, floor) in baseline {
        values.entry((*name).to_string()).or_insert(*floor);
    }
}

#[derive(Clone, Copy, Debug)]
struct RuntimeConfig {
    emotion_half_life_s: f64,
    behavior_half_life_s: f64,
    energy_recovery_per_second: f64,
    user_message_energy_cost: f64,
    reply_energy_cost: f64,
    relationship_tension_recovery_per_day: f64,
    relationship_deltas: RelationshipDeltas,
    wait_after_s: f64,
    away_after_s: f64,
    very_long_away_s: f64,
    event_limit: usize,
}

impl Default for RuntimeConfig {
    fn default() -> Self {
        Self {
            emotion_half_life_s: 1_320.0,
            behavior_half_life_s: 3_300.0,
            energy_recovery_per_second: 0.0032,
            user_message_energy_cost: 0.7,
            reply_energy_cost: 0.35,
            relationship_tension_recovery_per_day: 2.0,
            relationship_deltas: RelationshipDeltas::default(),
            wait_after_s: 2_700.0,
            away_after_s: 21_600.0,
            very_long_away_s: 86_400.0,
            event_limit: 80,
        }
    }
}

impl RuntimeConfig {
    fn validate(self) -> PyResult<Self> {
        self.relationship_deltas
            .validate()
            .map_err(|error| pyo3::exceptions::PyValueError::new_err(error))?;
        let positive = [
            ("emotion_half_life_s", self.emotion_half_life_s),
            ("behavior_half_life_s", self.behavior_half_life_s),
        ];
        for (name, value) in positive {
            if !value.is_finite() || value <= 0.0 {
                return Err(pyo3::exceptions::PyValueError::new_err(
                    format!("{name} must be a finite positive number"),
                ));
            }
        }
        let non_negative = [
            ("energy_recovery_per_second", self.energy_recovery_per_second),
            ("user_message_energy_cost", self.user_message_energy_cost),
            ("reply_energy_cost", self.reply_energy_cost),
            ("relationship_tension_recovery_per_day", self.relationship_tension_recovery_per_day),
        ];
        for (name, value) in non_negative {
            if !value.is_finite() || value < 0.0 {
                return Err(pyo3::exceptions::PyValueError::new_err(
                    format!("{name} must be a finite non-negative number"),
                ));
            }
        }
        let absence_thresholds = [
            ("wait_after_s", self.wait_after_s),
            ("away_after_s", self.away_after_s),
            ("very_long_away_s", self.very_long_away_s),
        ];
        for (name, value) in absence_thresholds {
            if !value.is_finite() || value < 0.0 {
                return Err(pyo3::exceptions::PyValueError::new_err(
                    format!("{name} must be a finite non-negative number"),
                ));
            }
        }
        if self.wait_after_s > self.away_after_s
            || self.away_after_s > self.very_long_away_s
        {
            return Err(pyo3::exceptions::PyValueError::new_err(
                "absence thresholds must satisfy wait_after_s <= away_after_s <= very_long_away_s",
            ));
        }
        Ok(Self {
            event_limit: self.event_limit.clamp(1, 80),
            ..self
        })
    }
}

#[pyclass]
pub struct EmotionalEngine {
    state: EmotionalState,
    config: RuntimeConfig,
}

#[pymethods]
impl EmotionalEngine {
    #[new]
    #[pyo3(signature = (now=0.0))]
    pub fn new(now: f64) -> Self {
        let mut state = EmotionalState::default();
        if now.is_finite() && now > 0.0 { state.updated_at = now; }
        Self {
            state,
            config: RuntimeConfig::default(),
        }
    }

    /// Construct an engine with the same tunable policy keys used by Python EmotionalRuntime.
    #[staticmethod]
    #[pyo3(signature = (now=0.0, emotion_half_life_s=1320.0, behavior_half_life_s=3300.0, energy_recovery_per_second=0.0032, user_message_energy_cost=0.7, reply_energy_cost=0.35, relationship_tension_recovery_per_day=2.0, wait_after_s=2700.0, away_after_s=21600.0, very_long_away_s=86400.0, event_limit=80, relationship_deltas_json="{}"))]
    pub fn with_config(
        now: f64,
        emotion_half_life_s: f64,
        behavior_half_life_s: f64,
        energy_recovery_per_second: f64,
        user_message_energy_cost: f64,
        reply_energy_cost: f64,
        relationship_tension_recovery_per_day: f64,
        wait_after_s: f64,
        away_after_s: f64,
        very_long_away_s: f64,
        event_limit: usize,
        relationship_deltas_json: &str,
    ) -> PyResult<Self> {
        if !now.is_finite() || now < 0.0 {
            return Err(pyo3::exceptions::PyValueError::new_err(
                "now must be a finite non-negative timestamp",
            ));
        }
        let relationship_deltas = RelationshipDeltas::from_json(relationship_deltas_json)
            .map_err(|error| pyo3::exceptions::PyValueError::new_err(error))?;
        let mut state = EmotionalState::default();
        state.updated_at = now;
        Self::from_state_and_config(
            state,
            RuntimeConfig {
                emotion_half_life_s,
                behavior_half_life_s,
                energy_recovery_per_second,
                user_message_energy_cost,
                reply_energy_cost,
                relationship_tension_recovery_per_day,
                relationship_deltas,
                wait_after_s,
                away_after_s,
                very_long_away_s,
                event_limit,
            },
        )
    }

    /// Advance decay and energy recovery using a caller-supplied Unix timestamp.
    pub fn advance(&mut self, now: f64) -> PyResult<()> {
        if !now.is_finite() || now < 0.0 {
            return Err(pyo3::exceptions::PyValueError::new_err("now must be a finite non-negative timestamp"));
        }
        if self.state.updated_at <= 0.0 {
            self.state.updated_at = now;
            return Ok(());
        }
        let elapsed = (now - self.state.updated_at).max(0.0);
        decay(&mut self.state.emotions, elapsed, self.config.emotion_half_life_s, &[]);
        decay(&mut self.state.behaviors, elapsed, self.config.behavior_half_life_s, &[
            ("playful", 15.0), ("affectionate", 14.0), ("teasing", 8.0), ("sarcastic", 6.0),
        ]);
        self.state.energy = clamp(self.state.energy + elapsed * self.config.energy_recovery_per_second);
        self.state.relationship.advance_with_recovery(
            elapsed,
            self.config.relationship_tension_recovery_per_day,
        );
        self.state.updated_at = self.state.updated_at.max(now);
        Ok(())
    }

    /// Apply a single classified signal using the message-level compatibility path.
    pub fn observe_signal(&mut self, signal: &str, now: f64) -> PyResult<()> {
        self.observe_user_message(vec![signal.to_string()], now)
    }

    /// Apply all classified signals for one user message.
    ///
    /// Time progression, energy cost and relationship message counting happen once
    /// per message, not once per signal. Inputs are fully validated before mutation.
    pub fn observe_user_message(&mut self, signals: Vec<String>, now: f64) -> PyResult<()> {
        let mut seen = std::collections::HashSet::new();
        let signals: Vec<String> = signals
            .into_iter()
            .filter(|signal| seen.insert(signal.clone()))
            .collect();

        let parsed: Option<Vec<UserSignal>> =
            signals.iter().map(|signal| UserSignal::parse(signal)).collect();
        let parsed = parsed.ok_or_else(|| {
            pyo3::exceptions::PyValueError::new_err("unsupported user signal")
        })?;
        let effects: Option<Vec<SignalEffects>> =
            signals.iter().map(|signal| signal_effects(signal)).collect();
        let effects = effects.ok_or_else(|| {
            pyo3::exceptions::PyValueError::new_err("unsupported user signal")
        })?;

        self.advance(now)?;
        self.state.energy = clamp(self.state.energy - self.config.user_message_energy_cost);
        for (signal, (emotions, behaviors, suppressions)) in signals.iter().zip(effects) {
            for (name, amount) in emotions {
                self.bump_emotion(name, amount);
            }
            for (name, amount) in behaviors {
                self.bump_behavior(name, amount);
            }
            for (name, amount) in suppressions {
                self.adjust_behavior(name, amount);
            }
            self.state.last_signal = signal.clone();
        }
        let gap = if self.state.last_interaction > 0.0 {
            (now - self.state.last_interaction).max(0.0)
        } else {
            0.0
        };
        if gap >= self.config.away_after_s {
            self.bump_emotion("affectionate", 12.0);
            self.bump_emotion("lonely", 5.0);
            self.bump_behavior("clingy", 5.0);
            if gap >= self.config.very_long_away_s {
                self.bump_emotion("nostalgic", 10.0);
            }
            self.record_event(
                "reunion_after_absence",
                now,
                format!("{:.1}", gap / 3_600.0),
            );
        } else if gap >= self.config.wait_after_s {
            self.bump_emotion("bored", 6.0);
        }

        self.state.last_interaction = now;
        self.state.last_user_signals = signals.clone();
        self.record_event("user_message", now, signals.join(","));
        self.state.relationship.on_user_signals(&parsed, true, &self.config.relationship_deltas);
        if signals.is_empty() {
            self.state.last_signal.clear();
        }
        Ok(())
    }


    /// Apply additional user signals inferred by the language model.
    ///
    /// Signals already classified for the current user message are ignored. This
    /// path deliberately does not charge message energy or count another message.
    #[pyo3(signature = (signals, now, weight=0.6))]
    pub fn on_model_signals(
        &mut self,
        signals: Vec<String>,
        now: f64,
        weight: f64,
    ) -> PyResult<()> {
        self.advance(now)?;

        let already_seen: std::collections::HashSet<String> =
            self.state.last_user_signals.iter().cloned().collect();
        let mut submitted = std::collections::HashSet::new();
        let mut new_signals = Vec::new();
        let mut parsed_signals = Vec::new();

        for signal in signals {
            if !submitted.insert(signal.clone()) || already_seen.contains(&signal) {
                continue;
            }
            let Some(parsed) = UserSignal::parse(&signal) else {
                continue;
            };
            let Some((emotions, behaviors, suppressions)) = signal_effects(&signal) else {
                continue;
            };

            for (name, amount) in emotions {
                self.bump_emotion(name, amount * weight);
            }
            for (name, amount) in behaviors {
                self.bump_behavior(name, amount * weight);
            }
            for (name, amount) in suppressions {
                self.adjust_behavior(name, amount * weight);
            }
            new_signals.push(signal);
            parsed_signals.push(parsed);
        }

        if new_signals.is_empty() {
            return Ok(());
        }

        self.state.last_user_signals.extend(new_signals.iter().cloned());
        self.record_event("model_user_signal", now, new_signals.join(","));
        self.state.relationship.on_user_signals(&parsed_signals, false, &self.config.relationship_deltas);
        Ok(())
    }

    /// Advance relationship tension; trust and closeness intentionally do not decay.
    pub fn advance_relationship(&mut self, elapsed_seconds: f64) {
        self.state.relationship.advance_with_recovery(elapsed_seconds, self.config.relationship_tension_recovery_per_day);
    }

    /// Apply already-classified relationship signals. Unknown values are rejected.
    pub fn observe_relationship_signals(&mut self, signals: Vec<String>, count_message: bool) -> PyResult<()> {
        let parsed: Option<Vec<UserSignal>> = signals.iter().map(|value| UserSignal::parse(value)).collect();
        let parsed = parsed.ok_or_else(|| pyo3::exceptions::PyValueError::new_err("unsupported relationship signal"))?;
        self.state.relationship.on_user_signals(&parsed, count_message, &self.config.relationship_deltas);
        Ok(())
    }

    pub fn observe_relationship_reply(&mut self, emotions: Vec<String>) {
        self.state.relationship.on_reply(&emotions, &self.config.relationship_deltas);
    }

    pub fn observe_relationship_feedback(&mut self, category: &str) -> PyResult<()> {
        let parsed = FeedbackCategory::parse(category)
            .ok_or_else(|| pyo3::exceptions::PyValueError::new_err("unsupported feedback category"))?;
        let effects: &[(&str, f64)] = match parsed {
            FeedbackCategory::DislikedTeasing => &[("guilty", 12.0), ("disappointed", 6.0)],
            FeedbackCategory::LikedTeasing => &[("smug", 14.0), ("teasing", 10.0)],
            FeedbackCategory::LikedSupport => &[("content", 14.0), ("affectionate", 6.0)],
            FeedbackCategory::DislikedFormality => &[("playful", 8.0), ("embarrassed", 6.0)],
            FeedbackCategory::LikedCuriosity => &[("curious", 12.0), ("hopeful", 6.0)],
            FeedbackCategory::AccuracyCorrection => &[("embarrassed", 14.0), ("guilty", 8.0)],
        };
        for (emotion, amount) in effects {
            self.bump_emotion(emotion, *amount);
        }
        self.state.relationship.on_feedback(parsed, &self.config.relationship_deltas);
        Ok(())
    }

    /// Carry forward emotions selected for the character's last reply.
    #[pyo3(signature = (emotions, intensity=35.0, now=0.0))]
    pub fn observe_reply(&mut self, emotions: Vec<String>, intensity: f64, now: f64) -> PyResult<()> {
        self.advance(now)?;
        let level = clamp(intensity);
        let weights = [0.88, 0.58, 0.40];
        let valid: Vec<&String> = emotions.iter()
            .filter(|emotion| EMOTIONS.contains(&emotion.as_str()) && emotion.as_str() != "neutral")
            .take(3)
            .collect();
        for (index, emotion) in valid.into_iter().enumerate() {
            let value = clamp(level * weights[index]);
            let current = self.state.emotions.entry(emotion.clone()).or_insert(0.0);
            *current = current.max(value);
            let behaviors: &[(&str, f64)] = match emotion.as_str() {
                "happy" => &[("cheerful", 8.0)],
                "sad" => &[("quiet", 8.0), ("gentle", 10.0)],
                "angry" => &[("stubborn", 6.0)],
                "fearful" => &[("reserved", 8.0), ("quiet", 6.0)],
                "disgusted" => &[("reserved", 5.0)],
                "proud" => &[("playful", 6.0)],
                "smug" => &[("teasing", 9.0)],
                "playful" => &[("playful", 10.0)],
                "teasing" => &[("teasing", 10.0)],
                "tsundere" => &[("tsundere", 10.0), ("stubborn", 5.0)],
                "affectionate" => &[("affectionate", 10.0), ("gentle", 6.0)],
                "flirty" => &[("flirty", 10.0)],
                "shy" | "embarrassed" => &[("reserved", 6.0)],
                "jealous" => &[("sulking", 8.0)],
                "laughing" => &[("playful", 10.0)],
                "protective" => &[("protective", 10.0)],
                "excited" => &[("energetic", 10.0), ("cheerful", 8.0)],
                "thinking" => &[("focused", 8.0)],
                "calm" => &[("gentle", 6.0)],
                _ => &[],
            };
            for (name, amount) in behaviors {
                self.bump_behavior(name, amount * (level / 60.0));
            }
        }
        self.state.energy = clamp(self.state.energy - self.config.reply_energy_cost);
        Ok(())
    }

    fn snapshot(&mut self, py: Python<'_>, now: f64) -> PyResult<Py<PyDict>> {
        self.advance(now)?;
        let emotions = PyDict::new(py);
        for (key, value) in &self.state.emotions { emotions.set_item(key, value)?; }
        let behaviors = PyDict::new(py);
        for (key, value) in &self.state.behaviors { behaviors.set_item(key, value)?; }
        let relationship = PyDict::new(py);
        relationship.set_item("trust", self.state.relationship.trust)?;
        relationship.set_item("closeness", self.state.relationship.closeness)?;
        relationship.set_item("familiarity", self.state.relationship.familiarity)?;
        relationship.set_item("comfort", self.state.relationship.comfort)?;
        relationship.set_item("tension", self.state.relationship.tension)?;
        let result = PyDict::new(py);
        result.set_item("schema", self.state.schema)?;
        result.set_item("updated_at", self.state.updated_at)?;
        result.set_item("emotions", emotions)?;
        result.set_item("behaviors", behaviors)?;
        result.set_item("energy", self.state.energy)?;
        result.set_item("relationship", relationship)?;
        result.set_item("last_signal", &self.state.last_signal)?;
        result.set_item("last_interaction", self.state.last_interaction)?;
        result.set_item("user_states", &self.state.last_user_signals)?;
        let recent_events = PyList::empty(py);
        let event_start = self.state.recent_events.len().saturating_sub(12);
        for event in self.state.recent_events.iter().skip(event_start) {
            let item = PyDict::new(py);
            item.set_item("name", &event.name)?;
            item.set_item("at", event.at)?;
            item.set_item("detail", &event.detail)?;
            recent_events.append(item)?;
        }
        result.set_item("recent_events", recent_events)?;
        Ok(result.into())
    }

    pub fn to_json(&self) -> PyResult<String> {
        serde_json::to_string(&self.state)
            .map_err(|error| pyo3::exceptions::PyValueError::new_err(error.to_string()))
    }

    #[staticmethod]
    fn from_json(payload: &str) -> PyResult<Self> {
        let state = Self::decode_state(payload)?;
        Self::from_state_and_config(state, RuntimeConfig::default())
    }

    /// Restore persisted state while retaining the caller's current runtime policy.
    #[staticmethod]
    #[pyo3(signature = (payload, emotion_half_life_s=1320.0, behavior_half_life_s=3300.0, energy_recovery_per_second=0.0032, user_message_energy_cost=0.7, reply_energy_cost=0.35, relationship_tension_recovery_per_day=2.0, wait_after_s=2700.0, away_after_s=21600.0, very_long_away_s=86400.0, event_limit=80, relationship_deltas_json="{}"))]
    pub fn from_json_with_config(
        payload: &str,
        emotion_half_life_s: f64,
        behavior_half_life_s: f64,
        energy_recovery_per_second: f64,
        user_message_energy_cost: f64,
        reply_energy_cost: f64,
        relationship_tension_recovery_per_day: f64,
        wait_after_s: f64,
        away_after_s: f64,
        very_long_away_s: f64,
        event_limit: usize,
        relationship_deltas_json: &str,
    ) -> PyResult<Self> {
        let relationship_deltas = RelationshipDeltas::from_json(relationship_deltas_json)
            .map_err(|error| pyo3::exceptions::PyValueError::new_err(error))?;
        let state = Self::decode_state(payload)?;
        Self::from_state_and_config(
            state,
            RuntimeConfig {
                emotion_half_life_s,
                behavior_half_life_s,
                energy_recovery_per_second,
                user_message_energy_cost,
                reply_energy_cost,
                relationship_tension_recovery_per_day,
                relationship_deltas,
                wait_after_s,
                away_after_s,
                very_long_away_s,
                event_limit,
            },
        )
    }
}

impl EmotionalEngine {
    fn record_event(&mut self, name: &str, at: f64, detail: String) {
        let detail: String = detail.chars().take(180).collect();
        self.state.recent_events.push(RecentEvent {
            name: name.chars().take(80).collect(),
            at,
            detail,
        });
        let excess = self.state.recent_events.len().saturating_sub(self.config.event_limit);
        if excess > 0 {
            self.state.recent_events.drain(0..excess);
        }
    }

    fn from_state_and_config(state: EmotionalState, config: RuntimeConfig) -> PyResult<Self> {
        Ok(Self {
            state,
            config: config.validate()?,
        })
    }

    fn decode_state(payload: &str) -> PyResult<EmotionalState> {
        let state: EmotionalState = serde_json::from_str(payload)
            .map_err(|error| pyo3::exceptions::PyValueError::new_err(error.to_string()))?;
        let invalid_emotions = state.emotions.iter().any(|(key, value)| {
            !EMOTIONS.contains(&key.as_str()) || !value.is_finite() || !(0.0..=100.0).contains(value)
        });
        let invalid_behaviors = state.behaviors.iter().any(|(key, value)| {
            !BEHAVIORS.contains(&key.as_str()) || !value.is_finite() || !(0.0..=100.0).contains(value)
        });
        let relationship_values = [
            state.relationship.trust,
            state.relationship.closeness,
            state.relationship.familiarity,
            state.relationship.comfort,
            state.relationship.tension,
        ];
        let invalid_relationship = relationship_values.iter().any(|value| {
            !value.is_finite() || !(0.0..=100.0).contains(value)
        });
        if state.schema != 1
            || !state.updated_at.is_finite()
            || state.updated_at < 0.0
            || !state.energy.is_finite()
            || !(0.0..=100.0).contains(&state.energy)
            || invalid_emotions
            || invalid_behaviors
            || invalid_relationship
        {
            return Err(pyo3::exceptions::PyValueError::new_err("invalid emotional state payload"));
        }
        Ok(state)
    }

    fn bump_emotion(&mut self, name: &str, amount: f64) {
        if !EMOTIONS.contains(&name) { return; }
        let value = self.state.emotions.entry(name.to_string()).or_insert(0.0);
        *value = (clamp(*value + amount) * 1000.0).round() / 1000.0;
    }

    fn bump_behavior(&mut self, name: &str, amount: f64) {
        if !BEHAVIORS.contains(&name) { return; }
        let value = self.state.behaviors.entry(name.to_string()).or_insert(0.0);
        *value = (clamp(*value + amount) * 1000.0).round() / 1000.0;
    }

    /// Apply suppressive/cooling impulses, matching Python's direct clamp path.
    fn adjust_behavior(&mut self, name: &str, amount: f64) {
        if !BEHAVIORS.contains(&name) { return; }
        let value = self.state.behaviors.entry(name.to_string()).or_insert(0.0);
        *value = clamp(*value + amount);
    }
}

#[pymodule]
fn kira_emotional_engine(module: &Bound<'_, PyModule>) -> PyResult<()> {
    module.add_class::<EmotionalEngine>()?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    const CUSTOM_RELATIONSHIP_DELTAS_JSON: &str = r#"{
        "thanks_closeness": 1.5,
        "thanks_comfort": 0.7,
        "apology_tension": -2.0,
        "apology_trust": 0.9,
        "hostile_tension": 3.1,
        "hostile_comfort": -0.4,
        "familiarity_per_message": 0.6,
        "reply_closeness": 0.8,
        "liked_feedback_comfort": 1.1,
        "liked_feedback_trust": 1.2,
        "disliked_teasing_comfort": 2.2,
        "disliked_teasing_trust": 2.3,
        "disliked_teasing_tension": -0.9,
        "accuracy_correction_trust": -1.3
    }"#;

    fn configured_engine_with_relationship_deltas() -> EmotionalEngine {
        EmotionalEngine::with_config(
            1_000.0,
            1_320.0,
            3_300.0,
            0.0032,
            0.7,
            0.35,
            2.0,
            2_700.0,
            21_600.0,
            86_400.0,
            80,
            CUSTOM_RELATIONSHIP_DELTAS_JSON,
        ).unwrap()
    }

    #[test]
    fn python_parity_feedback_updates_emotion_and_relationship() {
        let cases: &[(&str, &[(&str, f64)])] = &[
            ("disliked_teasing", &[("guilty", 12.0), ("disappointed", 6.0)]),
            ("liked_teasing", &[("smug", 14.0), ("teasing", 10.0)]),
            ("liked_support", &[("content", 14.0), ("affectionate", 6.0)]),
            ("disliked_formality", &[("playful", 8.0), ("embarrassed", 6.0)]),
            ("liked_curiosity", &[("curious", 12.0), ("hopeful", 6.0)]),
            ("accuracy_correction", &[("embarrassed", 14.0), ("guilty", 8.0)]),
        ];
        for (category, effects) in cases {
            let mut engine = EmotionalEngine::new(1_000.0);
            engine.observe_relationship_feedback(category).unwrap();
            for (emotion, amount) in *effects {
                assert_eq!(engine.state.emotions.get(*emotion), Some(amount), "{category}:{emotion}");
            }
        }
    }

    #[test]
    fn unknown_feedback_is_rejected_without_state_change() {
        let mut engine = EmotionalEngine::new(1_000.0);
        assert!(engine.observe_relationship_feedback("made_up_feedback").is_err());
        assert!(engine.state.emotions.is_empty());
        assert_eq!(engine.state.relationship.trust, 50.0);
    }

    #[test]
    fn all_sixteen_legacy_signals_match_python_primary_effects_and_energy_cost() {
        let cases = [
            ("down", "sad", 15.0, "gentle", 16.0),
            ("stressed", "fearful", 5.0, "focused", 18.0),
            ("hostile", "angry", 16.0, "stubborn", 12.0),
            ("frustrated", "frustrated", 18.0, "focused", 18.0),
            ("praise", "proud", 18.0, "cheerful", 12.0),
            ("flirt", "flirty", 20.0, "flirty", 18.0),
            ("thanks", "grateful", 12.0, "gentle", 8.0),
            ("excited", "excited", 22.0, "energetic", 14.0),
            ("joke", "laughing", 18.0, "playful", 20.0),
            ("apology", "relieved", 8.0, "gentle", 12.0),
            ("goodbye", "sad", 5.0, "quiet", 8.0),
            ("jealous", "jealous", 20.0, "sulking", 16.0),
            ("bored", "playful", 16.0, "playful", 16.0),
            ("achievement", "proud", 22.0, "cheerful", 14.0),
            ("hurt", "guilty", 20.0, "gentle", 16.0),
            ("gaming", "excited", 18.0, "energetic", 14.0),
        ];
        for (signal, emotion, emotion_value, behavior, behavior_value) in cases {
            let mut engine = EmotionalEngine::new(50_000.0);
            engine.observe_signal(signal, 50_000.0).unwrap();
            assert_eq!(engine.state.emotions.get(emotion), Some(&emotion_value), "{signal}:emotion");
            let baseline = if behavior == "playful" { 15.0 } else { 0.0 };
            assert_eq!(engine.state.behaviors.get(behavior), Some(&(baseline + behavior_value)), "{signal}:behavior");
            assert!((engine.state.energy - 75.3).abs() < 0.0001, "{signal}:energy");
        }
    }

    #[test]
    fn python_parity_signal_effects_cover_extra_emotions_and_suppressions() {
        let cases: &[(&str, &[(&str, f64)], &[(&str, f64)], &[(&str, f64)])] = &[
            ("praise", &[("proud",18.0),("happy",10.0),("shy",8.0),("smug",8.0),("embarrassed",6.0),("arrogant",4.0)], &[("cheerful",12.0),("playful",8.0)], &[]),
            ("flirt", &[("affectionate",16.0),("flirty",20.0),("shy",8.0),("embarrassed",8.0),("tsundere",6.0)], &[("flirty",18.0),("affectionate",12.0)], &[]),
            ("thanks", &[("grateful",12.0),("happy",8.0),("content",8.0)], &[("gentle",8.0),("affectionate",8.0)], &[]),
            ("hurt", &[("guilty",20.0),("disappointed",6.0),("sad",8.0),("affectionate",10.0)], &[("gentle",16.0),("quiet",10.0)], &[("teasing",-20.0),("sarcastic",-16.0),("playful",-12.0)]),
        ];
        for (signal, emotions, behaviors, suppressions) in cases {
            let mut engine = EmotionalEngine::new(10_000.0);
            engine.observe_signal(signal, 10_000.0).unwrap();
            for (name, value) in *emotions {
                assert_eq!(engine.state.emotions.get(*name), Some(value), "{signal}:{name}");
            }
            for (name, value) in *behaviors {
                assert_eq!(engine.state.behaviors.get(*name), Some(value), "{signal}:{name}");
            }
            for (name, value) in *suppressions {
                let expected = (if ["playful","affectionate","teasing","sarcastic"].contains(name) {
                    match *name { "playful" => 15.0, "affectionate" => 14.0, "teasing" => 8.0, "sarcastic" => 6.0, _ => 0.0 }
                } else { 0.0 } + *value).max(0.0);
                assert_eq!(engine.state.behaviors.get(*name), Some(&expected), "{signal}:{name}");
            }
            assert!((engine.state.energy - 75.3).abs() < 0.0001);
        }
    }

    #[test]
    fn python_parity_reply_weights_and_delivery_behaviors() {
        let mut engine = EmotionalEngine::new(5_000.0);
        engine.observe_reply(vec!["happy".into(), "sad".into(), "angry".into()], 50.0, 5_000.0).unwrap();
        assert_eq!(engine.state.emotions["happy"], 44.0);
        assert_eq!(engine.state.emotions["sad"], 29.0);
        assert_eq!(engine.state.emotions["angry"], 20.0);
        assert!((engine.state.behaviors["cheerful"] - 6.6666666667).abs() < 0.001);
        assert!((engine.state.behaviors["quiet"] - (8.0 * 50.0 / 60.0)).abs() < 0.001);
        assert!((engine.state.behaviors["stubborn"] - 6.0 * 50.0 / 60.0).abs() < 0.001);
    }

    #[test]
    fn behavior_decay_never_crosses_personality_baselines() {
        let mut engine = EmotionalEngine::new(1_000.0);
        engine.state.behaviors.insert("playful".into(), 16.0);
        engine.advance(1_000.0 + 10_000_000.0).unwrap();
        assert_eq!(engine.state.behaviors["playful"], 15.0);
        assert_eq!(engine.state.behaviors["affectionate"], 14.0);
        assert_eq!(engine.state.behaviors["teasing"], 8.0);
        assert_eq!(engine.state.behaviors["sarcastic"], 6.0);
    }

    #[test]
    fn signal_updates_emotion_behavior_and_energy() {
        let mut engine = EmotionalEngine::new(1_000.0);
        engine.observe_signal("down", 1_001.0).unwrap();
        assert_eq!(engine.state.emotions.get("sad"), Some(&15.0));
        assert_eq!(engine.state.behaviors.get("gentle"), Some(&16.0));
        assert!(engine.state.energy < 76.0);
    }

    #[test]
    fn decay_is_gradual_and_energy_recovers() {
        let mut engine = EmotionalEngine::new(1_000.0);
        engine.observe_signal("excited", 1_000.0).unwrap();
        engine.advance(1_000.0 + 1_320.0).unwrap();
        assert!((engine.state.emotions["excited"] - 11.0).abs() < 0.001);
        assert!(engine.state.energy > 75.0);
    }

    #[test]
    fn unknown_signals_are_rejected_without_mutation() {
        let mut engine = EmotionalEngine::new(1_000.0);
        assert!(engine.observe_signal("invented", 1_001.0).is_err());
        assert!(engine.state.emotions.is_empty());
        assert_eq!(engine.state.updated_at, 1_000.0);
    }

    #[test]
    fn serialization_round_trip_preserves_state() {
        let mut engine = EmotionalEngine::new(1_000.0);
        engine.observe_signal("praise", 1_001.0).unwrap();
        engine.observe_relationship_signals(vec!["thanks".into()], true).unwrap();
        let encoded = engine.to_json().unwrap();
        let restored = EmotionalEngine::from_json(&encoded).unwrap();
        assert_eq!(restored.state.emotions, engine.state.emotions);
        assert_eq!(restored.state.energy, engine.state.energy);
        assert_eq!(restored.state.relationship.closeness, engine.state.relationship.closeness);
        assert_eq!(restored.state.relationship.familiarity, engine.state.relationship.familiarity);
    }

    #[test]
    fn timestamps_cannot_create_negative_decay() {
        let mut engine = EmotionalEngine::new(2_000.0);
        engine.observe_signal("joke", 1_000.0).unwrap();
        assert_eq!(engine.state.emotions["laughing"], 18.0);
        assert_eq!(engine.state.updated_at, 2_000.0);
    }

    #[test]
    fn configured_relationship_deltas_apply_to_all_relationship_paths() {
        let mut engine = configured_engine_with_relationship_deltas();
        engine.observe_user_message(vec!["thanks".into()], 1_000.0).unwrap();
        engine.observe_relationship_signals(
            vec!["apology".into(), "hostile".into()],
            false,
        ).unwrap();

        assert_eq!(engine.state.relationship.closeness, 29.5);
        assert!((engine.state.relationship.comfort - 45.3).abs() < 0.0001);
        assert_eq!(engine.state.relationship.trust, 50.9);
        assert_eq!(engine.state.relationship.tension, 3.1);
        assert_eq!(engine.state.relationship.familiarity, 12.6);

        engine.observe_relationship_reply(vec!["happy".into()]);
        assert!((engine.state.relationship.closeness - 30.3).abs() < 0.0001);

        engine.observe_relationship_feedback("liked_support").unwrap();
        assert!((engine.state.relationship.comfort - 46.4).abs() < 0.0001);
        assert!((engine.state.relationship.trust - 52.1).abs() < 0.0001);

        engine.observe_relationship_feedback("disliked_teasing").unwrap();
        assert!((engine.state.relationship.comfort - 48.6).abs() < 0.0001);
        assert!((engine.state.relationship.trust - 54.4).abs() < 0.0001);
        assert!((engine.state.relationship.tension - 2.2).abs() < 0.0001);

        engine.observe_relationship_feedback("accuracy_correction").unwrap();
        assert!((engine.state.relationship.trust - 53.1).abs() < 0.0001);
    }

    #[test]
    fn model_inferred_signals_use_configured_relationship_deltas_without_counting_message() {
        let mut engine = configured_engine_with_relationship_deltas();
        engine.on_model_signals(vec!["thanks".into()], 1_000.0, 0.6).unwrap();

        assert_eq!(engine.state.relationship.closeness, 29.5);
        assert!((engine.state.relationship.comfort - 45.7).abs() < 0.0001);
        assert_eq!(engine.state.relationship.familiarity, 12.0);
    }

    #[test]
    fn partial_relationship_delta_json_keeps_python_defaults_and_ignores_unknown_keys() {
        let mut engine = EmotionalEngine::with_config(
            1_000.0, 1_320.0, 3_300.0, 0.0032, 0.7, 0.35, 2.0,
            2_700.0, 21_600.0, 86_400.0, 80,
            r#"{"thanks_closeness":0.5,"unknown_policy_key":99}"#,
        ).unwrap();
        engine.observe_user_message(vec!["thanks".into()], 1_000.0).unwrap();

        assert_eq!(engine.state.relationship.closeness, 28.5);
        assert_eq!(engine.state.relationship.comfort, 45.1);
        assert!((engine.state.relationship.familiarity - 12.025).abs() < 0.0001);
    }

    #[test]
    fn invalid_relationship_delta_json_is_rejected_by_both_constructors() {
        assert!(EmotionalEngine::with_config(
            1_000.0, 1_320.0, 3_300.0, 0.0032, 0.7, 0.35, 2.0,
            2_700.0, 21_600.0, 86_400.0, 80, "{",
        ).is_err());
        assert!(EmotionalEngine::with_config(
            1_000.0, 1_320.0, 3_300.0, 0.0032, 0.7, 0.35, 2.0,
            2_700.0, 21_600.0, 86_400.0, 80, r#"{"thanks_closeness":1e999}"#,
        ).is_err());

        let mut engine = configured_engine_with_relationship_deltas();
        let payload = engine.to_json().unwrap();
        assert!(EmotionalEngine::from_json_with_config(
            &payload, 1_320.0, 3_300.0, 0.0032, 0.7, 0.35, 2.0,
            2_700.0, 21_600.0, 86_400.0, 80, "{",
        ).is_err());
    }

    #[test]
    fn restore_keeps_full_runtime_and_relationship_delta_policy() {
        let mut engine = EmotionalEngine::with_config(
            1_000.0, 60.0, 120.0, 0.01, 2.5, 1.25, 4.0,
            100.0, 200.0, 300.0, 2, CUSTOM_RELATIONSHIP_DELTAS_JSON,
        ).unwrap();
        engine.observe_user_message(vec!["thanks".into()], 1_000.0).unwrap();
        let payload = engine.to_json().unwrap();

        let mut restored = EmotionalEngine::from_json_with_config(
            &payload, 60.0, 120.0, 0.01, 2.5, 1.25, 4.0,
            100.0, 200.0, 300.0, 2, CUSTOM_RELATIONSHIP_DELTAS_JSON,
        ).unwrap();
        restored.observe_relationship_signals(vec!["thanks".into()], false).unwrap();
        assert_eq!(restored.state.relationship.closeness, 31.0);

        restored.observe_relationship_signals(vec!["hostile".into()], false).unwrap();
        assert_eq!(restored.state.relationship.tension, 3.1);

        restored.advance(1_060.0).unwrap();
        assert!((restored.state.relationship.tension - (3.1 - 4.0 * 60.0 / 86_400.0)).abs() < 0.0001);
        assert!((restored.state.energy - 74.1).abs() < 0.0001);
        restored.observe_user_message(Vec::new(), 1_100.0).unwrap();
        assert_eq!(restored.state.emotions["bored"], 6.0);
        restored.observe_user_message(Vec::new(), 1_101.0).unwrap();
        restored.observe_user_message(Vec::new(), 1_102.0).unwrap();
        assert_eq!(restored.state.recent_events.len(), 2);
    }

    #[test]
    fn configured_policy_and_batched_message_match_python_runtime_rules() {
        let mut engine = EmotionalEngine::with_config(
            1_000.0, 60.0, 120.0, 0.01, 2.5, 1.25, 4.0, 2_700.0, 21_600.0, 86_400.0, 80, "{}").unwrap();
        engine.observe_user_message(
            vec!["down".into(), "thanks".into(), "praise".into(), "thanks".into()],
            1_000.0,
        ).unwrap();

        // Duplicate signals are ignored; one energy charge and one message count apply.
        assert!((engine.state.energy - 73.5).abs() < 0.0001);
        assert!((engine.state.relationship.closeness - 28.12).abs() < 0.0001);
        assert!((engine.state.relationship.comfort - 45.1).abs() < 0.0001);
        assert!((engine.state.relationship.familiarity - 12.025).abs() < 0.0001);
        assert_eq!(engine.state.last_signal, "praise");

        engine.observe_reply(vec!["happy".into()], 40.0, 1_000.0).unwrap();
        assert!((engine.state.energy - 72.25).abs() < 0.0001);
        engine.state.relationship.tension = 8.0;
        engine.advance(1_060.0).unwrap();
        assert!((engine.state.emotions["sad"] - 7.5).abs() < 0.001);
        assert!((engine.state.energy - 72.85).abs() < 0.0001);
        assert!((engine.state.relationship.tension - (8.0 - 4.0 * 60.0 / 86_400.0)).abs() < 0.0001);
        let tension_after_elapsed = engine.state.relationship.tension;
        engine.advance(1_060.0).unwrap();
        engine.advance(1_000.0).unwrap();
        assert_eq!(engine.state.relationship.tension, tension_after_elapsed);
    }

    #[test]
    fn invalid_batched_signal_is_rejected_without_partial_mutation() {
        let mut engine = EmotionalEngine::new(1_000.0);
        let before = engine.state.clone();
        assert!(engine.observe_user_message(
            vec!["down".into(), "not_a_real_signal".into()],
            2_000.0,
        ).is_err());
        assert_eq!(engine.state.updated_at, before.updated_at);
        assert_eq!(engine.state.energy, before.energy);
        assert_eq!(engine.state.emotions, before.emotions);
        assert_eq!(engine.state.relationship, before.relationship);
    }

    #[test]
    fn runtime_config_rejects_invalid_values_and_can_be_restored() {
        assert!(EmotionalEngine::with_config(
            1_000.0, 0.0, 3_300.0, 0.0032, 0.7, 0.35, 2.0, 2_700.0, 21_600.0, 86_400.0, 80, "{}").is_err());
        assert!(EmotionalEngine::with_config(
            1_000.0, 1_320.0, 3_300.0, f64::NAN, 0.7, 0.35, 2.0, 2_700.0, 21_600.0, 86_400.0, 80, "{}").is_err());

        let mut engine = EmotionalEngine::with_config(
            1_000.0, 60.0, 120.0, 0.01, 2.5, 1.25, 4.0, 2_700.0, 21_600.0, 86_400.0, 80, "{}").unwrap();
        engine.observe_signal("excited", 1_000.0).unwrap();
        let payload = engine.to_json().unwrap();
        let mut restored = EmotionalEngine::from_json_with_config(
            &payload, 60.0, 120.0, 0.01, 2.5, 1.25, 4.0, 2_700.0, 21_600.0, 86_400.0, 80, "{}").unwrap();
        restored.advance(1_060.0).unwrap();
        assert!((restored.state.emotions["excited"] - 11.0).abs() < 0.001);
        assert!((restored.state.energy - (76.0 - 2.5 + 0.6)).abs() < 0.0001);
    }



    #[test]
    fn model_signals_apply_reduced_effects_without_energy_or_message_count() {
        let mut engine = EmotionalEngine::new(1_000.0);
        engine.on_model_signals(vec!["down".into()], 1_000.0, 0.6).unwrap();

        assert_eq!(engine.state.emotions["sad"], 9.0);
        assert_eq!(engine.state.emotions["affectionate"], 14.4);
        assert_eq!(engine.state.emotions["protective"], 10.8);
        assert_eq!(engine.state.behaviors["gentle"], 9.6);
        assert_eq!(engine.state.behaviors["quiet"], 7.2);
        assert_eq!(engine.state.behaviors["playful"], 7.8);
        assert_eq!(engine.state.behaviors["teasing"], 0.0);
        assert_eq!(engine.state.behaviors["sarcastic"], 0.0);
        assert_eq!(engine.state.energy, 76.0);
        assert_eq!(engine.state.relationship.familiarity, 12.0);
        assert_eq!(engine.state.last_signal, "");
        assert_eq!(engine.state.last_user_signals, vec!["down"]);
        assert_eq!(engine.state.recent_events.len(), 1);
        assert_eq!(engine.state.recent_events[0].name, "model_user_signal");
        assert_eq!(engine.state.recent_events[0].detail, "down");
    }

    #[test]
    fn model_signals_skip_message_signals_and_deduplicate_new_signals() {
        let mut engine = EmotionalEngine::new(1_000.0);
        engine.observe_user_message(vec!["down".into()], 1_000.0).unwrap();
        let energy_after_message = engine.state.energy;
        let familiarity_after_message = engine.state.relationship.familiarity;

        engine.on_model_signals(
            vec!["down".into(), "thanks".into(), "thanks".into(), "unknown".into()],
            1_000.0,
            0.6,
        ).unwrap();

        assert_eq!(engine.state.emotions["sad"], 15.0);
        assert_eq!(engine.state.emotions["grateful"], 7.2);
        assert_eq!(engine.state.emotions["happy"], 4.8);
        assert_eq!(engine.state.emotions["content"], 4.8);
        assert_eq!(engine.state.last_user_signals, vec!["down", "thanks"]);
        assert_eq!(engine.state.energy, energy_after_message);
        assert_eq!(engine.state.relationship.familiarity, familiarity_after_message);
        assert!((engine.state.relationship.closeness - 28.12).abs() < 0.0001);
        assert!((engine.state.relationship.comfort - 45.10).abs() < 0.0001);
        assert_eq!(engine.state.recent_events.last().unwrap().detail, "thanks");
    }

    #[test]
    fn repeated_or_unknown_model_signals_do_not_add_events_or_mutate_state() {
        let mut engine = EmotionalEngine::new(1_000.0);
        engine.on_model_signals(
            vec!["gaming".into(), "not_a_signal".into(), "joke".into(), "gaming".into()],
            1_000.0,
            0.6,
        ).unwrap();
        assert_eq!(engine.state.last_user_signals, vec!["gaming", "joke"]);
        assert_eq!(engine.state.recent_events[0].detail, "gaming,joke");
        let before = engine.state.clone();

        engine.on_model_signals(
            vec!["joke".into(), "gaming".into(), "not_a_signal".into()],
            1_000.0,
            0.6,
        ).unwrap();

        assert_eq!(engine.state.emotions, before.emotions);
        assert_eq!(engine.state.behaviors, before.behaviors);
        assert_eq!(engine.state.relationship, before.relationship);
        assert_eq!(engine.state.energy, before.energy);
        assert_eq!(engine.state.last_user_signals, before.last_user_signals);
        assert_eq!(engine.state.recent_events.len(), before.recent_events.len());
    }

    #[test]
    fn zero_weight_model_signals_keep_relationship_semantics() {
        let mut engine = EmotionalEngine::new(1_000.0);
        engine.on_model_signals(vec!["thanks".into()], 1_000.0, 0.0).unwrap();

        assert_eq!(engine.state.emotions["grateful"], 0.0);
        assert_eq!(engine.state.emotions["happy"], 0.0);
        assert_eq!(engine.state.emotions["content"], 0.0);
        assert_eq!(engine.state.relationship.closeness, 28.12);
        assert_eq!(engine.state.relationship.comfort, 45.1);
        assert_eq!(engine.state.relationship.familiarity, 12.0);
        assert_eq!(engine.state.energy, 76.0);
        assert_eq!(engine.state.recent_events[0].name, "model_user_signal");
    }

    #[test]
    fn invalid_model_signal_timestamp_is_rejected_before_mutation() {
        let mut engine = EmotionalEngine::new(1_000.0);
        let before = engine.state.clone();
        assert!(engine.on_model_signals(vec!["down".into()], -1.0, 0.6).is_err());
        assert_eq!(engine.state.updated_at, before.updated_at);
        assert_eq!(engine.state.energy, before.energy);
        assert_eq!(engine.state.emotions, before.emotions);
        assert_eq!(engine.state.last_user_signals, before.last_user_signals);
    }

    #[test]
    fn first_interaction_does_not_apply_absence_effects() {
        let mut engine = EmotionalEngine::new(1_000.0);
        engine.observe_user_message(Vec::new(), 1_000.0).unwrap();
        assert_eq!(engine.state.last_interaction, 1_000.0);
        assert!(engine.state.emotions.is_empty());
        assert_eq!(engine.state.behaviors.get("clingy").copied().unwrap_or_default(), 0.0);
        assert_eq!(engine.state.recent_events.len(), 1);
        assert_eq!(engine.state.recent_events[0].name, "user_message");
    }

    #[test]
    fn waiting_threshold_applies_bored_effect_without_reunion() {
        let mut engine = EmotionalEngine::new(1_000.0);
        engine.observe_user_message(Vec::new(), 1_000.0).unwrap();
        engine.observe_user_message(Vec::new(), 3_700.0).unwrap();
        assert_eq!(engine.state.emotions["bored"], 6.0);
        assert!(!engine.state.emotions.contains_key("lonely"));
        assert!(!engine.state.recent_events.iter().any(|event| event.name == "reunion_after_absence"));
        assert_eq!(engine.state.recent_events.last().unwrap().name, "user_message");
    }

    #[test]
    fn six_hour_absence_applies_reunion_effects_once() {
        let mut engine = EmotionalEngine::new(1_000.0);
        engine.observe_user_message(Vec::new(), 1_000.0).unwrap();
        engine.observe_user_message(Vec::new(), 1_000.0 + 21_600.0).unwrap();
        assert_eq!(engine.state.emotions["affectionate"], 12.0);
        assert_eq!(engine.state.emotions["lonely"], 5.0);
        assert!(!engine.state.emotions.contains_key("nostalgic"));
        assert_eq!(engine.state.behaviors["clingy"], 5.0);
        let reunion = engine.state.recent_events.iter()
            .find(|event| event.name == "reunion_after_absence").unwrap();
        assert_eq!(reunion.detail, "6.0");
    }

    #[test]
    fn twenty_four_hour_absence_adds_nostalgia() {
        let mut engine = EmotionalEngine::new(1_000.0);
        engine.observe_user_message(Vec::new(), 1_000.0).unwrap();
        engine.observe_user_message(Vec::new(), 1_000.0 + 86_400.0).unwrap();
        assert_eq!(engine.state.emotions["affectionate"], 12.0);
        assert_eq!(engine.state.emotions["lonely"], 5.0);
        assert_eq!(engine.state.emotions["nostalgic"], 10.0);
        assert_eq!(engine.state.behaviors["clingy"], 5.0);
    }

    #[test]
    fn recent_events_obey_configured_capacity_and_restore_defaults() {
        let mut engine = EmotionalEngine::with_config(
            1_000.0, 1_320.0, 3_300.0, 0.0032, 0.7, 0.35, 2.0,
            2_700.0, 21_600.0, 86_400.0, 2, "{}").unwrap();
        engine.observe_user_message(Vec::new(), 1_000.0).unwrap();
        engine.observe_user_message(Vec::new(), 1_001.0).unwrap();
        engine.observe_user_message(Vec::new(), 1_002.0).unwrap();
        assert_eq!(engine.state.recent_events.len(), 2);
        assert_eq!(engine.state.recent_events[0].at, 1_001.0);
        assert_eq!(engine.state.recent_events[1].at, 1_002.0);

        let old_payload = r#"{"schema":1,"updated_at":1000.0,"emotions":{},"behaviors":{},"energy":76.0,"relationship":{"trust":50.0,"closeness":28.0,"familiarity":12.0,"comfort":45.0,"tension":0.0},"last_signal":""}"#;
        let restored = EmotionalEngine::from_json(old_payload).unwrap();
        assert_eq!(restored.state.last_interaction, 0.0);
        assert!(restored.state.last_user_signals.is_empty());
        assert!(restored.state.recent_events.is_empty());
    }

    #[test]
    fn away_policy_requires_ordered_finite_thresholds() {
        assert!(EmotionalEngine::with_config(
            1_000.0, 1_320.0, 3_300.0, 0.0032, 0.7, 0.35, 2.0,
            21_600.0, 2_700.0, 86_400.0, 80, "{}").is_err());
        assert!(EmotionalEngine::with_config(
            1_000.0, 1_320.0, 3_300.0, 0.0032, 0.7, 0.35, 2.0,
            2_700.0, f64::INFINITY, 86_400.0, 80, "{}").is_err());
    }


}
