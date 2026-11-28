//! Deterministic emotional-state core shared by Kira, Ren, and Mika.
//!
//! The engine owns numerical state transitions. Language models may interpret
//! context and suggest expression, but they never directly mutate this state.

#[path = "emotional_engine/config.rs"]
mod config;
#[path = "emotional_engine/signal_effects.rs"]
mod signal_effects;
#[path = "emotional_engine/state.rs"]
mod state;

use pyo3::prelude::*;
use pyo3::types::{PyDict, PyList};
use crate::events::{FeedbackCategory, UserSignal};
use crate::relationship::RelationshipDeltas;
use self::config::RuntimeConfig;
use self::signal_effects::{signal_effects, SignalEffects, BEHAVIORS, EMOTIONS};
use self::state::{clamp, decay, EmotionalState, RecentEvent};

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

    /// Manually advance relationship time only when `advance(now)` has not already
    /// processed the same elapsed interval. Never apply the same interval twice.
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
mod tests;
