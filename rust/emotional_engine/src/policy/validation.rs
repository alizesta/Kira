//! Validation for the complete versioned emotion policy aggregate.
use super::*;

fn registered_scoring_tables_are_valid() -> bool {
    const SIGNALS: &[&str] = &[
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
    const BEHAVIORS: &[&str] = &[
        "playful",
        "teasing",
        "gentle",
        "protective",
        "focused",
        "assertive",
        "affectionate",
        "curious",
        "quiet",
        "tsundere",
        "confident",
        "sarcastic",
        "clingy",
        "stubborn",
        "sulking",
        "cheerful",
        "reserved",
        "flirty",
        "energetic",
        "balanced",
    ];
    const EMOTIONS: &[&str] = &[
        "protective",
        "calm",
        "sad",
        "fearful",
        "angry",
        "annoyed",
        "frustrated",
        "happy",
        "excited",
        "curious",
        "shy",
        "jealous",
        "flirty",
        "affectionate",
        "proud",
        "disappointed",
        "relieved",
        "neutral",
        "surprised",
        "thinking",
        "hopeful",
        "guilty",
        "grateful",
        "nostalgic",
        "content",
        "smug",
        "laughing",
        "disgusted",
        "embarrassed",
    ];
    for signal in SIGNALS {
        let Some((emotions, behaviors, suppressions)) = signal_effects(signal) else {
            return false;
        };
        if emotions
            .iter()
            .chain(behaviors)
            .chain(suppressions)
            .any(|(_, value)| !value.is_finite() || value.abs() > ENERGY_MAX)
        {
            return false;
        }
    }
    let categories = [
        crate::events::FeedbackCategory::DislikedTeasing,
        crate::events::FeedbackCategory::LikedTeasing,
        crate::events::FeedbackCategory::LikedSupport,
        crate::events::FeedbackCategory::DislikedFormality,
        crate::events::FeedbackCategory::LikedCuriosity,
        crate::events::FeedbackCategory::AccuracyCorrection,
    ];
    if categories.iter().any(|category| {
        feedback_emotion_effects(*category)
            .iter()
            .any(|(_, value)| !value.is_finite() || value.abs() > ENERGY_MAX)
    }) {
        return false;
    }
    for emotion in EMOTIONS {
        if reply_behavior_effects(emotion)
            .iter()
            .any(|(_, value)| !value.is_finite() || value.abs() > ENERGY_MAX)
        {
            return false;
        }
        for behavior in BEHAVIORS {
            if !emotion_bias(emotion, behavior).is_finite()
                || !behavior_transition_bias(emotion, behavior).is_finite()
                || !memory_signal_bias(emotion, behavior).is_finite()
            {
                return false;
            }
        }
    }
    let baseline: std::collections::BTreeMap<String, f64> = DEFAULT_BASELINE_TRAITS
        .iter()
        .map(|(name, value)| ((*name).to_owned(), *value))
        .collect();
    BEHAVIORS
        .iter()
        .all(|behavior| behavior_base_score(behavior, &baseline).is_finite())
}

impl EmotionPolicy {
    /// Validate every numeric tuning value and every ordered/capacity constraint.
    pub fn validate(self) -> Result<Self, &'static str> {
        let numeric_values = [
            self.emotion_half_life_seconds,
            self.behavior_half_life_seconds,
            self.energy_recovery_per_second,
            self.model_signal_weight,
            self.reply_intensity,
            self.active_emotion_hysteresis,
            self.kira_decay_rate,
            self.ren_decay_rate,
            self.mika_decay_rate,
            self.min_decay_rate,
            self.max_decay_rate,
            self.default_decay_rate,
            self.default_user_message_energy_cost,
            self.default_reply_energy_cost,
            self.relationship_tension_recovery_per_day,
            self.wait_after_seconds,
            self.away_after_seconds,
            self.very_long_away_seconds,
            self.memory_reinforcement_impact,
            self.memory_max_impact,
            self.memory_recall_impact_weight,
            self.memory_recall_recency_base,
            self.memory_recall_recency_half_life_seconds,
            self.memory_recall_signal_bonus,
            self.memory_recall_token_overlap_bonus,
            self.memory_recall_threshold,
            self.max_runtime_event_effect,
            self.reply_memory_min_intensity,
            self.reply_memory_impact_factor,
            self.min_visible_emotion_intensity,
            self.projection_secondary_emotion_min,
            self.projection_active_behavior_min,
            self.projection_default_emotion_intensity,
            self.projection_default_energy,
            self.learning_max_offset,
            self.learning_max_step_delta,
            self.learning_min_confidence,
            self.learning_cooldown_seconds,
            self.relationship_thanks_closeness,
            self.relationship_thanks_comfort,
            self.relationship_apology_trust,
            self.relationship_hostile_tension,
            self.relationship_familiarity_per_message,
            self.relationship_reply_closeness,
            self.relationship_liked_feedback_comfort,
            self.relationship_liked_feedback_trust,
            self.relationship_disliked_teasing_comfort,
            self.relationship_disliked_teasing_trust,
            self.behavior_low_energy_threshold,
            self.behavior_relationship_tension_threshold,
            self.behavior_relationship_score_tension_threshold,
            self.behavior_secondary_min_score,
            self.behavior_secondary_score_ratio,
            self.behavior_secondary_margin_min,
            self.behavior_secondary_margin_ratio,
            self.behavior_intensity_multiplier,
            self.behavior_intensity_min,
            self.behavior_intensity_max,
            self.behavior_relationship_closeness_weight,
            self.behavior_relationship_trust_weight,
            self.behavior_relationship_tension_weight,
            self.away_hours_threshold_seconds,
            self.unknown_interaction_age_seconds,
            self.memory_candidate_down_stressed_impact,
            self.memory_candidate_excited_apology_goodbye_impact,
            self.default_relationship_trust,
            self.default_relationship_closeness,
            self.default_relationship_familiarity,
            self.default_relationship_comfort,
            self.default_relationship_tension,
            self.seconds_per_day,
            self.default_initial_energy,
            self.projection_seconds_per_hour,
            self.projection_away_hours_precision,
            self.default_emotion_duration_seconds,
            self.min_emotion_duration_seconds,
            self.default_transition_in_seconds,
            self.min_transition_in_seconds,
            self.default_transition_out_seconds,
            self.min_transition_out_seconds,
            self.emotion_min_hold_seconds,
            self.emotion_switch_window_seconds,
            self.emotion_pending_ttl_seconds,
            self.emotion_refresh_mix,
            self.emotion_speaking_fade_in_seconds,
            self.energy_max,
            self.min_emotion_momentum,
            self.absence_affection_boost,
            self.absence_lonely_boost,
            self.absence_clingy_boost,
            self.very_long_absence_nostalgic_boost,
            self.waiting_bored_boost,
            self.default_classifier_confidence,
            self.reply_behavior_intensity_divisor,
            self.initiative_neutral_trait_factor,
            self.initiative_intensity_factor,
            self.initiative_behavior_factor,
            self.momentum_previous_weight,
            self.momentum_new_weight,
            self.active_emotion_min_score,
            self.active_emotion_switch_margin,
            self.reply_emotion_weights[0],
            self.reply_emotion_weights[1],
            self.reply_emotion_weights[2],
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
        let signed_relationship_impulses = [
            self.relationship_apology_tension,
            self.relationship_hostile_comfort,
            self.relationship_disliked_teasing_tension,
            self.relationship_accuracy_correction_trust,
        ];
        let baseline_traits_valid = self
            .default_baseline_traits
            .iter()
            .all(|(_, value)| value.is_finite() && (0.0..=1.0).contains(value));
        let learning_rules_valid = self
            .learning_liked_teasing
            .iter()
            .chain(self.learning_disliked_teasing.iter())
            .chain(self.learning_liked_support.iter())
            .chain(self.learning_disliked_formality.iter())
            .chain(self.learning_liked_curiosity.iter())
            .chain(self.learning_accuracy_correction.iter())
            .all(|(_, delta)| delta.is_finite() && delta.abs() <= self.learning_max_step_delta);
        let initial_behavior_defaults_valid = self
            .default_initial_emotional_behaviors
            .iter()
            .all(|(_, value)| value.is_finite() && (0.0..=100.0).contains(value));
        if !baseline_traits_valid
            || !learning_rules_valid
            || signed_relationship_impulses
                .iter()
                .any(|value| !value.is_finite())
            || !initial_behavior_defaults_valid
            || !registered_scoring_tables_are_valid()
            || behavior_score_modifiers
                .iter()
                .any(|value| !value.is_finite())
            || numeric_values
                .iter()
                .any(|value| !value.is_finite() || *value < 0.0)
            || self.emotion_half_life_seconds == 0.0
            || self.behavior_half_life_seconds == 0.0
            || self.memory_recall_recency_half_life_seconds == 0.0
            || self.model_signal_weight > 1.0
            || self.reply_intensity > 100.0
            || self.min_decay_rate == 0.0
            || self.default_decay_rate < self.min_decay_rate
            || self.default_decay_rate > self.max_decay_rate
            || self.min_decay_rate > self.max_decay_rate
            || [
                self.kira_decay_rate,
                self.ren_decay_rate,
                self.mika_decay_rate,
            ]
            .iter()
            .any(|rate| *rate < self.min_decay_rate || *rate > self.max_decay_rate)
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
            || [
                self.energy_exhausted_max,
                self.energy_tired_max,
                self.energy_low_max,
                self.energy_normal_max,
                self.energy_active_max,
            ]
            .iter()
            .any(|bound| *bound < 0 || *bound > 100)
            || self.min_event_history == 0
            || self.max_event_history < self.min_event_history
            || self.energy_exhausted_max > self.energy_tired_max
            || self.energy_tired_max > self.energy_low_max
            || self.energy_low_max > self.energy_normal_max
            || self.energy_normal_max > self.energy_active_max
            || self.max_processed_event_ids == 0
            || self.max_event_id_chars == 0
            || self.max_character_id_chars == 0
            || self.max_event_signals == 0
            || self.max_memory_id_chars == 0
            || self.max_reply_emotions == 0
            || self.max_evidence_id_chars == 0
            || self.max_capability_name_chars == 0
            || self.max_capability_description_chars == 0
            || self.memory_min_token_chars == 0
            || self.memory_token_ngram_window == 0
            || self.default_emotion_priority < 0
            || !(0..=100).contains(&self.default_emotion_intensity)
            || self.default_emotion_duration_seconds == 0.0
            || self.min_emotion_duration_seconds == 0.0
            || self.default_transition_in_seconds < self.min_transition_in_seconds
            || self.min_transition_in_seconds == 0.0
            || self.default_transition_out_seconds < self.min_transition_out_seconds
            || self.min_transition_out_seconds == 0.0
            || self.emotion_min_hold_seconds == 0.0
            || self.emotion_preempt_priority_margin < 0
            || self.emotion_switch_window_seconds == 0.0
            || self.emotion_max_switches == 0
            || self.emotion_pending_ttl_seconds == 0.0
            || self.emotion_max_blend == 0
            || self.emotion_refresh_mix > 1.0
            || !(0..=100).contains(&self.emotion_min_visible_intensity)
            || self.classifier_min_keyword_hits <= 0
            || self.classifier_keyword_base_score < 0
            || self.classifier_keyword_per_hit_score < 0
            || self.classifier_keyword_max_score < self.classifier_keyword_base_score
            || !(0..=100).contains(&self.prompt_min_emotion_intensity)
            || self.prompt_max_behavior_items == 0
            || self.prompt_max_memory_items == 0
            || self.max_character_display_name_chars == 0
            || self.max_library_event_name_chars == 0
            || self.max_library_event_detail_chars == 0
            || self.max_initiative_detail_chars == 0
            || self.max_runtime_event_effect == 0.0
            || self.reply_memory_min_intensity > 100.0
            || self.reply_memory_impact_factor > 1.0
            || self.max_memory_records == 0
            || self.interaction_memory_ttl_seconds <= 0
            || self.character_emotion_memory_ttl_seconds <= 0
            || self.memory_text_max_chars == 0
            || self.max_self_model_evidence == 0
            || self.max_capability_estimates == 0
            || self.max_capability_limits == 0
            || self.max_evidence_references == 0
            || self.max_reflection_ttl_seconds <= 0
            || self.max_tool_observations == 0
            || self.max_reflection_hint_chars == 0
            || self.reflection_cooldown_seconds < 0
            || self.reflection_window_seconds <= 0
            || self.max_reflections_per_window == 0
            || self.max_reflection_evidence_references == 0
            || self.behavior_max_secondary_count == 0
            || self.behavior_relationship_closeness_threshold == 0.0
            || self.behavior_relationship_trust_threshold == 0.0
            || self.behavior_relationship_tension_threshold == 0.0
            || self.behavior_relationship_score_tension_threshold == 0.0
            || self.behavior_relationship_tension_cap == 0.0
            || self.behavior_components_max_count == 0
            || self.behavior_input_history_max_count == 0
            || self.behavior_memory_context_max_count == 0
            || self.behavior_relationship_closeness_threshold > 100.0
            || self.behavior_relationship_trust_threshold > 100.0
            || self.behavior_relationship_tension_threshold > 100.0
            || self.behavior_relationship_score_tension_threshold > 100.0
            || self.behavior_secondary_score_ratio > 1.0
            || self.behavior_secondary_margin_ratio > 1.0
            || self.behavior_intensity_min > self.behavior_intensity_max
            || self.behavior_intensity_max > 100.0
            || self.projection_recent_event_count == 0
            || self.projection_memory_id_max_chars == 0
            || self.max_unseen_model_signals_per_turn == 0
            || self.projection_secondary_output_count == 0
            || self.projection_active_behavior_output_count == 0
            || self.self_awareness_recall_result_limit == 0
            || self.seconds_per_day == 0.0
            || self.projection_seconds_per_hour == 0.0
            || self.projection_away_hours_precision == 0.0
            || self.default_relationship_trust > 100.0
            || self.default_relationship_closeness > 100.0
            || self.default_relationship_familiarity > 100.0
            || self.default_relationship_comfort > 100.0
            || self.default_relationship_tension > 100.0
            || self.energy_max != 100.0
            || self.reply_behavior_intensity_divisor <= 0.0
            || self.momentum_previous_weight + self.momentum_new_weight != 1.0
            || self.active_emotion_min_score > self.energy_max
            || self.active_emotion_switch_margin > self.energy_max
            || self
                .reply_emotion_weights
                .iter()
                .any(|weight| *weight > 1.0)
            || self.learning_max_offset <= 0.0
            || self.learning_max_offset > 1.0
            || self.learning_max_step_delta <= 0.0
            || self.learning_max_step_delta > self.learning_max_offset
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
