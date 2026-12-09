//! Canonical default values and bounds for the versioned emotion policy.
use kira_core::PolicyVersion;

pub const POLICY_VERSION: PolicyVersion = PolicyVersion::INITIAL;

// Temporal decay and energy dynamics.
pub const DEFAULT_DECAY_RATE: f64 = REN_DECAY_RATE;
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
pub const BEHAVIOR_RELATIONSHIP_CLOSENESS_THRESHOLD: f64 = 35.0;
pub const BEHAVIOR_RELATIONSHIP_CLOSENESS_WEIGHT: f64 = 0.12;
/// Teasing contributes a small secondary signal to a playful delivery style.
pub const BEHAVIOR_PLAYFUL_TEASING_WEIGHT: f64 = 2.0;
pub const BEHAVIOR_RELATIONSHIP_TRUST_THRESHOLD: f64 = 30.0;
pub const BEHAVIOR_RELATIONSHIP_TRUST_WEIGHT: f64 = 0.18;
pub const BEHAVIOR_RELATIONSHIP_SCORE_TENSION_THRESHOLD: f64 = 40.0;
pub const BEHAVIOR_RELATIONSHIP_TENSION_CAP: f64 = 12.0;
pub const BEHAVIOR_RELATIONSHIP_TENSION_WEIGHT: f64 = 0.22;
pub const BEHAVIOR_COMPONENTS_MAX_COUNT: usize = 3;
pub const BEHAVIOR_INPUT_HISTORY_MAX_COUNT: usize = 5;
pub const BEHAVIOR_MEMORY_CONTEXT_MAX_COUNT: usize = 8;
pub const BEHAVIOR_SERIOUS_GENTLE_BOOST: f64 = 100.0;
pub const BEHAVIOR_SERIOUS_PROTECTIVE_BOOST: f64 = 75.0;
pub const BEHAVIOR_SERIOUS_QUIET_BOOST: f64 = 35.0;
pub const BEHAVIOR_SERIOUS_SUPPRESS_SCORE: f64 = -100.0;
pub const BEHAVIOR_SERIOUS_DEPRIORITIZE_SCORE: f64 = -20.0;
pub const BEHAVIOR_TASK_FOCUSED_BOOST: f64 = 24.0;
pub const BEHAVIOR_TASK_TEASING_PENALTY: f64 = -8.0;
pub const BEHAVIOR_TASK_PLAYFUL_PENALTY: f64 = -6.0;
pub const BEHAVIOR_TASK_FLIRTY_PENALTY: f64 = -10.0;
pub const BEHAVIOR_TASK_SARCASTIC_PENALTY: f64 = -6.0;
pub const BEHAVIOR_LOW_ENERGY_QUIET_BOOST: f64 = 28.0;
pub const BEHAVIOR_LOW_ENERGY_FOCUSED_BOOST: f64 = 8.0;
pub const BEHAVIOR_LOW_ENERGY_PLAYFUL_PENALTY: f64 = -12.0;
pub const BEHAVIOR_LOW_ENERGY_ENERGETIC_PENALTY: f64 = -18.0;
pub const BEHAVIOR_LOW_ENERGY_FLIRTY_PENALTY: f64 = -8.0;
pub const BEHAVIOR_TENSION_GENTLE_BOOST: f64 = 12.0;
pub const BEHAVIOR_TENSION_ASSERTIVE_BOOST: f64 = 8.0;
pub const BEHAVIOR_TENSION_TEASING_PENALTY: f64 = -12.0;
pub const BEHAVIOR_TENSION_CLINGY_PENALTY: f64 = -8.0;
pub const BEHAVIOR_LOW_ENERGY_THRESHOLD: f64 = 25.0;
pub const BEHAVIOR_RELATIONSHIP_TENSION_THRESHOLD: f64 = 55.0;
pub const BEHAVIOR_SECONDARY_MIN_SCORE: f64 = 8.0;
pub const BEHAVIOR_SECONDARY_SCORE_RATIO: f64 = 0.65;
pub const BEHAVIOR_SECONDARY_MARGIN_MIN: f64 = 10.0;
pub const BEHAVIOR_SECONDARY_MARGIN_RATIO: f64 = 0.35;
pub const BEHAVIOR_FOCUSED_EMPATHY_WEIGHT: f64 = 11.0;
pub const BEHAVIOR_MAX_SECONDARY_COUNT: usize = 2;
pub const BEHAVIOR_INTENSITY_MULTIPLIER: f64 = 1.35;
pub const BEHAVIOR_INTENSITY_MIN: f64 = 20.0;
pub const BEHAVIOR_INTENSITY_MAX: f64 = ENERGY_MAX;

// Initiative, momentum and active-emotion stabilization.
pub const INITIATIVE_NEUTRAL_TRAIT_FACTOR: f64 = 0.5;
pub const INITIATIVE_INTENSITY_FACTOR: f64 = 0.25;
pub const INITIATIVE_BEHAVIOR_FACTOR: f64 = 0.6;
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
    ("playful", 15.0),
    ("affectionate", 14.0),
    ("teasing", 8.0),
    ("sarcastic", 6.0),
];
pub const DEFAULT_INITIAL_ENERGY: f64 = 76.0;
pub const PROJECTION_SECONDARY_OUTPUT_COUNT: usize = 2;
pub const PROJECTION_ACTIVE_BEHAVIOR_OUTPUT_COUNT: usize = 3;
pub const SELF_AWARENESS_RECALL_RESULT_LIMIT: usize = 4;
pub const PROJECTION_SECONDS_PER_HOUR: f64 = 3_600.0;
pub const PROJECTION_AWAY_HOURS_PRECISION: f64 = 10.0;

