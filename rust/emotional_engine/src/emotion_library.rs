//! Native validation and canonical name resolution for emotion-library documents.
use serde_json::Value;

fn name_key(value: &str) -> String {
    value
        .trim()
        .to_lowercase()
        .chars()
        .map(|ch| if ch == '-' || ch == ' ' { '_' } else { ch })
        .collect()
}

pub fn validate_document(payload: &str, expected_kind: &str) -> Result<String, String> {
    let value: Value = serde_json::from_str(payload)
        .map_err(|error| format!("invalid emotion-library JSON: {error}"))?;
    let object = value
        .as_object()
        .ok_or_else(|| "emotion-library document must be an object".to_owned())?;
    let schema = match object.get("schema_version") {
        None => 1,
        Some(Value::Number(number)) => number.as_u64().ok_or_else(|| {
            "emotion-library schema_version must be an unsigned integer".to_owned()
        })?,
        Some(_) => {
            return Err("emotion-library schema_version must be an unsigned integer".to_owned());
        }
    };
    if schema != 1 {
        return Err(format!(
            "unsupported emotion-library schema version: {schema}"
        ));
    }
    if expected_kind != "manifest" && expected_kind != "pack" {
        let kind = match object.get("kind") {
            None => expected_kind,
            Some(Value::String(kind)) => kind.as_str(),
            Some(_) => return Err("emotion-library kind must be a string".to_owned()),
        };
        if kind != expected_kind {
            return Err(format!(
                "emotion-library kind mismatch: expected {expected_kind}, received {kind}"
            ));
        }
    }
    match expected_kind {
        "manifest" => {
            if !object.get("files").is_some_and(Value::is_object) {
                return Err("emotion-library manifest must contain a files object".to_owned());
            }
        }
        "emotions" => {
            let entries = object
                .get("emotions")
                .and_then(Value::as_array)
                .ok_or_else(|| "emotion-library emotions must be an array".to_owned())?;
            let mut ids = std::collections::HashSet::new();
            for entry in entries {
                let item = entry
                    .as_object()
                    .ok_or_else(|| "emotion entry must be an object".to_owned())?;
                let id = item
                    .get("id")
                    .and_then(Value::as_str)
                    .map(str::trim)
                    .filter(|id| !id.is_empty())
                    .ok_or_else(|| "emotion entry requires a non-empty id".to_owned())?;
                if !ids.insert(id.to_lowercase()) {
                    return Err(format!("duplicate emotion id: {id}"));
                }
                if let Some(aliases) = item.get("aliases") {
                    let aliases = aliases
                        .as_array()
                        .ok_or_else(|| format!("aliases for {id} must be an array"))?;
                    if aliases.iter().any(|alias| !alias.is_string()) {
                        return Err(format!("aliases for {id} must contain only strings"));
                    }
                }
            }
        }
        "reactions" => {
            if !object.get("reactions").is_some_and(Value::is_object) {
                return Err("emotion-library reactions must be an object".to_owned());
            }
        }
        "rules" if !object.get("rules").is_some_and(Value::is_object) => {
            return Err("emotion-library rules must be an object".to_owned());
        }
        _ => {}
    }
    serde_json::to_string(&value).map_err(|error| error.to_string())
}

pub fn resolve_name(value: &str, emotions: &Value) -> Option<String> {
    let key = name_key(value);
    if key.is_empty() {
        return None;
    }
    for entry in emotions.as_array()? {
        let item = entry.as_object()?;
        let id = item.get("id")?.as_str()?.trim().to_lowercase();
        if name_key(&id) == key {
            return Some(id);
        }
        if item
            .get("name")
            .and_then(Value::as_str)
            .is_some_and(|name| name_key(name) == key)
        {
            return Some(id);
        }
        if item
            .get("aliases")
            .and_then(Value::as_array)
            .is_some_and(|aliases| {
                aliases
                    .iter()
                    .filter_map(Value::as_str)
                    .any(|alias| name_key(alias) == key)
            })
        {
            return Some(id);
        }
    }
    None
}

