//! Native importer for the last Python EmotionalRuntime persistence format.
//!
//! This module only translates persisted data. All validation, state construction,
//! memory ownership and learning restoration happen in the Rust domain types.
use crate::events::{FeedbackCategory, UserSignal};
use crate::identity::CharacterProfile;
use serde_json::{json, Map, Value};
use std::collections::{BTreeMap, HashSet};

const ALLOWED_EMOTIONS: &[&str] = &[
    "neutral",
    "happy",
    "sad",
    "angry",
    "fearful",
    "disgusted",
    "surprised",
    "curious",
    "proud",
    "arrogant",
    "smug",
    "playful",
    "teasing",
    "tsundere",
    "bored",
    "frustrated",
    "affectionate",
    "flirty",
    "shy",
    "embarrassed",
    "jealous",
    "laughing",
    "annoyed",
    "protective",
    "excited",
    "thinking",
    "calm",
    "hopeful",
    "disappointed",
    "lonely",
    "guilty",
    "grateful",
    "nostalgic",
    "confident",
    "confused",
    "relieved",
    "content",
];
const ALLOWED_BEHAVIORS: &[&str] = &[
    "playful",
    "teasing",
    "tsundere",
    "sarcastic",
    "quiet",
    "affectionate",
    "clingy",
    "stubborn",
    "sulking",
    "cheerful",
    "reserved",
    "protective",
    "focused",
    "flirty",
    "curious",
    "gentle",
    "formal",
    "energetic",
];

fn normalize_scores(raw: Option<&Value>, allowed: &[&str], label: &str) -> Result<Value, String> {
    let mut normalized = Map::new();
    if let Some(values) = raw.and_then(Value::as_object) {
        for (name, value) in values {
            if !allowed.contains(&name.as_str()) {
                continue;
            }
            let score = number(Some(value), 0.0, label)?.clamp(0.0, 100.0);
            normalized.insert(name.clone(), json!(score));
        }
    }
    Ok(Value::Object(normalized))
}

pub struct LegacyRuntimeImport {
    pub emotional_state_json: String,
    pub memories_json: String,
    pub learning_json: String,
}

fn number(value: Option<&Value>, fallback: f64, label: &str) -> Result<f64, String> {
    let Some(value) = value else {
        return Ok(fallback);
    };
    let parsed = value
        .as_f64()
        .ok_or_else(|| format!("legacy {label} must be numeric"))?;
    if !parsed.is_finite() {
        return Err(format!("legacy {label} must be finite"));
    }
    Ok(parsed)
}

fn bounded_time(
    value: Option<&Value>,
    fallback: f64,
    now: f64,
    label: &str,
) -> Result<f64, String> {
    let parsed = number(value, fallback, label)?;
    if parsed < 0.0 {
        return Err(format!("legacy {label} must be non-negative"));
    }
    Ok(parsed.min(now))
}

fn counter(value: Option<&Value>, fallback: u32, label: &str) -> Result<u32, String> {
    let Some(value) = value else {
        return Ok(fallback);
    };
    let parsed = value
        .as_u64()
        .ok_or_else(|| format!("legacy {label} must be a non-negative integer"))?;
    u32::try_from(parsed).map_err(|_| format!("legacy {label} exceeds u32"))
}

fn string(value: Option<&Value>, fallback: &str, label: &str) -> Result<String, String> {
    match value {
        None | Some(Value::Null) => Ok(fallback.to_owned()),
        Some(Value::String(value)) => Ok(value.clone()),
        _ => Err(format!("legacy {label} must be a string")),
    }
}

pub fn memory_id(character_id: &str, kind: &str, signal: Option<&str>, text: &str) -> String {
    // Two independently seeded FNV-1a lanes provide a deterministic 128-bit migration key
    // without introducing a new runtime dependency.
    fn lane(bytes: &[u8], seed: u64) -> u64 {
        let mut hash = seed;
        for byte in bytes {
            hash ^= u64::from(*byte);
            hash = hash.wrapping_mul(0x00000100000001B3);
        }
        hash
    }
    let material = format!(
        "{character_id}\u{1f}{kind}\u{1f}{}\u{1f}{text}",
        signal.unwrap_or("")
    );
    let bytes = material.as_bytes();
    format!(
        "legacy-{:016x}{:016x}",
        lane(bytes, 0xcbf29ce484222325),
        lane(bytes, 0x84222325cbf29ce4),
    )
}

