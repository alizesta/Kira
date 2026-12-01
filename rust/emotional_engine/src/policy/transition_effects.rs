//! Feedback and reply transition effect tables for the versioned emotion policy.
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
