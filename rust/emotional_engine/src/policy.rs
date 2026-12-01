//! Versioned, validated emotion policy defaults.
//!
//! This registry is the single source for deterministic tuning values. Treat every value as a
//! compatibility contract: change it only with an explicit owner-approved policy version.
use kira_core::PolicyVersion;

pub const POLICY_VERSION: PolicyVersion = PolicyVersion::INITIAL;

// Temporal decay and energy dynamics.
pub const DEFAULT_DECAY_RATE: f64 = 1.0;
pub const EMOTION_HALF_LIFE_SECONDS: f64 = 22.0 * 60.0;
pub const BEHAVIOR_HALF_LIFE_SECONDS: f64 = 55.0 * 60.0;
pub const ENERGY_RECOVERY_PER_SECOND: f64 = 0.0032;
pub const ACTIVE_EMOTION_HYSTERESIS: f64 = 8.0;
pub const KIRA_DECAY_RATE: f64 = 0.8;
pub const REN_DECAY_RATE: f64 = 1.0;
pub const MIKA_DECAY_RATE: f64 = 1.4;
pub const MIN_DECAY_RATE: f64 = 0.1;
pub const MAX_DECAY_RATE: f64 = 4.0;
pub const DEFAULT_USER_MESSAGE_ENERGY_COST: f64 = 0.7;
pub const DEFAULT_REPLY_ENERGY_COST: f64 = 0.35;
pub const DEFAULT_RELATIONSHIP_TENSION_RECOVERY_PER_DAY: f64 = 2.0;
pub const DEFAULT_WAIT_AFTER_SECONDS: f64 = 2_700.0;
pub const DEFAULT_AWAY_AFTER_SECONDS: f64 = 21_600.0;
pub const DEFAULT_VERY_LONG_AWAY_SECONDS: f64 = 86_400.0;

// Behavior-selection thresholds and context score modifiers.
pub const BEHAVIOR_RELATIONSHIP_CLOSENESS_THRESHOLD: f64 = 35;
pub const BEHAVIOR_RELATIONSHIP_CLOSENESS_WEIGHT: f64 = 0.12;
pub const BEHAVIOR_RELATIONSHIP_TRUST_THRESHOLD: f64 = 30;
pub const BEHAVIOR_RELATIONSHIP_TRUST_WEIGHT: f64 = 0.18;
pub const BEHAVIOR_RELATIONSHIP_TENSION_THRESHOLD: f64 = 40;
pub const BEHAVIOR_RELATIONSHIP_TENSION_CAP: f64 = 12;
pub const BEHAVIOR_RELATIONSHIP_TENSION_WEIGHT: f64 = 0.22;
pub const BEHAVIOR_COMPONENTS_MAX_COUNT: usize = 3;
pub const BEHAVIOR_INPUT_HISTORY_MAX_COUNT: usize = 5;
pub const BEHAVIOR_MEMORY_CONTEXT_MAX_COUNT: usize = 8;
pub const BEHAVIOR_SERIOUS_GENTLE_BOOST: f64 = 100;
pub const BEHAVIOR_SERIOUS_PROTECTIVE_BOOST: f64 = 75;
pub const BEHAVIOR_SERIOUS_QUIET_BOOST: f64 = 35;
pub const BEHAVIOR_SERIOUS_SUPPRESS_SCORE: f64 = -100;
pub const BEHAVIOR_SERIOUS_DEPRIORITIZE_SCORE: f64 = -20;
pub const BEHAVIOR_TASK_FOCUSED_BOOST: f64 = 24;
pub const BEHAVIOR_TASK_TEASING_PENALTY: f64 = -8;
pub const BEHAVIOR_TASK_PLAYFUL_PENALTY: f64 = -6;
pub const BEHAVIOR_TASK_FLIRTY_PENALTY: f64 = -10;
pub const BEHAVIOR_TASK_SARCASTIC_PENALTY: f64 = -6;
pub const BEHAVIOR_LOW_ENERGY_QUIET_BOOST: f64 = 28;
pub const BEHAVIOR_LOW_ENERGY_FOCUSED_BOOST: f64 = 8;
pub const BEHAVIOR_LOW_ENERGY_PLAYFUL_PENALTY: f64 = -12;
pub const BEHAVIOR_LOW_ENERGY_ENERGETIC_PENALTY: f64 = -18;
pub const BEHAVIOR_LOW_ENERGY_FLIRTY_PENALTY: f64 = -8;
pub const BEHAVIOR_TENSION_GENTLE_BOOST: f64 = 12;
pub const BEHAVIOR_TENSION_ASSERTIVE_BOOST: f64 = 8;
pub const BEHAVIOR_TENSION_TEASING_PENALTY: f64 = -12;
pub const BEHAVIOR_TENSION_CLINGY_PENALTY: f64 = -8;
pub const BEHAVIOR_LOW_ENERGY_THRESHOLD: f64 = 25.0;
pub const BEHAVIOR_RELATIONSHIP_TENSION_THRESHOLD: f64 = 55.0;
pub const BEHAVIOR_SECONDARY_MIN_SCORE: f64 = 8.0;
pub const BEHAVIOR_SECONDARY_SCORE_RATIO: f64 = 0.65;
pub const BEHAVIOR_SECONDARY_MARGIN_MIN: f64 = 10.0;
pub const BEHAVIOR_SECONDARY_MARGIN_RATIO: f64 = 0.35;
pub const BEHAVIOR_MAX_SECONDARY_COUNT: usize = 2;
pub const BEHAVIOR_INTENSITY_MULTIPLIER: f64 = 1.35;
pub const BEHAVIOR_INTENSITY_MIN: f64 = 20.0;
pub const BEHAVIOR_INTENSITY_MAX: f64 = 100.0;

// Initiative, momentum and active-emotion stabilization.
pub const INITIATIVE_NEUTRAL_TRAIT_FACTOR: f64 = 0.5;
pub const INITIATIVE_INTENSITY_FACTOR: f64 = 0.25;
pub const INITIATIVE_BEHAVIOR_FACTOR: f64 = 0.6;
pub const MAX_EVENT_DETAIL_CHARS: usize = 180;
pub const MAX_EVENT_NAME_CHARS: usize = 80;
pub const MOMENTUM_PREVIOUS_WEIGHT: f64 = 0.75;
pub const MOMENTUM_NEW_WEIGHT: f64 = 0.25;
pub const ACTIVE_EMOTION_MIN_SCORE: f64 = 8.0;
pub const ACTIVE_EMOTION_SWITCH_MARGIN: f64 = 8.0;

// Deterministic transition and reply-expression weights.
pub const ENERGY_MAX: f64 = 100.0;
pub const MIN_EMOTION_MOMENTUM: f64 = 0.05;
pub const ABSENCE_AFFECTION_BOOST: f64 = 12.0;
pub const ABSENCE_LONELY_BOOST: f64 = 5.0;
pub const ABSENCE_CLINGY_BOOST: f64 = 5.0;
pub const VERY_LONG_ABSENCE_NOSTALGIC_BOOST: f64 = 10.0;
pub const WAITING_BORED_BOOST: f64 = 6.0;
pub const REPLY_EMOTION_WEIGHTS: [f64; 3] = [0.88, 0.58, 0.40];
pub const DEFAULT_CLASSIFIER_CONFIDENCE: f64 = 1.0;
pub const REPLY_BEHAVIOR_INTENSITY_DIVISOR: f64 = 60.0;