fn import_memories(character_id: &str, raw: Option<&Value>, now: f64) -> Result<String, String> {
    let Some(raw) = raw else {
        return Ok("[]".to_owned());
    };
    let records = raw
        .as_array()
        .ok_or_else(|| "legacy memories must be an array".to_owned())?;
    let mut migrated = Vec::new();
    let mut seen = HashSet::new();
    for (index, item) in records.iter().enumerate() {
        let Some(item) = item.as_object() else {
            continue;
        };
        let kind = item
            .get("kind")
            .and_then(Value::as_str)
            .unwrap_or("interaction");
        if kind != "interaction" && kind != "kira_emotion" {
            continue;
        }
        let text = item
            .get("text")
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim();
        if text.is_empty() {
            continue;
        }
        if text.chars().count() > 280 {
            return Err(format!(
                "legacy memory {index} exceeds the 280-character limit"
            ));
        }
        let impact = number(item.get("impact"), 0.0, "memory impact")?.clamp(0.0, 100.0);
        let created = bounded_time(item.get("created"), 0.0, now, "memory created")?.floor() as i64;
        let reinforced = (bounded_time(
            item.get("reinforced_at").or_else(|| item.get("created")),
            created as f64,
            now,
            "memory reinforced_at",
        )?
        .floor() as i64)
            .max(created);
        let recalled = bounded_time(item.get("last_recalled"), 0.0, now, "memory last_recalled")?
            .floor() as i64;
        let recall_count = counter(item.get("recall_count"), 0, "memory recall_count")?;
        let reinforcements = counter(item.get("reinforcements"), 0, "memory reinforcements")?;
        let signal = if kind == "interaction" {
            match item.get("signal").and_then(Value::as_str) {
                Some(value) if UserSignal::parse(value).is_some() => Some(value),
                Some(value) if !value.is_empty() => {
                    return Err(format!(
                        "legacy memory {index} has an unsupported user signal"
                    ));
                }
                _ => None,
            }
        } else {
            None
        };
        let id = memory_id(character_id, kind, signal, text);
        if !seen.insert(id.clone()) {
            return Err(format!(
                "legacy memory {index} duplicates an earlier record"
            ));
        }
        let provenance = if kind == "interaction" {
            json!({"user_interaction": {"signal": signal}})
        } else {
            json!("character_reply")
        };
        migrated.push(json!({
            "character_id": character_id,
            "id": id,
            "kind": kind,
            "provenance": provenance,
            "text": text,
            "created_at": created,
            "reinforced_at": reinforced,
            "last_recalled_at": recalled,
            "recall_count": recall_count,
            "reinforcements": reinforcements,
            "speaker": if kind == "interaction" { "user" } else { "assistant" },
            "impact": impact,
        }));
    }
    if migrated.len() > 120 {
        return Err("legacy emotional-memory count exceeds the native retention limit".to_owned());
    }
    serde_json::to_string(&migrated).map_err(|error| error.to_string())
}

