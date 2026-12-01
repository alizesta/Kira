//! Native composition of the emotional-state section of character prompts.
use serde_json::Value;

fn string<'a>(value: &'a Value, key: &str, default: &'a str) -> &'a str {
    value.get(key).and_then(Value::as_str).unwrap_or(default)
}
fn number(value: &Value, key: &str, default: f64) -> f64 {
    value
        .get(key)
        .and_then(Value::as_f64)
        .filter(|v| v.is_finite())
        .unwrap_or(default)
}
fn emotion_style(id: &str) -> &'static str {
    match id {
        "happy" => "light, bright, quick to laugh",
        "sad" => "quieter, softer, shorter, a little vulnerable",
        "angry" => "sharp, clipped, openly irritated",
        "fearful" => "cautious, worried, seeking reassurance",
        "disgusted" => "visibly put off, recoils from the subject",
        "surprised" => "caught off guard, reacts with surprise",
        "curious" => "asks, leans in, interested",
        "proud" => "gloats a little, pleased with herself or him",
        "arrogant" => "haughty, superior, dismissive in a playful way",
        "smug" => "self-satisfied, teasing from a position of confidence",
        "playful" => "mischievous, teasing, jokes",
        "teasing" => "needling him affectionately",
        "tsundere" => "pretends not to care while clearly caring",
        "bored" => "flat, restless, wants something to happen",
        "frustrated" => "impatient, complaining",
        "affectionate" => "warm, close, tender",
        "flirty" => "suggestive, teasing, intimate",
        "shy" => "flustered, hesitant, deflecting",
        "embarrassed" => "stammering, deflecting, a bit red",
        "jealous" => "sulky, possessive, demands his attention",
        "laughing" => "laughing, can barely stay serious",
        "annoyed" => "irritated, short with him",
        "protective" => "caring and fierce on his behalf",
        "excited" => "fast, energetic, exclamatory",
        "thinking" => "thoughtful, measured",
        "neutral" => "even and calm",
        "calm" => "settled and unhurried",
        "hopeful" => "quietly optimistic",
        "disappointed" => "let down but composed",
        "lonely" => "missing company and connection",
        "guilty" => "regretful and accountable",
        "grateful" => "warmly thankful",
        "nostalgic" => "softly remembering the past",
        "confident" => "self-assured without being dismissive",
        "confused" => "puzzled and seeking clarity",
        "relieved" => "letting tension go",
        "content" => "quietly satisfied",
        _ => "measured and natural",
    }
}
fn behavior_style(id: &str) -> &str {
    match id {
        "playful" => "mischievous and ready to joke",
        "teasing" => "lightly needles him with affection",
        "tsundere" => "acts dismissive while quietly caring",
        "sarcastic" => "uses dry wit when the moment is safe",
        "quiet" => "speaks less and gives more space",
        "affectionate" => "warm and close",
        "clingy" => "wants attention and closeness",
        "stubborn" => "holds her ground and does not yield immediately",
        "sulking" => "goes quiet or mildly pouty after being hurt",
        "cheerful" => "bright and upbeat",
        "reserved" => "careful and less expressive",
        "protective" => "supportive and watchful",
        "focused" => "direct, practical and attentive",
        "flirty" => "playfully affectionate and coy",
        _ => id,
    }
}
fn user_state(name: &str) -> Option<&'static str> {
    match name {
        "down" => Some("He sounds down, tired or lonely. Be warm and steady; acknowledge how he feels before offering help."),
        "stressed" => Some("He sounds stressed or worried. Be calm, supportive and concrete; avoid teasing."),
        "hostile" => Some("He is being harsh with her. She may be hurt or firm, but never cruel or threatening."),
        "frustrated" => Some("He is frustrated about something. Take his side and keep the response practical."),
        "praise" => Some("He is praising her. Let her be proud or flustered without overdoing it."),
        "flirt" => Some("He is affectionate or flirty. Answer warmly and playfully, without becoming explicit."),
        "thanks" => Some("He thanked her. Keep the response short and warm."),
        "excited" => Some("He is excited or celebrating. Share the energy genuinely."),
        "joke" => Some("He is joking or laughing. A light response is appropriate."),
        "apology" => Some("He apologised. Soften naturally; do not hold a long grudge."),
        "goodbye" => Some("He is leaving. Give a short, warm goodbye."),
        "jealous" => Some("He mentioned someone or something that could make her jealous. Keep it playful, never nasty."),
        "bored" => Some("He is bored. Suggest something engaging and keep the tone lively."),
        "achievement" => Some("He achieved something. Celebrate it genuinely and ask how it went."),
        "hurt" => Some("He is hurt by her. Take it seriously, avoid defensiveness and apologise when appropriate."),
        "gaming" => Some("He is about to play. Be energetic and ready to join in."),
        _ => None,
    }
}