// Cross-module state defaults and bounded projection output.
pub const MAX_UNSEEN_MODEL_SIGNALS_PER_TURN: usize = 2;
pub const MEMORY_CANDIDATE_DOWN_STRESSED_IMPACT: f64 = 16.0;
pub const MEMORY_CANDIDATE_EXCITED_APOLOGY_GOODBYE_IMPACT: f64 = 9.0;
pub const DEFAULT_RELATIONSHIP_TRUST: f64 = 50.0;
pub const DEFAULT_RELATIONSHIP_CLOSENESS: f64 = 28.0;
pub const DEFAULT_RELATIONSHIP_FAMILIARITY: f64 = 12.0;
pub const DEFAULT_RELATIONSHIP_COMFORT: f64 = 45.0;
pub const DEFAULT_RELATIONSHIP_TENSION: f64 = 0.0;
pub const SECONDS_PER_DAY: f64 = 86_400.0;
pub const DEFAULT_INITIAL_EMOTIONAL_BEHAVIORS: [(&str, f64); 4] = [
    ("playful", 15.0), ("affectionate", 14.0), ("teasing", 8.0), ("sarcastic", 6.0),
];
pub const DEFAULT_INITIAL_ENERGY: f64 = 76.0;
pub const PROJECTION_SECONDARY_OUTPUT_COUNT: usize = 2;
pub const PROJECTION_ACTIVE_BEHAVIOR_OUTPUT_COUNT: usize = 3;
pub const PROJECTION_SECONDS_PER_HOUR: f64 = 3_600.0;
pub const PROJECTION_AWAY_HOURS_PRECISION: f64 = 10.0;

// Character trait baseline and explicit-feedback learning defaults.
pub const DEFAULT_BASELINE_TRAITS: [(&str, f64); 10] = [
    ("playfulness", 0.78), ("warmth", 0.76), ("curiosity", 0.72),
    ("confidence", 0.78), ("assertiveness", 0.62), ("teasing", 0.68),
    ("empathy", 0.84), ("independence", 0.58), ("patience", 0.70),
    ("carefulness", 0.76),
];
pub const LEARNING_LIKED_TEASING: [(&str, f64); 2] = [("teasing", 0.010), ("playfulness", 0.006)];
pub const LEARNING_DISLIKED_TEASING: [(&str, f64); 3] = [
    ("teasing", -0.012), ("playfulness", -0.006), ("patience", 0.004),
];
pub const LEARNING_LIKED_SUPPORT: [(&str, f64); 2] = [("warmth", 0.008), ("empathy", 0.010)];
pub const LEARNING_DISLIKED_FORMALITY: [(&str, f64); 2] = [("warmth", 0.004), ("playfulness", 0.004)];
pub const LEARNING_LIKED_CURIOSITY: [(&str, f64); 1] = [("curiosity", 0.010)];
pub const LEARNING_ACCURACY_CORRECTION: [(&str, f64); 2] = [("carefulness", 0.012), ("confidence", -0.004)];
pub const LEARNING_MAX_OFFSET: f64 = 0.12;
pub const LEARNING_MAX_STEP_DELTA: f64 = 0.012;
pub const LEARNING_REPETITION_THRESHOLD: u32 = 2;
pub const LEARNING_MIN_CONFIDENCE: f64 = 0.8;
pub const LEARNING_COOLDOWN_SECONDS: f64 = 8.0 * 3_600.0;
pub const LEARNING_MAX_HISTORY_VERSIONS: usize = 16;
pub const LEARNING_MIN_HISTORY_VERSIONS: usize = 1;
pub const LEARNING_MAX_ALLOWED_HISTORY_VERSIONS: usize = 64;

// Signal and reply defaults.
pub const DEFAULT_MODEL_SIGNAL_WEIGHT: f64 = 0.6;
pub const DEFAULT_REPLY_INTENSITY: f64 = 35.0;

// Default relationship impulses applied by typed user/reply/feedback signals.
pub const RELATIONSHIP_THANKS_CLOSENESS: f64 = 0.12;
pub const RELATIONSHIP_THANKS_COMFORT: f64 = 0.10;
pub const RELATIONSHIP_APOLOGY_TENSION: f64 = -0.8;
pub const RELATIONSHIP_APOLOGY_TRUST: f64 = 0.08;
pub const RELATIONSHIP_HOSTILE_TENSION: f64 = 0.5;
pub const RELATIONSHIP_HOSTILE_COMFORT: f64 = -0.12;
pub const RELATIONSHIP_FAMILIARITY_PER_MESSAGE: f64 = 0.025;
pub const RELATIONSHIP_REPLY_CLOSENESS: f64 = 0.025;
pub const RELATIONSHIP_LIKED_FEEDBACK_COMFORT: f64 = 0.08;
pub const RELATIONSHIP_LIKED_FEEDBACK_TRUST: f64 = 0.04;
pub const RELATIONSHIP_DISLIKED_TEASING_COMFORT: f64 = 0.10;
pub const RELATIONSHIP_DISLIKED_TEASING_TRUST: f64 = 0.06;
pub const RELATIONSHIP_DISLIKED_TEASING_TENSION: f64 = -0.08;
pub const RELATIONSHIP_ACCURACY_CORRECTION_TRUST: f64 = -0.12;

// Typed event payload validation bounds.
pub const MAX_CHARACTER_ID_CHARS: usize = 80;
pub const MAX_EVENT_SIGNALS: usize = 16;
pub const MAX_MEMORY_ID_CHARS: usize = 96;
pub const MAX_REPLY_EMOTIONS: usize = 3;
pub const MAX_LIBRARY_EVENT_NAME_CHARS: usize = 80;
pub const MAX_LIBRARY_EVENT_DETAIL_CHARS: usize = 180;
pub const MAX_INITIATIVE_DETAIL_CHARS: usize = 64;
pub const MAX_RUNTIME_EVENT_EFFECT: f64 = 100.0;

// Event ledger and history bounds.
pub const MAX_PROCESSED_EVENT_IDS: usize = 256;
pub const MAX_EVENT_ID_CHARS: usize = 128;
pub const MAX_EVENT_HISTORY: usize = 80;
pub const MIN_EVENT_HISTORY: usize = 1;

pub const REPLY_MEMORY_MIN_INTENSITY: f64 = 50.0;
pub const REPLY_MEMORY_IMPACT_FACTOR: f64 = 0.25;

// Emotional-memory retention, reinforcement and retrieval scoring.
pub const MAX_MEMORY_RECORDS: usize = 120;
pub const INTERACTION_MEMORY_TTL_SECONDS: i64 = 45 * 86_400;
pub const CHARACTER_EMOTION_MEMORY_TTL_SECONDS: i64 = 90 * 86_400;
pub const MEMORY_REINFORCEMENT_IMPACT: f64 = 4.0;
pub const MEMORY_MAX_IMPACT: f64 = 100.0;
pub const MEMORY_RECALL_IMPACT_WEIGHT: f64 = 0.22;
pub const MEMORY_RECALL_RECENCY_BASE: f64 = 12.0;
pub const MEMORY_RECALL_RECENCY_HALF_LIFE_SECONDS: f64 = 14.0 * 86_400.0;
pub const MEMORY_RECALL_SIGNAL_BONUS: f64 = 5.0;
pub const MEMORY_RECALL_TOKEN_OVERLAP_BONUS: f64 = 24.0;
pub const MEMORY_RECALL_THRESHOLD: f64 = 8.0;
pub const MEMORY_TEXT_MAX_CHARS: usize = 280;