fn import_learning(
    character_id: &str,
    baseline: &BTreeMap<String, f64>,
    raw_state: &Map<String, Value>,
    now: f64,
) -> Result<String, String> {
    let raw_traits = raw_state
        .get("personality_traits")
        .and_then(Value::as_object);
    let mut traits = baseline.clone();
    if let Some(raw_traits) = raw_traits {
        for (name, value) in raw_traits {
            if !baseline.contains_key(name) {
                continue;
            }
            let parsed = number(Some(value), 0.0, "personality trait")?.clamp(0.0, 1.0);
            let base = baseline[name];
            // Older Python learning profiles could drift farther than the current native
            // policy allows. Preserve the closest valid learned value instead of aborting
            // the entire character migration.
            let max_offset = crate::learning::LearningPolicy::default().max_offset;
            let low = (base - max_offset).max(0.0);
            let high = (base + max_offset).min(1.0);
            traits.insert(name.clone(), parsed.clamp(low, high));
        }
    }

    let raw_evidence = match raw_state.get("feedback_evidence") {
        None | Some(Value::Null) => None,
        Some(value) => Some(
            value
                .as_object()
                .ok_or_else(|| "legacy feedback_evidence must be an object".to_owned())?,
        ),
    };
    let mut evidence = Map::new();
    let mut latest_evidence_at = 0.0_f64;
    let mut applied_category: Option<FeedbackCategory> = None;
    if let Some(raw_evidence) = raw_evidence {
        for (category, value) in raw_evidence {
            let category_type = FeedbackCategory::parse(category).ok_or_else(|| {
                format!("legacy feedback evidence has unsupported category {category}")
            })?;
            let record = value
                .as_object()
                .ok_or_else(|| format!("legacy feedback evidence {category} must be an object"))?;
            let count = counter(record.get("count"), 0, "feedback count")?;
            let applied = counter(record.get("applied"), 0, "feedback applied")?;
            if applied > count {
                return Err(format!(
                    "legacy feedback evidence {category} has applied > count"
                ));
            }
            let last_at = match record.get("last_at") {
                None | Some(Value::Null) => None,
                Some(value) => Some(bounded_time(Some(value), 0.0, now, "feedback last_at")?),
            };
            if let Some(at) = last_at {
                latest_evidence_at = latest_evidence_at.max(at);
            }
            if applied > 0 && applied_category.is_none() {
                applied_category = Some(category_type);
            }
            evidence.insert(
                category.clone(),
                json!({
                    "count": count,
                    "applied": applied,
                    "last_at": last_at,
                }),
            );
        }
    }

    let changed = traits
        .iter()
        .any(|(name, value)| (value - baseline[name]).abs() > 1e-9);
    // Historical Python snapshots can contain learned trait values without the newer
    // feedback_evidence ledger. Never invent provenance for those values: retain the
    // evidence records that do exist, but restore the canonical baseline for unproven drift.
    // This keeps first-start migration recoverable without accepting unaudited learning.
    let revision = if changed {
        if let Some(category) = applied_category {
            json!({
                "version": 1,
                "created_at": latest_evidence_at,
                "cause": {"kind": "feedback", "category": category, "confidence": 1.0},
            })
        } else {
            traits = baseline.clone();
            json!({
                "version": 0,
                "created_at": 0.0,
                "cause": {"kind": "baseline"},
            })
        }
    } else {
        json!({
            "version": 0,
            "created_at": 0.0,
            "cause": {"kind": "baseline"},
        })
    };
    serde_json::to_string(&json!({
        "schema_version": 1,
        "character_id": character_id,
        "revision": revision,
        "profile": {"traits": traits, "evidence": evidence},
        "history": [],
    }))
    .map_err(|error| error.to_string())
}

/// Read the two historical persistence files and perform all parsing and migration in Rust.
/// Missing files are treated as empty legacy records; unreadable files fail closed.
pub fn convert_files(
    profile: &CharacterProfile,
    runtime_state_path: &str,
    legacy_mood_path: &str,
    now: f64,
) -> Result<LegacyRuntimeImport, String> {
    use std::path::Path;

    fn read_optional(path: &str, label: &str) -> Result<Value, String> {
        let path = Path::new(path);
        match path.try_exists() {
            Ok(true) => {}
            Ok(false) => return Ok(json!({})),
            Err(error) => return Err(format!("cannot inspect {label} path: {error}")),
        }
        let contents = std::fs::read_to_string(path)
            .map_err(|error| format!("cannot read {label}: {error}"))?;
        let parsed: Value = serde_json::from_str(&contents)
            .map_err(|error| format!("invalid {label} JSON: {error}"))?;
        if !parsed.is_object() {
            return Err(format!("{label} must be a JSON object"));
        }
        Ok(parsed)
    }

    let runtime_state = read_optional(runtime_state_path, "legacy runtime state")?;
    let legacy_mood = read_optional(legacy_mood_path, "legacy mood state")?;
    let payload = json!({
        "runtime_state": runtime_state,
        "legacy_mood": legacy_mood,
    });
    let encoded = serde_json::to_string(&payload).map_err(|error| error.to_string())?;
    convert(profile, &encoded, now)
}

