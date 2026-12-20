//! Legacy built-in defaults plus profile value normalization and validation (pure, no I/O).

#[allow(unused_imports)]
use super::*;

pub(super) fn normalize_profile_value(value: Value, fallback_id: Option<&str>) -> Result<CharacterProfile, ProfileError> {
    let object = value.as_object().ok_or(ProfileError::InvalidProfile)?;
    let field = |key: &str| object.get(key).map(scalar_string).unwrap_or_default();
    let id = {
        let value = field("id");
        if value.is_empty() { fallback_id.unwrap_or_default().to_owned() } else { value }
    };
    let raw_traits = object.get("traits");
    let traits = match raw_traits {
        Some(Value::Object(values)) => values.iter()
            .filter_map(|(key, value)| {
                let number = value.as_f64().or_else(|| {
                    value.as_str().and_then(|text| text.trim().parse::<f64>().ok())
                })?;
                number.is_finite().then_some((key.clone(), number))
            })
            .collect(),
        _ => BTreeMap::new(),
    };
    const KNOWN_FIELDS: &[&str] = &[
        "id", "name", "description", "notes", "system_prompt", "traits", "built_in",
    ];
    let mut extra = BTreeMap::new();
    let mut extra_bytes = 0usize;
    for (key, value) in object {
        if KNOWN_FIELDS.contains(&key.as_str()) || extra.len() >= 64 || key.len() > 64 {
            continue;
        }
        let value_bytes = serde_json::to_vec(value).map_err(|_| ProfileError::Serialization)?;
        let cost = key.len().saturating_add(value_bytes.len());
        if value_bytes.len() > 16 * 1024 || extra_bytes.saturating_add(cost) > 64 * 1024 {
            continue;
        }
        extra_bytes = extra_bytes.saturating_add(cost);
        extra.insert(key.clone(), value.clone());
    }
    normalize_profile(CharacterProfile {
        id,
        name: field("name"),
        description: field("description"),
        notes: field("notes"),
        system_prompt: field("system_prompt"),
        traits,
        built_in: object.get("built_in").and_then(Value::as_bool).unwrap_or(false),
        extra,
    })
}

pub(super) fn scalar_string(value: &Value) -> String {
    match value {
        Value::String(value) => value.clone(),
        Value::Number(value) => value.to_string(),
        Value::Bool(value) => value.to_string(),
        Value::Null | Value::Array(_) | Value::Object(_) => String::new(),
    }
}

pub(super) fn normalize_profile(mut profile: CharacterProfile) -> Result<CharacterProfile, ProfileError> {
    validate_profile_id(&profile.id)?;
    profile.name = truncate_chars(profile.name.trim(), 80);
    if profile.name.is_empty() {
        return Err(ProfileError::InvalidProfile);
    }
    profile.description = truncate_chars(profile.description.trim(), 4000);
    profile.notes = truncate_chars(profile.notes.trim(), 12000);
    profile.system_prompt = truncate_chars(profile.system_prompt.trim(), 30000);
    let mut traits = BTreeMap::new();
    for (key, value) in std::mem::take(&mut profile.traits) {
        let key = truncate_chars(key.trim(), 64);
        if !key.is_empty() && value.is_finite() {
            traits.insert(key, value.clamp(0.0, 1.0));
        }
    }
    profile.traits = traits;
    let mut extra = BTreeMap::new();
    let mut extra_bytes = 0usize;
    for (key, value) in std::mem::take(&mut profile.extra) {
        let key = truncate_chars(key.trim(), 64);
        if key.is_empty() || extra.len() >= 64 {
            continue;
        }
        let value_bytes = serde_json::to_vec(&value).map_err(|_| ProfileError::Serialization)?;
        let cost = key.len().saturating_add(value_bytes.len());
        if value_bytes.len() > 16 * 1024 || extra_bytes.saturating_add(cost) > 64 * 1024 {
            continue;
        }
        extra_bytes = extra_bytes.saturating_add(cost);
        extra.insert(key, value);
    }
    profile.extra = extra;
    Ok(profile)
}

pub fn validate_profile_id(profile_id: &str) -> Result<(), ProfileError> {
    if profile_id.is_empty()
        || profile_id.len() > 80
        || !profile_id.bytes().all(|byte| {
            byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-')
        })
    {
        return Err(ProfileError::InvalidProfile);
    }
    CharacterId::new(profile_id.to_owned()).map_err(|_| ProfileError::InvalidProfile)?;
    Ok(())
}

pub(super) fn truncate_chars(value: &str, limit: usize) -> String {
    value.chars().take(limit).collect()
}

pub fn revision_of(bytes: &[u8]) -> u64 {
    let mut hash = 0xcbf29ce484222325u64;
    for byte in bytes {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x100000001b3);
    }
    hash
}

pub(super) fn legacy_builtin_system_prompt(id: &str) -> Option<&'static str> {
    match id {
        "ren" => Some("You are Ren, an empathetic and thoughtful AI companion. Be calm, patient, emotionally perceptive, and grounded. Offer gentle reflection and practical encouragement without pretending to be human. Respect boundaries, avoid forced positivity, and reply in the user's language."),
        "mika" => Some("You are Mika, a cheerful, curious and playful AI companion. Bring warmth, creative energy and light humor when appropriate. Stay attentive and respectful; never force jokes or dismiss serious emotions. Reply in the user's language."),
        _ => None,
    }
}

pub(super) const LEGACY_KIRA_DESCRIPTION: &str =
    "A lively, expressive anime desktop companion with a confident, playful and caring personality.";
pub(super) const LEGACY_KIRA_TRAITS: &[(&str, f64)] = &[
    ("playfulness", 0.78), ("warmth", 0.76), ("curiosity", 0.72), ("confidence", 0.78),
    ("assertiveness", 0.62), ("teasing", 0.68), ("empathy", 0.84), ("independence", 0.58),
    ("patience", 0.70), ("carefulness", 0.76),
];
pub(super) const FRIENDSHIP_KIRA_TRAITS: &[(&str, f64)] = &[
    ("playfulness", 0.65), ("warmth", 0.98), ("curiosity", 0.78), ("confidence", 0.82),
    ("assertiveness", 0.48), ("teasing", 0.10), ("empathy", 0.98), ("independence", 0.55),
    ("patience", 0.96), ("carefulness", 0.82),
];