fn default_rules() -> Value {
    serde_json::json!({
        "min_hold_s": crate::policy::EMOTION_MIN_HOLD_SECONDS, "preempt_priority_margin": crate::policy::EMOTION_PREEMPT_PRIORITY_MARGIN,
        "switch_budget": {"window_s": crate::policy::EMOTION_SWITCH_WINDOW_SECONDS, "max_switches": crate::policy::EMOTION_MAX_SWITCHES},
        "pending_ttl_s": crate::policy::EMOTION_PENDING_TTL_SECONDS, "max_blend": crate::policy::EMOTION_MAX_BLEND, "same_emotion_refresh_mix": crate::policy::EMOTION_REFRESH_MIX,
        "default_duration_s": crate::policy::DEFAULT_EMOTION_DURATION_SECONDS, "min_visible_intensity": crate::policy::EMOTION_MIN_VISIBLE_INTENSITY, "hold_while_speaking": true,
        "keyword_intensity": {"base": crate::policy::CLASSIFIER_KEYWORD_BASE_SCORE, "per_hit": crate::policy::CLASSIFIER_KEYWORD_PER_HIT_SCORE, "max": crate::policy::CLASSIFIER_KEYWORD_MAX_SCORE, "min_hits": crate::policy::CLASSIFIER_MIN_KEYWORD_HITS},
        "speaking_fade_in_s": crate::policy::EMOTION_SPEAKING_FADE_IN_SECONDS
    })
}

fn merge_json(base: &mut Value, extra: &Value) {
    match (base, extra) {
        (Value::Object(target), Value::Object(source)) => {
            for (key, value) in source {
                merge_json(target.entry(key.clone()).or_insert(Value::Null), value);
            }
        }
        (target, source) => *target = source.clone(),
    }
}

fn safe_library_path(base: &std::path::Path, relative: &str) -> Option<std::path::PathBuf> {
    use std::path::Component;
    let path = std::path::Path::new(relative);
    if path.is_absolute()
        || path.components().any(|part| {
            matches!(
                part,
                Component::ParentDir | Component::RootDir | Component::Prefix(_)
            )
        })
    {
        return None;
    }
    Some(base.join(path))
}

fn read_library_document(
    base: &std::path::Path,
    relative: &str,
    kind: &str,
    warnings: &mut Vec<String>,
) -> Option<Value> {
    let path = match safe_library_path(base, relative) {
        Some(path) => path,
        None => {
            warnings.push(format!("unsafe emotion-library path: {relative}"));
            return None;
        }
    };
    let canonical_base = match base.canonicalize() {
        Ok(path) => path,
        Err(error) => {
            warnings.push(format!(
                "emotion-library base directory could not be resolved: {error}"
            ));
            return None;
        }
    };
    let canonical_path = match path.canonicalize() {
        Ok(path) if path.starts_with(&canonical_base) => path,
        Ok(_) => {
            warnings.push(format!(
                "emotion-library path escapes its base directory: {relative}"
            ));
            return None;
        }
        Err(error) => {
            warnings.push(format!(
                "{} could not be resolved: {error}",
                path.file_name()
                    .and_then(|v| v.to_str())
                    .unwrap_or(relative)
            ));
            return None;
        }
    };
    let payload = match std::fs::read_to_string(&canonical_path) {
        Ok(payload) => payload,
        Err(error) => {
            warnings.push(format!(
                "{} could not be read: {error}",
                path.file_name()
                    .and_then(|v| v.to_str())
                    .unwrap_or(relative)
            ));
            return None;
        }
    };
    let validated = match validate_document(&payload, kind) {
        Ok(value) => value,
        Err(error) => {
            warnings.push(format!(
                "{} is invalid: {error}",
                path.file_name()
                    .and_then(|v| v.to_str())
                    .unwrap_or(relative)
            ));
            return None;
        }
    };
    serde_json::from_str(&validated).ok()
}

fn merge_emotions(
    target: &mut Vec<Value>,
    incoming: &Value,
    allow_override: bool,
    source: &str,
    warnings: &mut Vec<String>,
) {
    if let Some(items) = incoming.get("emotions").and_then(Value::as_array) {
        for item in items {
            let id = item.get("id").and_then(Value::as_str).unwrap_or("");
            if let Some(existing) = target
                .iter_mut()
                .find(|saved| saved.get("id").and_then(Value::as_str) == Some(id))
            {
                if allow_override && item.get("override").and_then(Value::as_bool) == Some(true) {
                    *existing = item.clone();
                } else {
                    warnings.push(format!("{source}: duplicate emotion {id} ignored"));
                }
            } else {
                target.push(item.clone());
            }
        }
    }
}

