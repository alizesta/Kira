//! Deterministic behavior scoring tables for the versioned emotion policy.
pub fn emotion_bias(emotion: &str, behaviour: &str) -> f64 {
    match (emotion, behaviour) {
        ("protective", "protective") => 18.0,
        ("protective", "gentle") => 8.0,
        ("calm", "gentle") => 10.0,
        ("calm", "focused") => 4.0,
        ("calm", "balanced") => 6.0,
        ("sad", "gentle") => 24.0,
        ("sad", "quiet") => 18.0,
        ("sad", "protective") => 8.0,
        ("fearful", "gentle") => 14.0,
        ("fearful", "quiet") => 12.0,
        ("fearful", "protective") => 12.0,
        ("angry", "assertive") => 16.0,
        ("angry", "focused") => 8.0,
        ("angry", "tsundere") => 5.0,
        ("annoyed", "assertive") => 12.0,
        ("annoyed", "teasing") => 4.0,
        ("frustrated", "focused") => 16.0,
        ("frustrated", "protective") => 10.0,
        ("happy", "playful") => 12.0,
        ("happy", "affectionate") => 8.0,
        ("excited", "playful") => 12.0,
        ("excited", "confident") => 8.0,
        ("curious", "curious") => 18.0,
        ("shy", "affectionate") => 8.0,
        ("shy", "quiet") => 8.0,
        ("shy", "tsundere") => 10.0,
        ("jealous", "tsundere") => 18.0,
        ("jealous", "teasing") => 8.0,
        ("flirty", "flirty") => 18.0,
        ("flirty", "affectionate") => 8.0,
        ("flirty", "teasing") => 5.0,
        ("affectionate", "affectionate") => 18.0,
        ("affectionate", "gentle") => 6.0,
        ("proud", "confident") => 18.0,
        ("proud", "teasing") => 6.0,
        ("disappointed", "quiet") => 10.0,
        ("disappointed", "assertive") => 8.0,
        ("relieved", "affectionate") => 8.0,
        ("relieved", "playful") => 5.0,
        _ => 0.0,
    }
}

/// Behavior-history persistence bias.
pub fn behavior_transition_bias(source: &str, target: &str) -> f64 {
    match (source, target) {
        ("playful", "playful") => 18.0,
        ("teasing", "teasing") => 20.0,
        ("tsundere", "tsundere") => 24.0,
        ("sarcastic", "teasing") => 8.0,
        ("sarcastic", "assertive") => 8.0,
        ("quiet", "quiet") => 18.0,
        ("affectionate", "affectionate") => 18.0,
        ("clingy", "affectionate") => 8.0,
        ("clingy", "tsundere") => 5.0,
        ("stubborn", "assertive") => 12.0,
        ("sulking", "quiet") => 10.0,
        ("sulking", "tsundere") => 8.0,
        ("cheerful", "playful") => 10.0,
        ("protective", "protective") => 18.0,
        ("focused", "focused") => 20.0,
        ("flirty", "flirty") => 20.0,
        ("flirty", "affectionate") => 10.0,
        ("flirty", "teasing") => 8.0,
        ("gentle", "gentle") => 18.0,
        ("energetic", "playful") => 8.0,
        ("energetic", "confident") => 5.0,
        _ => 0.0,
    }
}

/// Memory-signal-to-delivery score adjustments.
pub fn memory_signal_bias(signal: &str, target: &str) -> f64 {
    match (signal, target) {
        ("down", "gentle") => 10.0,
        ("down", "protective") => 8.0,
        ("stressed", "protective") => 10.0,
        ("stressed", "focused") => 8.0,
        ("joke", "playful") => 8.0,
        ("joke", "teasing") => 5.0,
        ("praise", "confident") => 6.0,
        ("praise", "affectionate") => 5.0,
        ("flirt", "affectionate") => 8.0,
        ("flirt", "teasing") => 5.0,
        ("apology", "gentle") => 8.0,
        ("apology", "affectionate") => 5.0,
        ("jealous", "tsundere") => 8.0,
        ("excited", "playful") => 8.0,
        ("excited", "confident") => 4.0,
        _ => 0.0,
    }
}

/// Trait-weighted baseline score for each supported delivery behavior.
pub fn behavior_base_score(name: &str, traits: &std::collections::BTreeMap<String, f64>) -> f64 {
    let value = |key: &str| traits.get(key).copied().unwrap_or(0.0);
    let p = value("playfulness");
    let w = value("warmth");
    let c = value("curiosity");
    let cf = value("confidence");
    let a = value("assertiveness");
    let te = value("teasing");
    let e = value("empathy");
    let i = value("independence");
    let pa = value("patience");
    let ca = value("carefulness");
    match name {
        "playful" => p * 20.0 + te * te * crate::policy::BEHAVIOR_PLAYFUL_TEASING_WEIGHT,
        "teasing" => te * 20.0,
        "gentle" => e * 18.0,
        "protective" => e * 8.0 + w * 4.0,
        "focused" => pa * 5.0 + ca * 3.0 + e * crate::policy::BEHAVIOR_FOCUSED_EMPATHY_WEIGHT,
        "assertive" => a * 18.0,
        "affectionate" => w * 20.0,
        "curious" => c * 20.0,
        "quiet" => 4.0,
        "tsundere" => i * 12.0 + te * 8.0,
        "confident" => cf * 20.0,
        "sarcastic" => te * 9.0 + a * 5.0,
        "clingy" => w * 9.0 + i * 2.0,
        "stubborn" => a * 9.0 + i * 8.0,
        "sulking" => i * 4.0 + e * 5.0,
        "cheerful" => p * 10.0 + w * 6.0,
        "reserved" => pa * 7.0 + ca * 7.0,
        "flirty" => cf * 7.0 + w * 8.0,
        "energetic" => p * 9.0 + cf * 7.0,
        "balanced" => 10.0,
        _ => 0.0,
    }
}