pub fn convert(
    profile: &CharacterProfile,
    payload: &str,
    now: f64,
) -> Result<LegacyRuntimeImport, String> {
    if !now.is_finite() || now < 0.0 || now >= i64::MAX as f64 {
        return Err("legacy import timestamp is invalid".to_owned());
    }
    let raw: Value =
        serde_json::from_str(payload).map_err(|error| format!("legacy runtime JSON: {error}"))?;
    let root = raw
        .as_object()
        .ok_or_else(|| "legacy runtime import must be an object".to_owned())?;
    let state_value = root.get("runtime_state").unwrap_or(&raw);
    let state = state_value
        .as_object()
        .ok_or_else(|| "legacy runtime state must be an object".to_owned())?;
    let legacy_mood = root.get("legacy_mood").and_then(Value::as_object);
    let character_id = profile.id.as_str();

    let mut updated_at = bounded_time(state.get("updated"), 0.0, now, "updated")?;
    let mut last_interaction =
        bounded_time(state.get("last_interaction"), 0.0, now, "last_interaction")?;
    let mut energy = number(state.get("energy"), 76.0, "energy")?.clamp(0.0, 100.0);
    let mut emotions = normalize_scores(state.get("emotions"), ALLOWED_EMOTIONS, "emotion score")?;
    let mut behaviors =
        normalize_scores(state.get("behaviors"), ALLOWED_BEHAVIORS, "behavior score")?;
    let raw_relationship = state.get("relationship").and_then(Value::as_object);
    let relationship = json!({
        "trust": number(raw_relationship.and_then(|value| value.get("trust")), 50.0, "relationship trust")?.clamp(0.0, 100.0),
        "closeness": number(raw_relationship.and_then(|value| value.get("closeness")), 28.0, "relationship closeness")?.clamp(0.0, 100.0),
        "familiarity": number(raw_relationship.and_then(|value| value.get("familiarity")), 12.0, "relationship familiarity")?.clamp(0.0, 100.0),
        "comfort": number(raw_relationship.and_then(|value| value.get("comfort")), 45.0, "relationship comfort")?.clamp(0.0, 100.0),
        "tension": number(raw_relationship.and_then(|value| value.get("tension")), 0.0, "relationship tension")?.clamp(0.0, 100.0),
    });
    let has_runtime_history = updated_at > 0.0
        || emotions
            .as_object()
            .is_some_and(|values| !values.is_empty())
        || behaviors
            .as_object()
            .is_some_and(|values| !values.is_empty());
    if !has_runtime_history {
        if let Some(legacy) = legacy_mood {
            emotions = normalize_scores(
                legacy.get("scores"),
                ALLOWED_EMOTIONS,
                "legacy emotion score",
            )?;
            behaviors = normalize_scores(
                legacy.get("behavior_scores"),
                ALLOWED_BEHAVIORS,
                "legacy behavior score",
            )?;
            energy = number(legacy.get("energy"), energy, "legacy mood energy")?.clamp(0.0, 100.0);
            updated_at = bounded_time(legacy.get("updated"), 0.0, now, "legacy mood updated")?;
            last_interaction =
                bounded_time(legacy.get("last_chat"), 0.0, now, "legacy mood last_chat")?;
        }
    }

    let raw_signals = if !has_runtime_history {
        legacy_mood
            .and_then(|legacy| legacy.get("user_states"))
            .or_else(|| state.get("last_user_signals"))
    } else {
        state.get("last_user_signals")
    }
    .and_then(Value::as_array)
    .cloned()
    .unwrap_or_default();
    let signals: Vec<String> = raw_signals
        .iter()
        .filter_map(Value::as_str)
        .filter(|signal| UserSignal::parse(signal).is_some())
        .map(str::to_owned)
        .collect();
    let last_signal = signals.last().cloned().unwrap_or_default();

    let mut recent_events = state
        .get("recent_events")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    if !has_runtime_history && legacy_mood.is_some_and(|legacy| !legacy.is_empty()) {
        recent_events.push(json!({"name": "legacy_mood_migrated", "at": now, "detail": ""}));
    }
    let last_initiative = bounded_time(state.get("last_initiative"), 0.0, now, "last_initiative")?;
    let initiative_id = string(
        state.get("last_initiative_memory_id"),
        "",
        "last_initiative_memory_id",
    )?;
    if last_initiative > 0.0
        && !recent_events.iter().any(|item| {
            item.get("name").and_then(Value::as_str) == Some("proactive_check_in")
                && item
                    .get("at")
                    .and_then(Value::as_f64)
                    .is_some_and(|at| (at - last_initiative).abs() < 1e-6)
        })
    {
        if recent_events.len() >= 80 {
            recent_events.remove(0);
        }
        recent_events.push(json!({
            "name": "proactive_check_in",
            "at": last_initiative,
            "detail": initiative_id.chars().take(64).collect::<String>(),
        }));
    }
    if recent_events.len() > 80 {
        recent_events.drain(..recent_events.len() - 80);
    }
    for (index, item) in recent_events.iter_mut().enumerate() {
        let object = item
            .as_object_mut()
            .ok_or_else(|| format!("legacy recent event {index} must be an object"))?;
        let name = object
            .get("name")
            .and_then(Value::as_str)
            .filter(|value| !value.trim().is_empty())
            .map(str::to_owned)
            .ok_or_else(|| format!("legacy recent event {index} has no name"))?;
        if name.chars().count() > 80 {
            return Err(format!("legacy recent event {index} name is too long"));
        }
        let at = bounded_time(object.get("at"), now, now, "recent event at")?;
        let detail = string(object.get("detail"), "", "recent event detail")?;
        object.insert("name".to_owned(), json!(name));
        object.insert("at".to_owned(), json!(at));
        object.insert(
            "detail".to_owned(),
            json!(detail.chars().take(180).collect::<String>()),
        );
    }

    let emotional_state = json!({
        "schema": 1,
        "updated_at": updated_at,
        "emotions": emotions,
        "behaviors": behaviors,
        "energy": energy,
        "relationship": relationship,
        "last_signal": last_signal,
        "last_interaction": last_interaction,
        "last_user_signals": signals.into_iter().rev().take(16).collect::<Vec<_>>().into_iter().rev().collect::<Vec<_>>(),
        "recent_events": recent_events,
        "processed_event_ids": [],
        "emotion_momentum": {},
        "active_emotion": Value::Null,
    });
    let emotional_state_json =
        serde_json::to_string(&emotional_state).map_err(|error| error.to_string())?;
    let memories_json = import_memories(character_id, state.get("memories"), now)?;
    let learning_json = import_learning(character_id, &profile.baseline_traits, state, now)?;
    Ok(LegacyRuntimeImport {
        emotional_state_json,
        memories_json,
        learning_json,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::identity::CharacterId;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn profile() -> CharacterProfile {
        CharacterProfile {
            id: CharacterId::new("kira").expect("valid test character"),
            display_name: "Kira".to_owned(),
            identity_version: 1,
            baseline_traits: BTreeMap::new(),
        }
    }

    fn test_paths() -> (std::path::PathBuf, std::path::PathBuf) {
        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("system clock after epoch")
            .as_nanos();
        let root =
            std::env::temp_dir().join(format!("kira-legacy-import-{}-{nonce}", std::process::id()));
        std::fs::create_dir_all(&root).expect("create temporary test directory");
        (root.join("runtime.json"), root.join("mood.json"))
    }

    #[test]
    fn native_file_import_reads_and_migrates_both_legacy_files() {
        let (runtime_path, mood_path) = test_paths();
        std::fs::write(&runtime_path, r#"{"energy":66}"#).expect("write runtime fixture");
        std::fs::write(&mood_path, r#"{"scores":{"happy":55},"energy":72}"#)
            .expect("write mood fixture");

        let imported = convert_files(
            &profile(),
            runtime_path.to_str().expect("UTF-8 test path"),
            mood_path.to_str().expect("UTF-8 test path"),
            100.0,
        )
        .expect("native migration succeeds");
        let state: Value =
            serde_json::from_str(&imported.emotional_state_json).expect("valid migrated state");

        assert_eq!(state.get("energy").and_then(Value::as_f64), Some(72.0));
        assert_eq!(
            state
                .get("emotions")
                .and_then(|value| value.get("happy"))
                .and_then(Value::as_f64),
            Some(55.0),
        );

        let root = runtime_path.parent().expect("test directory");
        std::fs::remove_dir_all(root).expect("remove temporary test directory");
    }

    #[test]
    fn native_file_import_fails_closed_on_invalid_legacy_json() {
        let (runtime_path, mood_path) = test_paths();
        std::fs::write(&runtime_path, "{not-json").expect("write malformed fixture");

        let result = convert_files(
            &profile(),
            runtime_path.to_str().expect("UTF-8 test path"),
            mood_path.to_str().expect("UTF-8 test path"),
            100.0,
        );
        assert!(result.is_err());

        let root = runtime_path.parent().expect("test directory");
        std::fs::remove_dir_all(root).expect("remove temporary test directory");
    }
    #[test]
    fn native_runtime_history_takes_precedence_over_legacy_mood() {
        let (runtime_path, mood_path) = test_paths();
        std::fs::write(
            &runtime_path,
            r#"{"updated":50,"energy":66,"emotions":{"sad":35}}"#,
        )
        .expect("write runtime fixture");
        std::fs::write(&mood_path, r#"{"scores":{"happy":55},"energy":72}"#)
            .expect("write mood fixture");

        let imported = convert_files(
            &profile(),
            runtime_path.to_str().expect("UTF-8 test path"),
            mood_path.to_str().expect("UTF-8 test path"),
            100.0,
        )
        .expect("native migration succeeds");
        let state: Value =
            serde_json::from_str(&imported.emotional_state_json).expect("valid migrated state");

        assert_eq!(state.get("energy").and_then(Value::as_f64), Some(66.0));
        assert_eq!(
            state
                .get("emotions")
                .and_then(|value| value.get("sad"))
                .and_then(Value::as_f64),
            Some(35.0),
        );
        assert!(state
            .get("emotions")
            .and_then(|value| value.get("happy"))
            .is_none());

        let root = runtime_path.parent().expect("test directory");
        std::fs::remove_dir_all(root).expect("remove temporary test directory");
    }

    #[test]
    fn legacy_learning_without_applied_evidence_uses_baseline_instead_of_aborting_startup() {
        let mut character = profile();
        character.baseline_traits = crate::learning::DEFAULT_BASELINE
            .iter()
            .map(|(name, value)| ((*name).to_owned(), *value))
            .collect();

        let payload = json!({
            "runtime_state": {
                "personality_traits": {
                    "assertiveness": 0.95,
                    "warmth": 0.50
                },
                "feedback_evidence": {
                    "liked_support": {
                        "count": 1,
                        "applied": 0,
                        "last_at": 75.0
                    }
                }
            },
            "legacy_mood": {}
        });
        let imported = convert(&character, &payload.to_string(), 100.0)
            .expect("unverified legacy learning must not block character startup");

        let mut learning = crate::learning::LearningState::with_defaults(
            character.id.clone(),
            &character.baseline_traits,
        );
        learning
            .restore_json(&character.id, &imported.learning_json, 100.0)
            .expect("fallback learning payload must satisfy native validation");

        for (name, baseline) in &character.baseline_traits {
            assert!((learning.trait_value(name).unwrap() - baseline).abs() < 1e-9);
        }
        let evidence: Value =
            serde_json::from_str(&imported.learning_json).expect("valid learning JSON");
        assert_eq!(
            evidence
                .pointer("/profile/evidence/liked_support/count")
                .and_then(Value::as_u64),
            Some(1),
        );
        assert_eq!(
            evidence
                .pointer("/profile/evidence/liked_support/applied")
                .and_then(Value::as_u64),
            Some(0),
        );
    }

    #[test]
    fn legacy_learning_import_clamps_traits_to_the_current_native_band() {
        let mut character = profile();
        character.baseline_traits = crate::learning::DEFAULT_BASELINE
            .iter()
            .map(|(name, value)| ((*name).to_owned(), *value))
            .collect();

        let payload = json!({
            "runtime_state": {
                "personality_traits": {
                    "assertiveness": 0.95,
                    "warmth": 0.50
                },
                "feedback_evidence": {
                    "liked_support": {
                        "count": 2,
                        "applied": 1,
                        "last_at": 75.0
                    }
                }
            },
            "legacy_mood": {}
        });
        let imported = convert(&character, &payload.to_string(), 100.0)
            .expect("older learned traits should migrate within current native bounds");

        let mut learning = crate::learning::LearningState::with_defaults(
            character.id.clone(),
            &character.baseline_traits,
        );
        learning
            .restore_json(&character.id, &imported.learning_json, 100.0)
            .expect("migrated learning payload must satisfy native validation");

        assert!((learning.trait_value("assertiveness").unwrap() - 0.74).abs() < 1e-9);
        assert!((learning.trait_value("warmth").unwrap() - 0.64).abs() < 1e-9);
    }
}