fn merge_reactions(
    target: &mut Value,
    incoming: &Value,
    allow_override: bool,
    source: &str,
    warnings: &mut Vec<String>,
) {
    let Some(entries) = incoming.get("reactions").and_then(Value::as_object) else {
        return;
    };
    let Some(target) = target.as_object_mut() else {
        return;
    };
    for (id, item) in entries {
        if target.contains_key(id) {
            if allow_override && item.get("override").and_then(Value::as_bool) == Some(true) {
                target.insert(id.clone(), item.clone());
            } else {
                warnings.push(format!("{source}: duplicate reaction {id} ignored"));
            }
        } else {
            target.insert(id.clone(), item.clone());
        }
    }
}

fn merge_named_map(target: &mut Value, incoming: Option<&Value>) {
    if let (Some(target), Some(incoming)) =
        (target.as_object_mut(), incoming.and_then(Value::as_object))
    {
        for (key, value) in incoming {
            target.insert(key.clone(), value.clone());
        }
    }
}

fn set_string_default(object: &mut serde_json::Map<String, Value>, key: &str, default: &str) {
    let valid = object
        .get(key)
        .and_then(Value::as_str)
        .is_some_and(|value| !value.trim().is_empty());
    if !valid {
        object.insert(key.to_owned(), Value::String(default.to_owned()));
    }
}

fn normalize_emotion(item: &mut Value) {
    let Some(object) = item.as_object_mut() else {
        return;
    };
    let id = object
        .get("id")
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim()
        .to_lowercase();
    object.insert("id".to_owned(), Value::String(id.clone()));
    set_string_default(object, "name", &id);
    set_string_default(object, "category", "other");
    set_string_default(object, "meaning", "");
    set_string_default(object, "reaction", "neutral");
    set_string_default(object, "fallback", "neutral");
    let fallback = object
        .get("fallback")
        .and_then(Value::as_str)
        .unwrap_or("neutral")
        .to_lowercase();
    object.insert("fallback".to_owned(), Value::String(fallback));
    if !object.get("animation").is_some_and(Value::is_object) {
        object.insert("animation".to_owned(), serde_json::json!({}));
    }
    if !object.get("keywords").is_some_and(Value::is_object) {
        object.insert("keywords".to_owned(), serde_json::json!({}));
    }
    let aliases = object
        .get("aliases")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    object.insert(
        "aliases".to_owned(),
        Value::Array(
            aliases
                .iter()
                .filter_map(Value::as_str)
                .map(|value| Value::String(value.trim().to_lowercase()))
                .collect(),
        ),
    );
    let intensity = object
        .get("default_intensity")
        .and_then(Value::as_i64)
        .or_else(|| {
            object
                .get("default_intensity")
                .and_then(Value::as_str)
                .and_then(|value| value.parse::<i64>().ok())
        })
        .unwrap_or(crate::policy::DEFAULT_EMOTION_INTENSITY)
        .clamp(0, crate::policy::ENERGY_MAX as i64);
    object.insert("default_intensity".to_owned(), Value::from(intensity));
    let priority = object
        .get("priority")
        .and_then(Value::as_i64)
        .or_else(|| {
            object
                .get("priority")
                .and_then(Value::as_str)
                .and_then(|value| value.parse::<i64>().ok())
        })
        .unwrap_or(crate::policy::DEFAULT_EMOTION_PRIORITY);
    object.insert("priority".to_owned(), Value::from(priority));
    if let Some(duration) = object.get("duration").and_then(Value::as_f64).or_else(|| {
        object
            .get("duration")
            .and_then(Value::as_str)
            .and_then(|value| value.parse::<f64>().ok())
    }) {
        object.insert(
            "duration".to_owned(),
            Value::from(if duration.is_finite() {
                duration.max(crate::policy::MIN_EMOTION_DURATION_SECONDS)
            } else {
                crate::policy::DEFAULT_EMOTION_DURATION_SECONDS
            }),
        );
    } else {
        object.insert("duration".to_owned(), Value::Null);
    }
    let mut transition = object
        .get("transition")
        .and_then(Value::as_object)
        .cloned()
        .unwrap_or_default();
    let in_value = transition
        .get("in")
        .and_then(Value::as_f64)
        .or_else(|| {
            transition
                .get("in")
                .and_then(Value::as_str)
                .and_then(|value| value.parse::<f64>().ok())
        })
        .filter(|value| value.is_finite())
        .unwrap_or(crate::policy::DEFAULT_TRANSITION_IN_SECONDS)
        .max(crate::policy::MIN_TRANSITION_IN_SECONDS);
    let out_value = transition
        .get("out")
        .and_then(Value::as_f64)
        .or_else(|| {
            transition
                .get("out")
                .and_then(Value::as_str)
                .and_then(|value| value.parse::<f64>().ok())
        })
        .filter(|value| value.is_finite())
        .unwrap_or(crate::policy::DEFAULT_TRANSITION_OUT_SECONDS)
        .max(crate::policy::MIN_TRANSITION_OUT_SECONDS);
    transition.insert("in".to_owned(), Value::from(in_value));
    transition.insert("out".to_owned(), Value::from(out_value));
    object.insert("transition".to_owned(), Value::Object(transition));
    let keywords = object
        .get("keywords")
        .and_then(Value::as_object)
        .cloned()
        .unwrap_or_default();
    let flattened: Vec<Value> = keywords
        .values()
        .filter_map(Value::as_array)
        .flat_map(|items| items.iter())
        .filter_map(Value::as_str)
        .filter(|value| !value.trim().is_empty())
        .map(|value| Value::String(value.to_lowercase()))
        .collect();
    object.insert("keywords_flat".to_owned(), Value::Array(flattened));
}