// Emotion-library defaults and deterministic keyword classifier weights.
pub const DEFAULT_EMOTION_PRIORITY: i64 = 20;
pub const DEFAULT_EMOTION_INTENSITY: i64 = 50;
pub const DEFAULT_EMOTION_DURATION_SECONDS: f64 = 6.0;
pub const MIN_EMOTION_DURATION_SECONDS: f64 = 0.2;
pub const DEFAULT_TRANSITION_IN_SECONDS: f64 = 0.35;
pub const MIN_TRANSITION_IN_SECONDS: f64 = 0.03;
pub const DEFAULT_TRANSITION_OUT_SECONDS: f64 = 0.8;
pub const MIN_TRANSITION_OUT_SECONDS: f64 = 0.05;
pub const EMOTION_MIN_HOLD_SECONDS: f64 = 1.6;
pub const EMOTION_PREEMPT_PRIORITY_MARGIN: i64 = 20;
pub const EMOTION_SWITCH_WINDOW_SECONDS: f64 = 10.0;
pub const EMOTION_MAX_SWITCHES: usize = 4;
pub const EMOTION_PENDING_TTL_SECONDS: f64 = 4.0;
pub const EMOTION_MAX_BLEND: usize = 2;
pub const EMOTION_REFRESH_MIX: f64 = 0.6;
pub const EMOTION_MIN_VISIBLE_INTENSITY: i64 = 6;
pub const EMOTION_SPEAKING_FADE_IN_SECONDS: f64 = 0.15;
pub const CLASSIFIER_MIN_KEYWORD_HITS: i64 = 1;
pub const CLASSIFIER_KEYWORD_BASE_SCORE: i64 = 30;
pub const CLASSIFIER_KEYWORD_PER_HIT_SCORE: i64 = 8;
pub const CLASSIFIER_KEYWORD_MAX_SCORE: i64 = 55;
pub const PROMPT_MIN_EMOTION_INTENSITY: i64 = 25;
pub const PROMPT_MAX_BEHAVIOR_ITEMS: usize = 2;
pub const PROMPT_MAX_MEMORY_ITEMS: usize = 4;
pub const MAX_CHARACTER_DISPLAY_NAME_CHARS: usize = 80;

// Character trait baseline and explicit-feedback learning defaults.
pub const DEFAULT_BASELINE_TRAITS: [(&str, f64); 10] = [
    ("playfulness", 0.78),
    ("warmth", 0.76),
    ("curiosity", 0.72),
    ("confidence", 0.78),
    ("assertiveness", 0.62),
    ("teasing", 0.68),
    ("empathy", 0.84),
    ("independence", 0.58),
    ("patience", 0.70),
    ("carefulness", 0.76),
];
pub const LEARNING_LIKED_TEASING: [(&str, f64); 2] = [("teasing", 0.010), ("playfulness", 0.006)];
pub const LEARNING_DISLIKED_TEASING: [(&str, f64); 3] = [
    ("teasing", -0.012),
    ("playfulness", -0.006),
    ("patience", 0.004),
];
pub const LEARNING_LIKED_SUPPORT: [(&str, f64); 2] = [("warmth", 0.008), ("empathy", 0.010)];
pub const LEARNING_DISLIKED_FORMALITY: [(&str, f64); 2] =
    [("warmth", 0.004), ("playfulness", 0.004)];
pub const LEARNING_LIKED_CURIOSITY: [(&str, f64); 1] = [("curiosity", 0.010)];
pub const LEARNING_ACCURACY_CORRECTION: [(&str, f64); 2] =
    [("carefulness", 0.012), ("confidence", -0.004)];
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
pub const MAX_EVIDENCE_ID_CHARS: usize = 96;
pub const MAX_CAPABILITY_NAME_CHARS: usize = 64;
pub const MAX_CAPABILITY_DESCRIPTION_CHARS: usize = 180;
pub const MEMORY_MIN_TOKEN_CHARS: usize = 2;
pub const MEMORY_TOKEN_NGRAM_WINDOW: usize = 3;
pub const MAX_REPLY_EMOTIONS: usize = 3;
pub const MAX_LIBRARY_EVENT_NAME_CHARS: usize = 80;
pub const MAX_LIBRARY_EVENT_DETAIL_CHARS: usize = 180;
pub const MAX_INITIATIVE_DETAIL_CHARS: usize = 64;
pub const MAX_RUNTIME_EVENT_EFFECT: f64 = ENERGY_MAX;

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
pub const MEMORY_MAX_IMPACT: f64 = ENERGY_MAX;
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
pub const PROJECTION_DEFAULT_ENERGY: f64 = DEFAULT_INITIAL_ENERGY;
pub const ENERGY_EXHAUSTED_MAX: i64 = 15;
pub const ENERGY_TIRED_MAX: i64 = 35;
pub const ENERGY_LOW_MAX: i64 = 55;
pub const ENERGY_NORMAL_MAX: i64 = 74;
pub const ENERGY_ACTIVE_MAX: i64 = 90;
pub const AWAY_HOURS_THRESHOLD_SECONDS: f64 = 6.0 * 3_600.0;
pub const UNKNOWN_INTERACTION_AGE_SECONDS: f64 = 1.0e9;
pub const PROJECTION_RECENT_EVENT_COUNT: usize = 12;
pub const PROJECTION_MEMORY_ID_MAX_CHARS: usize = 64;