// Self-model evidence and reflection limits.
pub const MAX_SELF_MODEL_EVIDENCE: usize = 128;
pub const MAX_CAPABILITY_ESTIMATES: usize = 64;
pub const MAX_CAPABILITY_LIMITS: usize = 64;
pub const MAX_EVIDENCE_REFERENCES: usize = 16;
pub const MAX_REFLECTION_TTL_SECONDS: i64 = 3_600;
pub const MAX_TOOL_OBSERVATIONS: usize = 8;
pub const MAX_REFLECTION_HINT_CHARS: usize = 220;
pub const REFLECTION_COOLDOWN_SECONDS: i64 = 300;
pub const REFLECTION_WINDOW_SECONDS: i64 = 86_400;
pub const MAX_REFLECTIONS_PER_WINDOW: u32 = 12;
pub const MAX_REFLECTION_EVIDENCE_REFERENCES: usize = 12;

// Stable production projection thresholds and labels.
pub const MIN_VISIBLE_EMOTION_INTENSITY: f64 = 0.8;
pub const PROJECTION_SECONDARY_EMOTION_MIN: f64 = 20.0;
pub const PROJECTION_ACTIVE_BEHAVIOR_MIN: f64 = 16.0;
pub const PROJECTION_DEFAULT_EMOTION_INTENSITY: f64 = 16.0;
pub const PROJECTION_DEFAULT_ENERGY: f64 = 76.0;
pub const ENERGY_EXHAUSTED_MAX: i64 = 15;
pub const ENERGY_TIRED_MAX: i64 = 35;
pub const ENERGY_LOW_MAX: i64 = 55;
pub const ENERGY_NORMAL_MAX: i64 = 74;
pub const ENERGY_ACTIVE_MAX: i64 = 90;
pub const AWAY_HOURS_THRESHOLD_SECONDS: f64 = 6.0 * 3_600.0;
pub const UNKNOWN_INTERACTION_AGE_SECONDS: f64 = 1.0e9;
pub const PROJECTION_RECENT_EVENT_COUNT: usize = 12;
pub const PROJECTION_MEMORY_ID_MAX_CHARS: usize = 64;