fn normalize_reactions(reactions: &mut Value) {
    let Some(entries) = reactions.as_object_mut() else {
        return;
    };
    let valid_moods = [
        "neutral",
        "happy",
        "excited",
        "sad",
        "bored",
        "angry",
        "shy",
        "surprised",
        "thinking",
    ];
    for reaction in entries.values_mut() {
        let Some(object) = reaction.as_object_mut() else {
            continue;
        };
        let mut face = object
            .get("face")
            .and_then(Value::as_object)
            .cloned()
            .unwrap_or_default();
        for (key, default) in [
            ("lid", 0.0),
            ("raise", 0.0),
            ("open", 0.0),
            ("blush", 0.0),
            ("smile", 0.35),
        ] {
            let value = face
                .get(key)
                .and_then(Value::as_f64)
                .or_else(|| {
                    face.get(key)
                        .and_then(Value::as_str)
                        .and_then(|text| text.parse::<f64>().ok())
                })
                .filter(|value| value.is_finite())
                .unwrap_or(default);
            face.insert(key.to_owned(), Value::from(value));
        }
        object.insert("face".to_owned(), Value::Object(face));
        object
            .entry("gesture")
            .or_insert_with(|| Value::String("idle".to_owned()));
        let mood = object
            .get("base_mood")
            .and_then(Value::as_str)
            .unwrap_or("neutral");
        let normalized_mood = if valid_moods.contains(&mood) {
            mood.to_owned()
        } else {
            "neutral".to_owned()
        };
        object.insert("base_mood".to_owned(), Value::String(normalized_mood));
    }
}