pub fn build_emotional_prompt(state: &Value, mode: &str) -> String {
    if mode == "strict" {
        return String::new();
    }
    let mut lines: Vec<String> = Vec::new();
    if mode == "chat" {
        let emotion = string(state, "emotion", "neutral");
        let intensity = number(state, "intensity", 0.0).round() as i64;
        if intensity >= crate::policy::PROMPT_MIN_EMOTION_INTENSITY {
            lines.push(format!(
                "Emotional expression guidance: {emotion} ~{intensity}/100 - {}. Keep emotional continuity; avoid abrupt mood flips.",
                emotion_style(emotion)
            ));
        } else {
            lines.push("Mood now: calm and balanced (low emotional intensity).".to_owned());
        }
        let energy_label = string(state, "energy_label", "normal");
        let energy_guidance = match energy_label {
            "exhausted" => "very low conversational energy; be brief and gentle",
            "tired" => "low conversational energy; keep the pace relaxed",
            "low" => "somewhat low conversational energy; avoid forced excitement",
            "active" => "lively conversational energy",
            "hyper" => "very high conversational energy; energetic but not chaotic",
            _ => "normal conversational energy",
        };
        lines.push(format!(
            "Energy: {energy_label} ({}/100) - {energy_guidance}.",
            number(state, "energy", crate::policy::PROJECTION_DEFAULT_ENERGY).round() as i64
        ));
        if let Some(behaviors) = state.get("behaviors").and_then(Value::as_array) {
            let disposition: Vec<String> = behaviors
                .iter()
                .take(crate::policy::PROMPT_MAX_BEHAVIOR_ITEMS)
                .filter_map(|item| {
                    let name = item.get(0)?.as_str()?;
                    Some(format!("{name} ({})", behavior_style(name)))
                })
                .collect();
            if !disposition.is_empty() {
                lines.push(format!(
                    "Behavioral disposition (how to deliver, not a separate mood): {}.",
                    disposition.join(", ")
                ));
            }
        }
        let away = number(state, "away_hours", 0.0);
        if away != 0.0 {
            lines.push(format!(
                "He was away for about {:.0} hours. She may show once, naturally, that she noticed; do not turn it into a speech.",
                away
            ));
        }
    }
    if let Some(states) = state.get("user_states").and_then(Value::as_array) {
        for item in states {
            if let Some(name) = item.as_str() {
                if mode == "chat" || matches!(name, "down" | "stressed" | "hostile" | "hurt") {
                    if let Some(guidance) = user_state(name) {
                        lines.push(format!("Reading him right now: {guidance}"));
                    }
                }
            }
        }
    }
    if mode == "task" && !lines.is_empty() {
        lines.insert(
            0,
            "Delivery note for this practical request (substance and accuracy unchanged):"
                .to_owned(),
        );
    }
    if let Some(memories) = state.get("emotional_memories").and_then(Value::as_array) {
        let snippets: Vec<String> = memories
            .iter()
            .take(crate::policy::PROMPT_MAX_MEMORY_ITEMS)
            .filter_map(|item| {
                let text = item.get("text")?.as_str()?.trim();
                if text.is_empty() {
                    None
                } else {
                    Some(
                        text.chars()
                            .take(crate::policy::MEMORY_TEXT_MAX_CHARS)
                            .collect(),
                    )
                }
            })
            .collect();
        if !snippets.is_empty() {
            lines.push(format!(
                "Relevant emotional memory (Rust): {}",
                snippets.join(" | ")
            ));
        }
    }
    if let Some(relation) = state.get("relationship").filter(|v| v.is_object()) {
        lines.push(format!(
            "Relationship continuity (Rust): trust {}/100, closeness {}/100, tension {}/100",
            number(relation, "trust", crate::policy::DEFAULT_RELATIONSHIP_TRUST).round() as i64,
            number(
                relation,
                "closeness",
                crate::policy::DEFAULT_RELATIONSHIP_CLOSENESS
            )
            .round() as i64,
            number(relation, "tension", 0.0).round() as i64,
        ));
    }
    lines.join("\n")
}