/// Complete validated view of the versioned policy registry.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct EmotionPolicy {
    pub version: PolicyVersion,
    /// Exponential half-life used for emotional intensity decay.
    pub emotion_half_life_seconds: f64,
    /// Exponential half-life used for behavior-state decay.
    pub behavior_half_life_seconds: f64,
    /// Passive energy recovery, in energy points per second.
    pub energy_recovery_per_second: f64,
    /// Maximum weight assigned to model-inferred user signals.
    pub model_signal_weight: f64,
    /// Default intensity assigned to a generated reply.
    pub reply_intensity: f64,
    /// Hysteresis gap used when retaining the active emotion.
    pub active_emotion_hysteresis: f64,
    pub kira_decay_rate: f64,
    pub ren_decay_rate: f64,
    pub mika_decay_rate: f64,
    pub min_decay_rate: f64,
    pub max_decay_rate: f64,
    pub default_decay_rate: f64,
    pub default_user_message_energy_cost: f64,
    pub default_reply_energy_cost: f64,
    pub relationship_tension_recovery_per_day: f64,
    pub wait_after_seconds: f64,
    pub away_after_seconds: f64,
    pub very_long_away_seconds: f64,
    pub max_processed_event_ids: usize,
    pub max_event_id_chars: usize,
    pub max_character_id_chars: usize,
    pub max_event_signals: usize,
    pub max_memory_id_chars: usize,
    pub max_reply_emotions: usize,
    pub max_library_event_name_chars: usize,
    pub max_library_event_detail_chars: usize,
    pub max_initiative_detail_chars: usize,
    pub max_runtime_event_effect: f64,
    pub reply_memory_min_intensity: f64,
    pub reply_memory_impact_factor: f64,
    pub max_event_history: usize,
    pub min_event_history: usize,
    pub max_memory_records: usize,
    pub interaction_memory_ttl_seconds: i64,
    pub character_emotion_memory_ttl_seconds: i64,
    pub memory_reinforcement_impact: f64,
    pub memory_max_impact: f64,
    pub memory_recall_impact_weight: f64,
    pub memory_recall_recency_base: f64,
    pub memory_recall_recency_half_life_seconds: f64,
    pub memory_recall_signal_bonus: f64,
    pub memory_recall_token_overlap_bonus: f64,
    pub memory_recall_threshold: f64,
    pub memory_text_max_chars: usize,
    pub max_self_model_evidence: usize,
    pub max_capability_estimates: usize,
    pub max_capability_limits: usize,
    pub max_evidence_references: usize,
    pub max_reflection_ttl_seconds: i64,
    pub max_tool_observations: usize,
    pub max_reflection_hint_chars: usize,
    pub reflection_cooldown_seconds: i64,
    pub reflection_window_seconds: i64,
    pub max_reflections_per_window: u32,
    pub max_reflection_evidence_references: usize,
    pub min_visible_emotion_intensity: f64,
    pub projection_secondary_emotion_min: f64,
    pub projection_active_behavior_min: f64,
    pub projection_default_emotion_intensity: f64,
    pub projection_default_energy: f64,
    pub energy_exhausted_max: i64,
    pub energy_tired_max: i64,
    pub energy_low_max: i64,
    pub energy_normal_max: i64,
    pub energy_active_max: i64,
    pub away_hours_threshold_seconds: f64,
    pub unknown_interaction_age_seconds: f64,
    pub projection_recent_event_count: usize,
    pub projection_memory_id_max_chars: usize,
    pub default_baseline_traits: [(&'static str, f64); 10],
    pub learning_liked_teasing: [(&'static str, f64); 2],
    pub learning_disliked_teasing: [(&'static str, f64); 3],
    pub learning_liked_support: [(&'static str, f64); 2],
    pub learning_disliked_formality: [(&'static str, f64); 2],
    pub learning_liked_curiosity: [(&'static str, f64); 1],
    pub learning_accuracy_correction: [(&'static str, f64); 2],
    pub learning_max_offset: f64,
    pub learning_max_step_delta: f64,
    pub learning_repetition_threshold: u32,
    pub learning_min_confidence: f64,
    pub learning_cooldown_seconds: f64,
    pub learning_max_history_versions: usize,
    pub relationship_thanks_closeness: f64,
    pub relationship_thanks_comfort: f64,
    pub relationship_apology_tension: f64,
    pub relationship_apology_trust: f64,
    pub relationship_hostile_tension: f64,
    pub relationship_hostile_comfort: f64,
    pub relationship_familiarity_per_message: f64,
    pub relationship_reply_closeness: f64,
    pub relationship_liked_feedback_comfort: f64,
    pub relationship_liked_feedback_trust: f64,
    pub relationship_disliked_teasing_comfort: f64,
    pub relationship_disliked_teasing_trust: f64,
    pub relationship_disliked_teasing_tension: f64,
    pub relationship_accuracy_correction_trust: f64,
    pub behavior_low_energy_threshold: f64,
    pub behavior_relationship_tension_threshold: f64,
    pub behavior_secondary_min_score: f64,
    pub behavior_secondary_score_ratio: f64,
    pub behavior_secondary_margin_min: f64,
    pub behavior_secondary_margin_ratio: f64,
    pub behavior_max_secondary_count: usize,
    pub behavior_intensity_multiplier: f64,
    pub behavior_intensity_min: f64,
    pub behavior_intensity_max: f64,
    pub max_unseen_model_signals_per_turn: usize,
    pub memory_candidate_down_stressed_impact: f64,
    pub memory_candidate_excited_apology_goodbye_impact: f64,
    pub default_relationship_trust: f64,
    pub default_relationship_closeness: f64,
    pub default_relationship_familiarity: f64,
    pub default_relationship_comfort: f64,
    pub default_relationship_tension: f64,
    pub seconds_per_day: f64,
    pub default_initial_emotional_behaviors: [(&'static str, f64); 4],
    pub default_initial_energy: f64,
    pub projection_secondary_output_count: usize,
    pub projection_active_behavior_output_count: usize,
    pub projection_seconds_per_hour: f64,
    pub projection_away_hours_precision: f64,
    pub energy_max: f64,
    pub min_emotion_momentum: f64,
    pub absence_affection_boost: f64,
    pub absence_lonely_boost: f64,
    pub absence_clingy_boost: f64,
    pub very_long_absence_nostalgic_boost: f64,
    pub waiting_bored_boost: f64,
    pub reply_emotion_weights: [f64; 3],
    pub default_classifier_confidence: f64,
    pub reply_behavior_intensity_divisor: f64,
    pub initiative_neutral_trait_factor: f64,
    pub initiative_intensity_factor: f64,
    pub initiative_behavior_factor: f64,
    pub max_event_detail_chars: usize,
    pub max_event_name_chars: usize,
    pub momentum_previous_weight: f64,
    pub momentum_new_weight: f64,
    pub active_emotion_min_score: f64,
    pub active_emotion_switch_margin: f64,
    pub behavior_relationship_closeness_threshold: f64,
    pub behavior_relationship_closeness_weight: f64,
    pub behavior_relationship_trust_threshold: f64,
    pub behavior_relationship_trust_weight: f64,
    pub behavior_relationship_tension_threshold: usize,
    pub behavior_relationship_tension_cap: f64,
    pub behavior_relationship_tension_weight: f64,
    pub behavior_components_max_count: usize,
    pub behavior_input_history_max_count: usize,
    pub behavior_memory_context_max_count: usize,
    pub behavior_serious_gentle_boost: f64,
    pub behavior_serious_protective_boost: f64,
    pub behavior_serious_quiet_boost: f64,
    pub behavior_serious_suppress_score: f64,
    pub behavior_serious_deprioritize_score: f64,
    pub behavior_task_focused_boost: f64,
    pub behavior_task_teasing_penalty: f64,
    pub behavior_task_playful_penalty: f64,
    pub behavior_task_flirty_penalty: f64,
    pub behavior_task_sarcastic_penalty: f64,
    pub behavior_low_energy_quiet_boost: f64,
    pub behavior_low_energy_focused_boost: f64,
    pub behavior_low_energy_playful_penalty: f64,
    pub behavior_low_energy_energetic_penalty: f64,
    pub behavior_low_energy_flirty_penalty: f64,
    pub behavior_tension_gentle_boost: f64,
    pub behavior_tension_assertive_boost: f64,
    pub behavior_tension_teasing_penalty: f64,
    pub behavior_tension_clingy_penalty: f64,
}

impl Default for EmotionPolicy {
    fn default() -> Self {
        Self {
            version: POLICY_VERSION,
            emotion_half_life_seconds: EMOTION_HALF_LIFE_SECONDS,
            behavior_half_life_seconds: BEHAVIOR_HALF_LIFE_SECONDS,
            energy_recovery_per_second: ENERGY_RECOVERY_PER_SECOND,
            model_signal_weight: DEFAULT_MODEL_SIGNAL_WEIGHT,
            reply_intensity: DEFAULT_REPLY_INTENSITY,
            active_emotion_hysteresis: ACTIVE_EMOTION_HYSTERESIS,
            kira_decay_rate: KIRA_DECAY_RATE,
            ren_decay_rate: REN_DECAY_RATE,
            mika_decay_rate: MIKA_DECAY_RATE,
            min_decay_rate: MIN_DECAY_RATE,
            max_decay_rate: MAX_DECAY_RATE,
            default_decay_rate: DEFAULT_DECAY_RATE,
            default_user_message_energy_cost: DEFAULT_USER_MESSAGE_ENERGY_COST,
            default_reply_energy_cost: DEFAULT_REPLY_ENERGY_COST,
            relationship_tension_recovery_per_day: DEFAULT_RELATIONSHIP_TENSION_RECOVERY_PER_DAY,
            wait_after_seconds: DEFAULT_WAIT_AFTER_SECONDS,
            away_after_seconds: DEFAULT_AWAY_AFTER_SECONDS,
            very_long_away_seconds: DEFAULT_VERY_LONG_AWAY_SECONDS,
            max_processed_event_ids: MAX_PROCESSED_EVENT_IDS,
            max_event_id_chars: MAX_EVENT_ID_CHARS,
            max_character_id_chars: MAX_CHARACTER_ID_CHARS,
            max_event_signals: MAX_EVENT_SIGNALS,
            max_memory_id_chars: MAX_MEMORY_ID_CHARS,
            max_reply_emotions: MAX_REPLY_EMOTIONS,
            max_library_event_name_chars: MAX_LIBRARY_EVENT_NAME_CHARS,
            max_library_event_detail_chars: MAX_LIBRARY_EVENT_DETAIL_CHARS,
            max_initiative_detail_chars: MAX_INITIATIVE_DETAIL_CHARS,
            max_runtime_event_effect: MAX_RUNTIME_EVENT_EFFECT,
            reply_memory_min_intensity: REPLY_MEMORY_MIN_INTENSITY,
            reply_memory_impact_factor: REPLY_MEMORY_IMPACT_FACTOR,
            max_event_history: MAX_EVENT_HISTORY,
            min_event_history: MIN_EVENT_HISTORY,
            max_memory_records: MAX_MEMORY_RECORDS,
            interaction_memory_ttl_seconds: INTERACTION_MEMORY_TTL_SECONDS,
            character_emotion_memory_ttl_seconds: CHARACTER_EMOTION_MEMORY_TTL_SECONDS,
            memory_reinforcement_impact: MEMORY_REINFORCEMENT_IMPACT,
            memory_max_impact: MEMORY_MAX_IMPACT,
            memory_recall_impact_weight: MEMORY_RECALL_IMPACT_WEIGHT,
            memory_recall_recency_base: MEMORY_RECALL_RECENCY_BASE,
            memory_recall_recency_half_life_seconds: MEMORY_RECALL_RECENCY_HALF_LIFE_SECONDS,
            memory_recall_signal_bonus: MEMORY_RECALL_SIGNAL_BONUS,
            memory_recall_token_overlap_bonus: MEMORY_RECALL_TOKEN_OVERLAP_BONUS,
            memory_recall_threshold: MEMORY_RECALL_THRESHOLD,
            memory_text_max_chars: MEMORY_TEXT_MAX_CHARS,
            max_self_model_evidence: MAX_SELF_MODEL_EVIDENCE,
            max_capability_estimates: MAX_CAPABILITY_ESTIMATES,
            max_capability_limits: MAX_CAPABILITY_LIMITS,
            max_evidence_references: MAX_EVIDENCE_REFERENCES,
            max_reflection_ttl_seconds: MAX_REFLECTION_TTL_SECONDS,
            max_tool_observations: MAX_TOOL_OBSERVATIONS,
            max_reflection_hint_chars: MAX_REFLECTION_HINT_CHARS,
            reflection_cooldown_seconds: REFLECTION_COOLDOWN_SECONDS,
            reflection_window_seconds: REFLECTION_WINDOW_SECONDS,
            max_reflections_per_window: MAX_REFLECTIONS_PER_WINDOW,
            max_reflection_evidence_references: MAX_REFLECTION_EVIDENCE_REFERENCES,
            min_visible_emotion_intensity: MIN_VISIBLE_EMOTION_INTENSITY,
            projection_secondary_emotion_min: PROJECTION_SECONDARY_EMOTION_MIN,
            projection_active_behavior_min: PROJECTION_ACTIVE_BEHAVIOR_MIN,
            projection_default_emotion_intensity: PROJECTION_DEFAULT_EMOTION_INTENSITY,
            projection_default_energy: PROJECTION_DEFAULT_ENERGY,
            energy_exhausted_max: ENERGY_EXHAUSTED_MAX,
            energy_tired_max: ENERGY_TIRED_MAX,
            energy_low_max: ENERGY_LOW_MAX,
            energy_normal_max: ENERGY_NORMAL_MAX,
            energy_active_max: ENERGY_ACTIVE_MAX,
            away_hours_threshold_seconds: AWAY_HOURS_THRESHOLD_SECONDS,
            unknown_interaction_age_seconds: UNKNOWN_INTERACTION_AGE_SECONDS,
            projection_recent_event_count: PROJECTION_RECENT_EVENT_COUNT,
            projection_memory_id_max_chars: PROJECTION_MEMORY_ID_MAX_CHARS,
            default_baseline_traits: DEFAULT_BASELINE_TRAITS,
            learning_liked_teasing: LEARNING_LIKED_TEASING,
            learning_disliked_teasing: LEARNING_DISLIKED_TEASING,
            learning_liked_support: LEARNING_LIKED_SUPPORT,
            learning_disliked_formality: LEARNING_DISLIKED_FORMALITY,
            learning_liked_curiosity: LEARNING_LIKED_CURIOSITY,
            learning_accuracy_correction: LEARNING_ACCURACY_CORRECTION,
            learning_max_offset: LEARNING_MAX_OFFSET,
            learning_max_step_delta: LEARNING_MAX_STEP_DELTA,
            learning_repetition_threshold: LEARNING_REPETITION_THRESHOLD,
            learning_min_confidence: LEARNING_MIN_CONFIDENCE,
            learning_cooldown_seconds: LEARNING_COOLDOWN_SECONDS,
            learning_max_history_versions: LEARNING_MAX_HISTORY_VERSIONS,
            relationship_thanks_closeness: RELATIONSHIP_THANKS_CLOSENESS,
            relationship_thanks_comfort: RELATIONSHIP_THANKS_COMFORT,
            relationship_apology_tension: RELATIONSHIP_APOLOGY_TENSION,
            relationship_apology_trust: RELATIONSHIP_APOLOGY_TRUST,
            relationship_hostile_tension: RELATIONSHIP_HOSTILE_TENSION,
            relationship_hostile_comfort: RELATIONSHIP_HOSTILE_COMFORT,
            relationship_familiarity_per_message: RELATIONSHIP_FAMILIARITY_PER_MESSAGE,
            relationship_reply_closeness: RELATIONSHIP_REPLY_CLOSENESS,
            relationship_liked_feedback_comfort: RELATIONSHIP_LIKED_FEEDBACK_COMFORT,
            relationship_liked_feedback_trust: RELATIONSHIP_LIKED_FEEDBACK_TRUST,
            relationship_disliked_teasing_comfort: RELATIONSHIP_DISLIKED_TEASING_COMFORT,
            relationship_disliked_teasing_trust: RELATIONSHIP_DISLIKED_TEASING_TRUST,
            relationship_disliked_teasing_tension: RELATIONSHIP_DISLIKED_TEASING_TENSION,
            relationship_accuracy_correction_trust: RELATIONSHIP_ACCURACY_CORRECTION_TRUST,
            behavior_low_energy_threshold: BEHAVIOR_LOW_ENERGY_THRESHOLD,
            behavior_relationship_tension_threshold: BEHAVIOR_RELATIONSHIP_TENSION_THRESHOLD,
            behavior_secondary_min_score: BEHAVIOR_SECONDARY_MIN_SCORE,
            behavior_secondary_score_ratio: BEHAVIOR_SECONDARY_SCORE_RATIO,
            behavior_secondary_margin_min: BEHAVIOR_SECONDARY_MARGIN_MIN,
            behavior_secondary_margin_ratio: BEHAVIOR_SECONDARY_MARGIN_RATIO,
            behavior_max_secondary_count: BEHAVIOR_MAX_SECONDARY_COUNT,
            behavior_intensity_multiplier: BEHAVIOR_INTENSITY_MULTIPLIER,
            behavior_intensity_min: BEHAVIOR_INTENSITY_MIN,
            behavior_intensity_max: BEHAVIOR_INTENSITY_MAX,
            max_unseen_model_signals_per_turn: MAX_UNSEEN_MODEL_SIGNALS_PER_TURN,
            memory_candidate_down_stressed_impact: MEMORY_CANDIDATE_DOWN_STRESSED_IMPACT,
            memory_candidate_excited_apology_goodbye_impact: MEMORY_CANDIDATE_EXCITED_APOLOGY_GOODBYE_IMPACT,
            default_relationship_trust: DEFAULT_RELATIONSHIP_TRUST,
            default_relationship_closeness: DEFAULT_RELATIONSHIP_CLOSENESS,
            default_relationship_familiarity: DEFAULT_RELATIONSHIP_FAMILIARITY,
            default_relationship_comfort: DEFAULT_RELATIONSHIP_COMFORT,
            default_relationship_tension: DEFAULT_RELATIONSHIP_TENSION,
            seconds_per_day: SECONDS_PER_DAY,
            default_initial_emotional_behaviors: DEFAULT_INITIAL_EMOTIONAL_BEHAVIORS,
            default_initial_energy: DEFAULT_INITIAL_ENERGY,
            projection_secondary_output_count: PROJECTION_SECONDARY_OUTPUT_COUNT,
            projection_active_behavior_output_count: PROJECTION_ACTIVE_BEHAVIOR_OUTPUT_COUNT,
            projection_seconds_per_hour: PROJECTION_SECONDS_PER_HOUR,
            projection_away_hours_precision: PROJECTION_AWAY_HOURS_PRECISION,
            energy_max: ENERGY_MAX,
            min_emotion_momentum: MIN_EMOTION_MOMENTUM,
            absence_affection_boost: ABSENCE_AFFECTION_BOOST,
            absence_lonely_boost: ABSENCE_LONELY_BOOST,
            absence_clingy_boost: ABSENCE_CLINGY_BOOST,
            very_long_absence_nostalgic_boost: VERY_LONG_ABSENCE_NOSTALGIC_BOOST,
            waiting_bored_boost: WAITING_BORED_BOOST,
            reply_emotion_weights: REPLY_EMOTION_WEIGHTS,
            default_classifier_confidence: DEFAULT_CLASSIFIER_CONFIDENCE,
            reply_behavior_intensity_divisor: REPLY_BEHAVIOR_INTENSITY_DIVISOR,
            initiative_neutral_trait_factor: INITIATIVE_NEUTRAL_TRAIT_FACTOR,
            initiative_intensity_factor: INITIATIVE_INTENSITY_FACTOR,
            initiative_behavior_factor: INITIATIVE_BEHAVIOR_FACTOR,
            max_event_detail_chars: MAX_EVENT_DETAIL_CHARS,
            max_event_name_chars: MAX_EVENT_NAME_CHARS,
            momentum_previous_weight: MOMENTUM_PREVIOUS_WEIGHT,
            momentum_new_weight: MOMENTUM_NEW_WEIGHT,
            active_emotion_min_score: ACTIVE_EMOTION_MIN_SCORE,
            active_emotion_switch_margin: ACTIVE_EMOTION_SWITCH_MARGIN,
            behavior_relationship_closeness_threshold: BEHAVIOR_RELATIONSHIP_CLOSENESS_THRESHOLD,
            behavior_relationship_closeness_weight: BEHAVIOR_RELATIONSHIP_CLOSENESS_WEIGHT,
            behavior_relationship_trust_threshold: BEHAVIOR_RELATIONSHIP_TRUST_THRESHOLD,
            behavior_relationship_trust_weight: BEHAVIOR_RELATIONSHIP_TRUST_WEIGHT,
            behavior_relationship_tension_threshold: BEHAVIOR_RELATIONSHIP_TENSION_THRESHOLD,
            behavior_relationship_tension_cap: BEHAVIOR_RELATIONSHIP_TENSION_CAP,
            behavior_relationship_tension_weight: BEHAVIOR_RELATIONSHIP_TENSION_WEIGHT,
            behavior_components_max_count: BEHAVIOR_COMPONENTS_MAX_COUNT,
            behavior_input_history_max_count: BEHAVIOR_INPUT_HISTORY_MAX_COUNT,
            behavior_memory_context_max_count: BEHAVIOR_MEMORY_CONTEXT_MAX_COUNT,
            behavior_serious_gentle_boost: BEHAVIOR_SERIOUS_GENTLE_BOOST,
            behavior_serious_protective_boost: BEHAVIOR_SERIOUS_PROTECTIVE_BOOST,
            behavior_serious_quiet_boost: BEHAVIOR_SERIOUS_QUIET_BOOST,
            behavior_serious_suppress_score: BEHAVIOR_SERIOUS_SUPPRESS_SCORE,
            behavior_serious_deprioritize_score: BEHAVIOR_SERIOUS_DEPRIORITIZE_SCORE,
            behavior_task_focused_boost: BEHAVIOR_TASK_FOCUSED_BOOST,
            behavior_task_teasing_penalty: BEHAVIOR_TASK_TEASING_PENALTY,
            behavior_task_playful_penalty: BEHAVIOR_TASK_PLAYFUL_PENALTY,
            behavior_task_flirty_penalty: BEHAVIOR_TASK_FLIRTY_PENALTY,
            behavior_task_sarcastic_penalty: BEHAVIOR_TASK_SARCASTIC_PENALTY,
            behavior_low_energy_quiet_boost: BEHAVIOR_LOW_ENERGY_QUIET_BOOST,
            behavior_low_energy_focused_boost: BEHAVIOR_LOW_ENERGY_FOCUSED_BOOST,
            behavior_low_energy_playful_penalty: BEHAVIOR_LOW_ENERGY_PLAYFUL_PENALTY,
            behavior_low_energy_energetic_penalty: BEHAVIOR_LOW_ENERGY_ENERGETIC_PENALTY,
            behavior_low_energy_flirty_penalty: BEHAVIOR_LOW_ENERGY_FLIRTY_PENALTY,
            behavior_tension_gentle_boost: BEHAVIOR_TENSION_GENTLE_BOOST,
            behavior_tension_assertive_boost: BEHAVIOR_TENSION_ASSERTIVE_BOOST,
            behavior_tension_teasing_penalty: BEHAVIOR_TENSION_TEASING_PENALTY,
            behavior_tension_clingy_penalty: BEHAVIOR_TENSION_CLINGY_PENALTY,
        }
    }
}

impl EmotionPolicy {
    /// Validate every numeric tuning value and every ordered/capacity constraint.
    pub fn validate(self) -> Result<Self, &'static str> {
        let numeric_values = [
            self.emotion_half_life_seconds, self.behavior_half_life_seconds,
            self.energy_recovery_per_second, self.model_signal_weight, self.reply_intensity,
            self.active_emotion_hysteresis, self.kira_decay_rate, self.ren_decay_rate,
            self.mika_decay_rate, self.min_decay_rate, self.max_decay_rate, self.default_decay_rate,
            self.default_user_message_energy_cost, self.default_reply_energy_cost,
            self.relationship_tension_recovery_per_day, self.wait_after_seconds,
            self.away_after_seconds, self.very_long_away_seconds,
            self.memory_reinforcement_impact, self.memory_max_impact,
            self.memory_recall_impact_weight, self.memory_recall_recency_base,
            self.memory_recall_recency_half_life_seconds, self.memory_recall_signal_bonus,
            self.memory_recall_token_overlap_bonus, self.memory_recall_threshold,
            self.max_runtime_event_effect, self.reply_memory_min_intensity,
            self.reply_memory_impact_factor,
            self.min_visible_emotion_intensity,
            self.projection_secondary_emotion_min, self.projection_active_behavior_min,
            self.projection_default_emotion_intensity, self.projection_default_energy,
            self.learning_max_offset, self.learning_max_step_delta, self.learning_min_confidence,
            self.learning_cooldown_seconds,
            self.relationship_thanks_closeness, self.relationship_thanks_comfort,
            self.relationship_apology_tension, self.relationship_apology_trust,
            self.relationship_hostile_tension, self.relationship_hostile_comfort,
            self.relationship_familiarity_per_message, self.relationship_reply_closeness,
            self.relationship_liked_feedback_comfort, self.relationship_liked_feedback_trust,
            self.relationship_disliked_teasing_comfort, self.relationship_disliked_teasing_trust,
            self.relationship_disliked_teasing_tension, self.relationship_accuracy_correction_trust,
            self.behavior_low_energy_threshold, self.behavior_relationship_tension_threshold,
            self.behavior_secondary_min_score, self.behavior_secondary_score_ratio,
            self.behavior_secondary_margin_min, self.behavior_secondary_margin_ratio,
            self.behavior_intensity_multiplier, self.behavior_intensity_min, self.behavior_intensity_max,
            self.behavior_relationship_closeness_weight,
            self.behavior_relationship_trust_weight,
            self.behavior_relationship_tension_weight,
            self.away_hours_threshold_seconds, self.unknown_interaction_age_seconds,
            self.memory_candidate_down_stressed_impact,
            self.memory_candidate_excited_apology_goodbye_impact,
            self.default_relationship_trust, self.default_relationship_closeness,
            self.default_relationship_familiarity, self.default_relationship_comfort,
            self.default_relationship_tension, self.seconds_per_day,
            self.default_initial_energy, self.projection_seconds_per_hour,
            self.projection_away_hours_precision,
            self.energy_max, self.min_emotion_momentum,
            self.absence_affection_boost, self.absence_lonely_boost,
            self.absence_clingy_boost, self.very_long_absence_nostalgic_boost,
            self.waiting_bored_boost, self.default_classifier_confidence,
            self.reply_behavior_intensity_divisor,
            self.initiative_neutral_trait_factor, self.initiative_intensity_factor,
            self.initiative_behavior_factor, self.momentum_previous_weight,
            self.momentum_new_weight, self.active_emotion_min_score,
            self.active_emotion_switch_margin,
            self.reply_emotion_weights[0], self.reply_emotion_weights[1], self.reply_emotion_weights[2],
        ];
        let behavior_score_modifiers = [
            self.behavior_serious_gentle_boost,
            self.behavior_serious_protective_boost,
            self.behavior_serious_quiet_boost,
            self.behavior_serious_suppress_score,
            self.behavior_serious_deprioritize_score,
            self.behavior_task_focused_boost,
            self.behavior_task_teasing_penalty,
            self.behavior_task_playful_penalty,
            self.behavior_task_flirty_penalty,
            self.behavior_task_sarcastic_penalty,
            self.behavior_low_energy_quiet_boost,
            self.behavior_low_energy_focused_boost,
            self.behavior_low_energy_playful_penalty,
            self.behavior_low_energy_energetic_penalty,
            self.behavior_low_energy_flirty_penalty,
            self.behavior_tension_gentle_boost,
            self.behavior_tension_assertive_boost,
            self.behavior_tension_teasing_penalty,
            self.behavior_tension_clingy_penalty,
        ];
        let initial_behavior_defaults_valid = self.default_initial_emotional_behaviors
            .iter()
            .all(|(_, value)| value.is_finite() && (0.0..=100.0).contains(value));
        if !initial_behavior_defaults_valid
            || behavior_score_modifiers.iter().any(|value| !value.is_finite())
            || numeric_values.iter().any(|value| !value.is_finite() || *value < 0.0)
            || self.emotion_half_life_seconds == 0.0
            || self.behavior_half_life_seconds == 0.0
            || self.memory_recall_recency_half_life_seconds == 0.0
            || self.model_signal_weight > 1.0
            || self.reply_intensity > 100.0
            || self.min_decay_rate == 0.0
            || self.default_decay_rate < self.min_decay_rate || self.default_decay_rate > self.max_decay_rate
            || self.min_decay_rate > self.max_decay_rate
            || [self.kira_decay_rate, self.ren_decay_rate, self.mika_decay_rate]
                .iter().any(|rate| *rate < self.min_decay_rate || *rate > self.max_decay_rate)
            || self.wait_after_seconds > self.away_after_seconds
            || self.away_after_seconds > self.very_long_away_seconds
            || self.active_emotion_hysteresis > 100.0
            || self.default_user_message_energy_cost > 100.0
            || self.default_reply_energy_cost > 100.0
            || self.memory_max_impact == 0.0
            || self.memory_reinforcement_impact > self.memory_max_impact
            || self.min_visible_emotion_intensity > 100.0
            || self.projection_secondary_emotion_min > 100.0
            || self.projection_active_behavior_min > 100.0
            || self.projection_default_emotion_intensity > 100.0
            || self.projection_default_energy > 100.0
            || [self.energy_exhausted_max, self.energy_tired_max, self.energy_low_max,
                self.energy_normal_max, self.energy_active_max]
                .iter().any(|bound| *bound < 0 || *bound > 100)
            || self.min_event_history == 0
            || self.max_event_history < self.min_event_history
            || self.energy_exhausted_max > self.energy_tired_max
            || self.energy_tired_max > self.energy_low_max
            || self.energy_low_max > self.energy_normal_max
            || self.energy_normal_max > self.energy_active_max
            || self.max_processed_event_ids == 0 || self.max_event_id_chars == 0
            || self.max_character_id_chars == 0 || self.max_event_signals == 0
            || self.max_memory_id_chars == 0 || self.max_reply_emotions == 0
            || self.max_library_event_name_chars == 0 || self.max_library_event_detail_chars == 0
            || self.max_initiative_detail_chars == 0 || self.max_runtime_event_effect == 0.0
            || self.reply_memory_min_intensity > 100.0 || self.reply_memory_impact_factor > 1.0
            || self.max_memory_records == 0 || self.interaction_memory_ttl_seconds <= 0
            || self.character_emotion_memory_ttl_seconds <= 0 || self.memory_text_max_chars == 0
            || self.max_self_model_evidence == 0 || self.max_capability_estimates == 0
            || self.max_capability_limits == 0 || self.max_evidence_references == 0
            || self.max_reflection_ttl_seconds <= 0 || self.max_tool_observations == 0
            || self.max_reflection_hint_chars == 0 || self.reflection_cooldown_seconds < 0
            || self.reflection_window_seconds <= 0 || self.max_reflections_per_window == 0
            || self.max_reflection_evidence_references == 0
            || self.behavior_max_secondary_count == 0
            || self.behavior_relationship_closeness_threshold == 0
            || self.behavior_relationship_trust_threshold == 0
            || self.behavior_relationship_tension_threshold == 0
            || self.behavior_relationship_tension_cap == 0
            || self.behavior_components_max_count == 0
            || self.behavior_input_history_max_count == 0
            || self.behavior_memory_context_max_count == 0
            || self.behavior_relationship_closeness_threshold > 100.0
            || self.behavior_relationship_trust_threshold > 100.0
            || self.behavior_relationship_tension_threshold > 100.0
            || self.behavior_secondary_score_ratio > 1.0
            || self.behavior_secondary_margin_ratio > 1.0
            || self.behavior_intensity_min > self.behavior_intensity_max
            || self.behavior_intensity_max > 100.0
            || self.projection_recent_event_count == 0 || self.projection_memory_id_max_chars == 0
            || self.max_unseen_model_signals_per_turn == 0
            || self.projection_secondary_output_count == 0
            || self.projection_active_behavior_output_count == 0
            || self.seconds_per_day == 0.0 || self.projection_seconds_per_hour == 0.0
            || self.projection_away_hours_precision == 0.0
            || self.default_relationship_trust > 100.0
            || self.default_relationship_closeness > 100.0
            || self.default_relationship_familiarity > 100.0
            || self.default_relationship_comfort > 100.0
            || self.default_relationship_tension > 100.0
            || self.energy_max != 100.0
            || self.reply_behavior_intensity_divisor <= 0.0
            || self.max_event_detail_chars == 0 || self.max_event_name_chars == 0
            || self.momentum_previous_weight + self.momentum_new_weight != 1.0
            || self.active_emotion_min_score > self.energy_max
            || self.active_emotion_switch_margin > self.energy_max
            || self.reply_emotion_weights.iter().any(|weight| *weight > 1.0)
            || self.learning_max_offset <= 0.0 || self.learning_max_offset > 1.0
            || self.learning_max_step_delta <= 0.0 || self.learning_max_step_delta > self.learning_max_offset
            || self.learning_repetition_threshold == 0
            || !(0.0..=1.0).contains(&self.learning_min_confidence)
            || self.learning_cooldown_seconds < 0.0
            || self.learning_max_history_versions == 0
            || self.learning_max_history_versions > LEARNING_MAX_ALLOWED_HISTORY_VERSIONS
        {
            return Err("emotion policy contains an invalid value or inconsistent bound");
        }
        Ok(self)
    }
}


/// Static value tables used by canonical signal-to-state policy.
pub type SignalValues = &'static [(&'static str, f64)];
pub type SignalEffects = (SignalValues, SignalValues, SignalValues);

pub fn signal_effects(signal: &str) -> Option<SignalEffects> {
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

/// Emotion impulses applied by each explicit feedback category.
pub fn feedback_emotion_effects(category: crate::events::FeedbackCategory) -> &'static [(&'static str, f64)] {
    use crate::events::FeedbackCategory;
    match category {
        FeedbackCategory::DislikedTeasing => &[("guilty", 12.0), ("disappointed", 6.0)],
        FeedbackCategory::LikedTeasing => &[("smug", 14.0), ("teasing", 10.0)],
        FeedbackCategory::LikedSupport => &[("content", 14.0), ("affectionate", 6.0)],
        FeedbackCategory::DislikedFormality => &[("playful", 8.0), ("embarrassed", 6.0)],
        FeedbackCategory::LikedCuriosity => &[("curious", 12.0), ("hopeful", 6.0)],
        FeedbackCategory::AccuracyCorrection => &[("embarrassed", 14.0), ("guilty", 8.0)],
    }
}

/// Behavior impulses attached to an emotion selected for the generated reply.
pub fn reply_behavior_effects(emotion: &str) -> &'static [(&'static str, f64)] {
    match emotion {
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
    }
}

/// Emotion-to-delivery score adjustments. Kept in the policy module so tuning has one owner.
pub fn emotion_bias(emotion: &str, behaviour: &str) -> f64 {
    match (emotion, behaviour) {
        ("protective","protective")=>18.0,("protective","gentle")=>8.0,
        ("calm","gentle")=>10.0,("calm","focused")=>4.0,("calm","balanced")=>6.0,
        ("sad","gentle")=>24.0,("sad","quiet")=>18.0,("sad","protective")=>8.0,
        ("fearful","gentle")=>14.0,("fearful","quiet")=>12.0,("fearful","protective")=>12.0,
        ("angry","assertive")=>16.0,("angry","focused")=>8.0,("angry","tsundere")=>5.0,
        ("annoyed","assertive")=>12.0,("annoyed","teasing")=>4.0,
        ("frustrated","focused")=>16.0,("frustrated","protective")=>10.0,
        ("happy","playful")=>12.0,("happy","affectionate")=>8.0,
        ("excited","playful")=>12.0,("excited","confident")=>8.0,
        ("curious","curious")=>18.0,
        ("shy","affectionate")=>8.0,("shy","quiet")=>8.0,("shy","tsundere")=>10.0,
        ("jealous","tsundere")=>18.0,("jealous","teasing")=>8.0,
        ("flirty","flirty")=>18.0,("flirty","affectionate")=>8.0,("flirty","teasing")=>5.0,
        ("affectionate","affectionate")=>18.0,("affectionate","gentle")=>6.0,
        ("proud","confident")=>18.0,("proud","teasing")=>6.0,
        ("disappointed","quiet")=>10.0,("disappointed","assertive")=>8.0,
        ("relieved","affectionate")=>8.0,("relieved","playful")=>5.0,_=>0.0
    }
}

/// Behavior-history persistence bias.
pub fn behavior_transition_bias(source: &str, target: &str) -> f64 {
    match (source,target) {
        ("playful","playful")=>18.0,("teasing","teasing")=>20.0,
        ("tsundere","tsundere")=>24.0,("sarcastic","teasing")=>8.0,("sarcastic","assertive")=>8.0,
        ("quiet","quiet")=>18.0,("affectionate","affectionate")=>18.0,
        ("clingy","affectionate")=>8.0,("clingy","tsundere")=>5.0,
        ("stubborn","assertive")=>12.0,("sulking","quiet")=>10.0,("sulking","tsundere")=>8.0,
        ("cheerful","playful")=>10.0,("protective","protective")=>18.0,
        ("focused","focused")=>20.0,("flirty","flirty")=>20.0,
        ("flirty","affectionate")=>10.0,("flirty","teasing")=>8.0,
        ("gentle","gentle")=>18.0,("energetic","playful")=>8.0,("energetic","confident")=>5.0,_=>0.0
    }
}

/// Memory-signal-to-delivery score adjustments.
pub fn memory_signal_bias(signal: &str, target: &str) -> f64 {
    match (signal,target) {
        ("down","gentle")=>10.0,("down","protective")=>8.0,
        ("stressed","protective")=>10.0,("stressed","focused")=>8.0,
        ("joke","playful")=>8.0,("joke","teasing")=>5.0,
        ("praise","confident")=>6.0,("praise","affectionate")=>5.0,
        ("flirt","affectionate")=>8.0,("flirt","teasing")=>5.0,
        ("apology","gentle")=>8.0,("apology","affectionate")=>5.0,
        ("jealous","tsundere")=>8.0,("excited","playful")=>8.0,("excited","confident")=>4.0,_=>0.0
    }
}

/// Trait-weighted baseline score for each supported delivery behavior.
pub fn behavior_base_score(name: &str, traits: &std::collections::BTreeMap<String, f64>) -> f64 {
    let value = |key: &str| traits.get(key).copied().unwrap_or(0.0);
    let p=value("playfulness"); let w=value("warmth"); let c=value("curiosity");
    let cf=value("confidence"); let a=value("assertiveness"); let te=value("teasing");
    let e=value("empathy"); let i=value("independence"); let pa=value("patience"); let ca=value("carefulness");
    match name {
        "playful"=>p*20.0,"teasing"=>te*20.0,"gentle"=>e*18.0,
        "protective"=>e*8.0+w*4.0,"focused"=>pa*5.0+ca*3.0,
        "assertive"=>a*18.0,"affectionate"=>w*20.0,"curious"=>c*20.0,
        "quiet"=>4.0,"tsundere"=>i*12.0+te*8.0,"confident"=>cf*20.0,
        "sarcastic"=>te*9.0+a*5.0,"clingy"=>w*9.0+i*2.0,
        "stubborn"=>a*9.0+i*8.0,"sulking"=>i*4.0+e*5.0,
        "cheerful"=>p*10.0+w*6.0,"reserved"=>pa*7.0+ca*7.0,
        "flirty"=>cf*7.0+w*8.0,"energetic"=>p*9.0+cf*7.0,"balanced"=>10.0,_=>0.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_policy_is_valid_and_matches_compatibility_contract() {
        let policy = EmotionPolicy::default().validate().expect("default policy must validate");
        assert_eq!(policy.version, POLICY_VERSION);
        assert_eq!(policy.emotion_half_life_seconds, 22.0 * 60.0);
        assert_eq!(policy.behavior_half_life_seconds, 55.0 * 60.0);
        assert_eq!(policy.energy_recovery_per_second, 0.0032);
        assert_eq!(policy.model_signal_weight, 0.6);
        assert_eq!(policy.reply_intensity, 35.0);
        assert_eq!(policy.active_emotion_hysteresis, 8.0);
        assert_eq!(policy.max_memory_records, 120);
        assert_eq!(policy.max_self_model_evidence, 128);
        assert_eq!(policy.default_initial_emotional_behaviors, DEFAULT_INITIAL_EMOTIONAL_BEHAVIORS);
        assert_eq!(policy.max_unseen_model_signals_per_turn, 2);
        assert_eq!(policy.reply_emotion_weights, REPLY_EMOTION_WEIGHTS);
    }

    #[test]
    fn policy_rejects_non_finite_negative_and_inconsistent_values() {
        let base = EmotionPolicy::default();
        assert!(EmotionPolicy { emotion_half_life_seconds: f64::NAN, ..base }.validate().is_err());
        assert!(EmotionPolicy { behavior_half_life_seconds: 0.0, ..base }.validate().is_err());
        assert!(EmotionPolicy { energy_recovery_per_second: -0.1, ..base }.validate().is_err());
        assert!(EmotionPolicy { model_signal_weight: 1.01, ..base }.validate().is_err());
        assert!(EmotionPolicy { reply_intensity: 100.1, ..base }.validate().is_err());
        assert!(EmotionPolicy { max_event_history: 0, ..base }.validate().is_err());
        assert!(EmotionPolicy { min_decay_rate: 5.0, ..base }.validate().is_err());
        assert!(EmotionPolicy { energy_tired_max: 10, ..base }.validate().is_err());
        assert!(EmotionPolicy { active_emotion_hysteresis: f64::INFINITY, ..base }.validate().is_err());
        assert!(EmotionPolicy { behavior_task_teasing_penalty: f64::NEG_INFINITY, ..base }.validate().is_err());
    }
}