pub fn load_directory_json(directory: &str) -> Result<String, String> {
    let base = std::path::Path::new(directory);
    let mut warnings = Vec::new();
    let mut emotions = Vec::new();
    let mut reactions = serde_json::json!({});
    let mut combinations = Vec::new();
    let mut conflicts = Vec::new();
    let mut events = serde_json::json!({});
    let mut profiles = serde_json::json!({});
    let mut rules = default_rules();
    let mut gestures = serde_json::json!({});
    let mut pulses = serde_json::json!({});
    let mut profile = serde_json::json!({"technology":"png_softbody","capabilities":{}});
    let mut version = "builtin".to_owned();

    let manifest = read_library_document(base, "manifest.json", "manifest", &mut warnings);
    if let Some(manifest) = manifest {
        version = manifest
            .get("library_version")
            .and_then(Value::as_str)
            .unwrap_or("?")
            .to_owned();
        let files = manifest
            .get("files")
            .cloned()
            .unwrap_or_else(|| serde_json::json!({}));
        let file_name = |key: &str, default: &str| {
            files
                .get(key)
                .and_then(Value::as_str)
                .unwrap_or(default)
                .to_owned()
        };

        if let Some(data) = read_library_document(
            base,
            &file_name("emotions", "emotions.json"),
            "emotions",
            &mut warnings,
        ) {
            merge_emotions(&mut emotions, &data, false, "emotions.json", &mut warnings);
        }
        if let Some(data) = read_library_document(
            base,
            &file_name("reactions", "reactions.json"),
            "reactions",
            &mut warnings,
        ) {
            merge_reactions(
                &mut reactions,
                &data,
                false,
                "reactions.json",
                &mut warnings,
            );
            merge_named_map(&mut profiles, data.get("character_decay_profiles"));
        }
        if let Some(data) = read_library_document(
            base,
            &file_name("combinations", "combinations.json"),
            "combinations",
            &mut warnings,
        ) {
            if let Some(items) = data.get("combinations").and_then(Value::as_array) {
                combinations.extend(items.clone());
            }
            if let Some(items) = data.get("conflicts").and_then(Value::as_array) {
                conflicts.extend(items.clone());
            }
        }
        if let Some(data) = read_library_document(
            base,
            &file_name("events", "events.json"),
            "events",
            &mut warnings,
        ) {
            merge_named_map(&mut events, data.get("events"));
        }
        if let Some(data) = read_library_document(
            base,
            &file_name("rules", "rules.json"),
            "rules",
            &mut warnings,
        ) {
            if let Some(source) = data.get("rules") {
                merge_json(&mut rules, source);
            }
        }

        let animation_files: Vec<String> = match files.get("animation") {
            Some(Value::String(value)) => vec![value.clone()],
            Some(Value::Array(values)) => values
                .iter()
                .filter_map(Value::as_str)
                .map(str::to_owned)
                .collect(),
            _ => vec!["animation/png_softbody.json".to_owned()],
        };
        for relative in animation_files {
            if let Some(pack) =
                read_library_document(base, &relative, "animation_pack", &mut warnings)
            {
                if pack
                    .get("technology")
                    .and_then(Value::as_str)
                    .unwrap_or("png_softbody")
                    == "png_softbody"
                {
                    merge_named_map(&mut gestures, pack.get("gestures"));
                    merge_named_map(&mut pulses, pack.get("pulses"));
                }
            }
        }
        if let Some(data) = read_library_document(
            base,
            &file_name("avatar", "avatar/profile.json"),
            "avatar_profile",
            &mut warnings,
        ) {
            profile = data;
        }

        let packs_dir = manifest
            .get("packs_dir")
            .and_then(Value::as_str)
            .unwrap_or("packs");
        if let Some(pack_path) = safe_library_path(base, packs_dir) {
            match std::fs::read_dir(pack_path) {
                Ok(entries) => {
                    let mut paths: Vec<std::path::PathBuf> = entries
                        .filter_map(Result::ok)
                        .map(|entry| entry.path())
                        .filter(|path| path.extension().and_then(|v| v.to_str()) == Some("json"))
                        .collect();
                    paths.sort();
                    for path in paths {
                        let canonical_base = match base.canonicalize() {
                            Ok(value) => value,
                            Err(_) => continue,
                        };
                        let canonical_path = match path.canonicalize() {
                            Ok(value) if value.starts_with(&canonical_base) => value,
                            _ => {
                                warnings.push("emotion-library pack path escapes its base directory or is unreadable".to_owned());
                                continue;
                            }
                        };
                        let relative = match canonical_path.strip_prefix(&canonical_base) {
                            Ok(value) => value.to_string_lossy().replace('\\', "/"),
                            Err(_) => continue,
                        };
                        if let Some(pack) =
                            read_library_document(base, &relative, "pack", &mut warnings)
                        {
                            merge_emotions(&mut emotions, &pack, true, &relative, &mut warnings);
                            merge_reactions(&mut reactions, &pack, true, &relative, &mut warnings);
                            if let Some(items) = pack.get("combinations").and_then(Value::as_array)
                            {
                                combinations.extend(items.clone());
                            }
                            if let Some(items) = pack.get("conflicts").and_then(Value::as_array) {
                                conflicts.extend(items.clone());
                            }
                            merge_named_map(&mut events, pack.get("events"));
                            let animation = pack
                                .get("animation")
                                .cloned()
                                .unwrap_or_else(|| serde_json::json!({}));
                            merge_named_map(&mut gestures, animation.get("gestures"));
                            merge_named_map(&mut pulses, animation.get("pulses"));
                        }
                    }
                }
                Err(error) => warnings.push(format!(
                    "emotion-library packs directory could not be read: {error}"
                )),
            }
        }
    } else {
        warnings.push(format!(
            "emotion library not found or unreadable at {directory}; neutral-only mode enabled"
        ));
    }

    if !emotions
        .iter()
        .any(|item: &Value| item.get("id").and_then(Value::as_str) == Some("neutral"))
    {
        emotions.push(serde_json::json!({
            "id":"neutral","name":"Neutral","category":"basic","aliases":["calm","idle","normal"],
            "default_intensity":0,"priority":0,"reaction":"neutral","fallback":"neutral"
        }));
    }
    for emotion in &mut emotions {
        normalize_emotion(emotion);
    }
    if reactions.get("neutral").is_none() {
        reactions["neutral"] = serde_json::json!({
            "face":{"lid":0.0,"raise":0.0,"open":0.0,"blush":0.0,"smile":0.35},
            "gesture":"idle","base_mood":"neutral"
        });
    }
    normalize_reactions(&mut reactions);
    let result = serde_json::json!({
        "version": version, "emotions": emotions, "reactions": reactions,
        "combinations": combinations, "conflicts": conflicts, "events": events,
        "character_decay_profiles": profiles, "rules": rules, "gestures": gestures,
        "pulses": pulses, "profile": profile, "warnings": warnings
    });
    serde_json::to_string(&result).map_err(|error| error.to_string())
}

fn usable_reaction(reaction_id: &str, reactions: &Value, profile: &Value) -> Option<Value> {
    let mut current = reaction_id.to_owned();
    let mut seen = std::collections::HashSet::new();
    while !current.is_empty() && seen.insert(current.clone()) {
        let reaction = reactions.get(&current)?;
        let requirements_met = reaction
            .get("requires")
            .and_then(Value::as_array)
            .is_none_or(|required| {
                required.iter().all(|item| {
                    item.as_str().is_some_and(|name| {
                        profile
                            .get("capabilities")
                            .and_then(|caps| caps.get(name))
                            .and_then(Value::as_bool)
                            .unwrap_or(false)
                    })
                })
            });
        if requirements_met {
            return Some(reaction.clone());
        }
        current = reaction
            .get("fallback")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_owned();
    }
    None
}

pub fn resolve_reaction(
    emotion_id: &str,
    emotions: &Value,
    reactions: &Value,
    profile: &Value,
) -> Value {
    let mut current = emotion_id.to_owned();
    let mut seen = std::collections::HashSet::new();
    while !current.is_empty() && seen.insert(current.clone()) {
        let Some(emotion) = emotions.as_array().and_then(|items| {
            items
                .iter()
                .find(|item| item.get("id").and_then(Value::as_str) == Some(current.as_str()))
        }) else {
            break;
        };
        let reaction_id = emotion
            .get("reaction")
            .and_then(Value::as_str)
            .unwrap_or("neutral");
        if let Some(reaction) = usable_reaction(reaction_id, reactions, profile) {
            return reaction;
        }
        current = emotion
            .get("fallback")
            .and_then(Value::as_str)
            .unwrap_or("neutral")
            .to_owned();
    }
    reactions.get("neutral").cloned().unwrap_or_else(|| {
        serde_json::json!({
            "face":{"lid":0.0,"raise":0.0,"open":0.0,"blush":0.0,"smile":0.35},
            "gesture":"idle","base_mood":"neutral"
        })
    })
}

/// The canonical, compiled-in emotion library projection used by reply classifiers.
///
/// The on-disk library stores keyword lists grouped by language; the deterministic
/// classifiers consume a flat keyword array per emotion. This projection validates and
/// normalizes the canonical `emotion_library/emotions.json` exactly like the runtime
/// loader, then replaces `keywords` with `keywords_flat` so tag parsing and text
/// classification never drift from the shipped library.
pub fn canonical_emotions() -> Value {
    const RAW: &str = include_str!("../../../emotion_library/emotions.json");
    let mut emotions = serde_json::from_str::<Value>(RAW)
        .ok()
        .and_then(|value| value.get("emotions").and_then(Value::as_array).cloned())
        .unwrap_or_default();
    if !emotions
        .iter()
        .any(|item| item.get("id").and_then(Value::as_str) == Some("neutral"))
    {
        emotions.push(serde_json::json!({
            "id":"neutral","name":"Neutral","category":"basic","aliases":["calm","idle","normal"],
            "default_intensity":0,"priority":0,"reaction":"neutral","fallback":"neutral"
        }));
    }
    for emotion in &mut emotions {
        normalize_emotion(emotion);
        if let Some(object) = emotion.as_object_mut() {
            let flat = object
                .get("keywords_flat")
                .cloned()
                .unwrap_or_else(|| Value::Array(Vec::new()));
            object.insert("keywords".to_owned(), flat);
        }
    }
    Value::Array(emotions)
}

/// Flat `keyword_intensity` classifier configuration from the canonical rules document.
pub fn canonical_keyword_intensity() -> Value {
    const RAW: &str = include_str!("../../../emotion_library/rules.json");
    serde_json::from_str::<Value>(RAW)
        .ok()
        .and_then(|value| value.get("rules").and_then(|rules| rules.get("keyword_intensity")).cloned())
        .unwrap_or_else(|| {
            serde_json::json!({
                "base": crate::policy::CLASSIFIER_KEYWORD_BASE_SCORE,
                "per_hit": crate::policy::CLASSIFIER_KEYWORD_PER_HIT_SCORE,
                "max": crate::policy::CLASSIFIER_KEYWORD_MAX_SCORE,
                "min_hits": crate::policy::CLASSIFIER_MIN_KEYWORD_HITS
            })
        })
}

#[cfg(test)]
mod validation_tests {
    use super::{canonical_emotions, canonical_keyword_intensity, validate_document};

    #[test]
    fn canonical_reply_inputs_are_usable_by_native_classifiers() {
        let emotions = canonical_emotions();
        let entries = emotions.as_array().expect("canonical emotions array");
        assert!(entries.iter().any(|item| item.get("id").and_then(serde_json::Value::as_str) == Some("neutral")));
        let happy = entries
            .iter()
            .find(|item| item.get("id").and_then(serde_json::Value::as_str) == Some("happy"))
            .expect("canonical happy emotion");
        assert!(happy.get("keywords").and_then(serde_json::Value::as_array).is_some());
        let config = canonical_keyword_intensity();
        assert!(config.get("base").is_some());
        assert!(config.get("per_hit").is_some());
        assert!(config.get("max").is_some());
        assert!(config.get("min_hits").is_some());
        let parsed = crate::emotion_parser::parse_reply_tags("hello there [happy]", &emotions)
            .expect("tag parser accepts canonical projection");
        let parsed: serde_json::Value = serde_json::from_str(&parsed).expect("parser JSON");
        assert_eq!(parsed["source"], "tag");
        assert_eq!(parsed["emotions"], serde_json::json!(["happy"]));
    }

    #[test]
    fn rejects_malformed_explicit_schema_versions() {
        for payload in [
            r#"{"schema_version":"1","files":{}}"#,
            r#"{"schema_version":1.5,"files":{}}"#,
            r#"{"schema_version":true,"files":{}}"#,
            r#"{"schema_version":null,"files":{}}"#,
        ] {
            assert!(validate_document(payload, "manifest").is_err());
        }
        assert!(validate_document(r#"{"files":{}}"#, "manifest").is_ok());
    }

    #[test]
    fn rejects_non_string_explicit_document_kind() {
        let payload = r#"{"kind":7,"emotions":[]}"#;
        assert!(validate_document(payload, "emotions").is_err());
    }
}
