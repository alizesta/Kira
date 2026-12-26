//! Versioned settings migrations and retired-key cleanup.
#[allow(unused_imports)]
use super::*;

pub(super) fn migrate_settings(
    settings: &mut Value,
    source_version: u32,
    schema: &SettingsSchema,
    warnings: &mut Vec<String>,
) -> Result<(), SettingsError> {
    if source_version > schema.version {
        return Err(SettingsError::FutureSchema(source_version));
    }
    for version in source_version..schema.version {
        match version {
            0 => migrate_v0_to_v1(settings),
            1 => migrate_v1_to_v2(settings, warnings),
            2 => migrate_v2_to_v3(settings, warnings),
            3 => migrate_v3_to_v4(settings),
            4 => remove_keys(settings, &["voice_engine_migrated"]),
            5 => remove_keys(settings, RETIRED_V5_KEYS),
            6 => migrate_v6_to_v7(settings, warnings),
            7 => migrate_v7_to_v8(settings, schema, warnings),
            8 => {}
            9 => migrate_v9_to_v10(settings, schema),
            10 => write_path(settings, "ui_engine", Value::String("web".into()))?,
            11 => migrate_v11_to_v12(settings),
            12 => {} // v12 -> v13 adds schema defaults; `merge_defaults` applies the new live input setting.
            13 => migrate_v13_to_v14(settings, warnings),
            14 => migrate_v14_to_v15(settings, warnings),
            15 => migrate_v15_to_v16(settings, warnings),
            16 => migrate_v16_to_v17(settings),
            _ => return Err(SettingsError::InvalidSchema),
        }
        set_schema_version(settings, version + 1);
    }
    Ok(())
}

pub(super) fn migrate_v0_to_v1(settings: &mut Value) {
    remove_keys(settings, RETIRED_V0_KEYS);
    if let Some(profiles) = settings
        .get_mut("character_voice")
        .and_then(Value::as_object_mut)
    {
        for profile in profiles.values_mut() {
            remove_keys(profile, RETIRED_PROFILE_V0_KEYS);
        }
    }
}

pub(super) fn migrate_v1_to_v2(settings: &mut Value, warnings: &mut Vec<String>) {
    let retired_model = settings
        .get("providers")
        .and_then(|value| value.get("groq"))
        .and_then(|value| value.get("model"))
        .and_then(Value::as_str)
        .and_then(|model| {
            RETIRED_GROQ_MODELS
                .iter()
                .find(|(old, _)| *old == model)
                .map(|(old, new)| ((*old).to_owned(), (*new).to_owned()))
        });
    let Some((old, new)) = retired_model else {
        return;
    };

    let groq_roles: Vec<String> = settings
        .get("role_provider_allowlist")
        .and_then(Value::as_object)
        .map(|allowlists| {
            allowlists
                .iter()
                .filter_map(|(role, providers)| {
                    providers
                        .as_array()
                        .filter(|items| items.iter().any(|item| item.as_str() == Some("groq")))
                        .map(|_| role.clone())
                })
                .collect()
        })
        .unwrap_or_default();

    if let Some(model) = settings
        .get_mut("providers")
        .and_then(|value| value.get_mut("groq"))
        .and_then(Value::as_object_mut)
        .and_then(|provider| provider.get_mut("model"))
    {
        *model = Value::String(new.clone());
    }
    if let Some(routes) = settings.get_mut("routes").and_then(Value::as_array_mut) {
        for route in routes {
            let groq_route = route.get("provider").and_then(Value::as_str) == Some("groq");
            if groq_route && route.get("model").and_then(Value::as_str) == Some(old.as_str()) {
                if let Some(route) = route.as_object_mut() {
                    route.insert("model".into(), Value::String(new.clone()));
                }
            }
        }
    }
    if let Some(models) = settings
        .get_mut("role_route_models")
        .and_then(Value::as_object_mut)
    {
        for (role, values) in models {
            if groq_roles.iter().any(|allowed| allowed == role) {
                if let Some(items) = values.as_array_mut() {
                    for item in items {
                        if item.as_str() == Some(old.as_str()) {
                            *item = Value::String(new.clone());
                        }
                    }
                }
            }
        }
    }
    warnings.push(format!("Retired provider model reference migrated: {old}"));
}

pub(super) fn migrate_v2_to_v3(settings: &mut Value, warnings: &mut Vec<String>) {
    let ollama_disabled = settings
        .get("providers")
        .and_then(|value| value.get("ollama"))
        .and_then(|value| value.get("enabled"))
        .and_then(Value::as_bool)
        == Some(false);
    if !ollama_disabled {
        return;
    }
    let mut changed = 0usize;
    if let Some(routes) = settings.get_mut("routes").and_then(Value::as_array_mut) {
        for route in routes {
            let is_ollama = route.get("provider").and_then(Value::as_str) == Some("ollama");
            let enabled = route
                .get("enabled")
                .and_then(Value::as_bool)
                .unwrap_or(true);
            if is_ollama && enabled {
                if let Some(route) = route.as_object_mut() {
                    route.insert("enabled".into(), Value::Bool(false));
                    changed += 1;
                }
            }
        }
    }
    if changed > 0 {
        warnings.push(format!(
            "Disabled {changed} Ollama routes because the provider is disabled."
        ));
    }
}

pub(super) fn migrate_v3_to_v4(settings: &mut Value) {
    remove_keys(
        settings,
        &[
            "api_registry",
            "ollama_models",
            "model_catalog_refreshed_at",
            "model_tests",
        ],
    );
}

pub(super) fn migrate_v6_to_v7(settings: &mut Value, warnings: &mut Vec<String>) {
    let had_notes = settings
        .as_object_mut()
        .and_then(|object| object.remove("route_notes"))
        .is_some_and(|value| !value.is_null());
    if had_notes {
        warnings.push("Temporary route-health notes were removed from persistent settings.".into());
    }
}

pub(super) fn migrate_v7_to_v8(
    settings: &mut Value,
    schema: &SettingsSchema,
    warnings: &mut Vec<String>,
) {
    if settings.get("network_policy").and_then(Value::as_str) != Some("local_only") {
        return;
    }
    let allowlists = settings
        .get("role_provider_allowlist")
        .and_then(Value::as_object);
    let surface = allowlists.and_then(|map| map.get("surface"));
    let should_migrate = match surface {
        Some(Value::Array(values)) => values.len() == 1 && values[0].as_str() == Some("ollama"),
        Some(Value::Null) | None => true,
        Some(_) => false,
    };
    if !should_migrate {
        return;
    }
    let _ = write_path(
        settings,
        "network_policy",
        Value::String("cloud_permitted".into()),
    );
    if let Some(default_surface) =
        read_path(&schema.defaults, "role_provider_allowlist.surface").cloned()
    {
        let _ = write_path(settings, "role_provider_allowlist.surface", default_surface);
    }
    warnings.push("Untouched factory network policy migrated to cloud_permitted.".into());
}

/// OWN-006: the Voice profile bucket has one key, `character_voice`. A legacy
/// `character_tts_profiles` object is merged in (existing `character_voice` fields win), then retired.
pub(super) fn migrate_v11_to_v12(settings: &mut Value) {
    let Some(object) = settings.as_object_mut() else {
        return;
    };
    let Some(legacy) = object.remove("character_tts_profiles") else {
        return;
    };
    let Some(legacy) = legacy.as_object() else {
        return;
    };
    let target = object
        .entry("character_voice")
        .or_insert_with(|| Value::Object(Map::new()));
    let Some(target) = target.as_object_mut() else {
        return;
    };
    for (character, profile) in legacy {
        match (target.get_mut(character), profile.as_object()) {
            (None, _) => {
                target.insert(character.clone(), profile.clone());
            }
            (Some(Value::Object(existing)), Some(old)) => {
                for (field, value) in old {
                    existing
                        .entry(field.clone())
                        .or_insert_with(|| value.clone());
                }
            }
            _ => {}
        }
    }
}

pub(super) fn migrate_v9_to_v10(settings: &mut Value, schema: &SettingsSchema) {
    for key in UI_ACCESSIBILITY_KEYS {
        if read_path(settings, key).is_none() {
            if let Some(default) = read_path(&schema.defaults, key).cloned() {
                let _ = write_path(settings, key, default);
            }
        }
    }
}

pub(super) fn remove_keys(target: &mut Value, keys: &[&str]) {
    if let Some(object) = target.as_object_mut() {
        for key in keys {
            object.remove(*key);
        }
    }
}

/// Promote the previous default Live model to Gemini 4 Live while preserving explicit
/// non-default model choices. Gemini 3.8 Live is retained as the transport fallback.
pub(super) fn migrate_v13_to_v14(settings: &mut Value, warnings: &mut Vec<String>) {
    if settings.get("gemini_live_model").and_then(Value::as_str) == Some("gemini-3.8-live") {
        if let Some(object) = settings.as_object_mut() {
            object.insert(
                "gemini_live_model".into(),
                Value::String("gemini-4-live".into()),
            );
            warnings.push(
                "Legacy Gemini Live default staged for v15 migration to Gemini Live 1.".into(),
            );
        }
    }
}

/// Promote either legacy Live model to Gemini Live 1, preserving any other
/// explicit owner-selected model. No legacy Live model is an automatic fallback.
pub(super) fn migrate_v14_to_v15(settings: &mut Value, warnings: &mut Vec<String>) {
    let legacy_live_model = settings
        .get("gemini_live_model")
        .and_then(Value::as_str)
        .map(|model| matches!(model, "gemini-4-live" | "gemini-3.8-live"))
        .unwrap_or(false);
    if legacy_live_model {
        if let Some(object) = settings.as_object_mut() {
            object.insert(
                "gemini_live_model".into(),
                Value::String("gemini-live-1".into()),
            );
            warnings.push("Legacy Gemini Live model migrated to Gemini Live 1.".into());
        }
    }
}

/// Upgrade settings that already reached v15 before the Live 1 migration was deployed.
/// Keep custom model IDs, but eliminate both former automatic Live model IDs.
pub(super) fn migrate_v15_to_v16(settings: &mut Value, warnings: &mut Vec<String>) {
    let legacy_live_model = settings
        .get("gemini_live_model")
        .and_then(Value::as_str)
        .map(|model| matches!(model, "gemini-4-live" | "gemini-3.8-live"))
        .unwrap_or(false);
    if legacy_live_model {
        if let Some(object) = settings.as_object_mut() {
            object.insert(
                "gemini_live_model".into(),
                Value::String("gemini-live-1".into()),
            );
            warnings.push("Legacy Gemini Live model migrated to Gemini Live 1.".into());
        }
    }
}

/// Remove settings that belonged to the retired News/AIWU and Research Safe Fetch capabilities.
pub(super) fn migrate_v16_to_v17(settings: &mut Value) {
    remove_keys(
        settings,
        &[
            "news_feed_enabled",
            "news_feed_interval_hours",
            "news_health_region",
            "web_research",
            "web_research_max_searches",
            "web_research_max_pages",
            "web_research_max_seconds",
            "web_research_max_chars",
            "web_read_timeout",
            "web_read_max_mb",
            "web_max_redirects",
        ],
    );
}

#[cfg(test)]
mod gemini_live_model_migration_tests {
    use super::{
        migrate_v13_to_v14, migrate_v14_to_v15, migrate_v15_to_v16, migrate_v16_to_v17,
        SettingsSchema,
    };
    use serde_json::json;

    #[test]
    fn v13_legacy_live_default_is_promoted_then_migrated_to_live_1() {
        let mut settings = json!({"gemini_live_model": "gemini-3.8-live"});
        let mut warnings = Vec::new();

        migrate_v13_to_v14(&mut settings, &mut warnings);
        assert_eq!(settings["gemini_live_model"], "gemini-4-live");

        migrate_v14_to_v15(&mut settings, &mut warnings);
        assert_eq!(settings["gemini_live_model"], "gemini-live-1");
        assert_eq!(warnings.len(), 2);
        assert!(warnings[0].contains("staged for v15 migration"));
        assert!(warnings[1].contains("Legacy Gemini Live model migrated"));
    }

    #[test]
    fn v13_custom_live_model_is_preserved() {
        let mut settings = json!({"gemini_live_model": "owner-custom-live"});
        let mut warnings = Vec::new();

        migrate_v13_to_v14(&mut settings, &mut warnings);

        assert_eq!(settings["gemini_live_model"], "owner-custom-live");
        assert!(warnings.is_empty());
    }

    #[test]
    fn v14_default_live_model_is_promoted_to_gemini_live_1() {
        let mut settings = json!({"gemini_live_model": "gemini-4-live"});
        let mut warnings = Vec::new();

        migrate_v14_to_v15(&mut settings, &mut warnings);

        assert_eq!(settings["gemini_live_model"], "gemini-live-1");
        assert_eq!(warnings.len(), 1);
        assert!(warnings[0].contains("Legacy Gemini Live model migrated"));
    }

    #[test]
    fn v14_legacy_gemini_38_live_model_is_promoted_to_live_1() {
        let mut settings = json!({"gemini_live_model": "gemini-3.8-live"});
        let mut warnings = Vec::new();

        migrate_v14_to_v15(&mut settings, &mut warnings);

        assert_eq!(settings["gemini_live_model"], "gemini-live-1");
        assert_eq!(warnings.len(), 1);
        assert!(warnings[0].contains("Legacy Gemini Live model migrated"));
    }

    #[test]
    fn v14_custom_live_model_is_preserved() {
        let mut settings = json!({"gemini_live_model": "owner-custom-live"});
        let mut warnings = Vec::new();

        migrate_v14_to_v15(&mut settings, &mut warnings);

        assert_eq!(settings["gemini_live_model"], "owner-custom-live");
        assert!(warnings.is_empty());
    }

    #[test]
    fn v15_legacy_gemini_4_and_38_live_models_are_promoted_to_live_1() {
        for legacy in ["gemini-4-live", "gemini-3.8-live"] {
            let mut settings = json!({"gemini_live_model": legacy});
            let mut warnings = Vec::new();

            migrate_v15_to_v16(&mut settings, &mut warnings);

            assert_eq!(settings["gemini_live_model"], "gemini-live-1");
            assert_eq!(warnings.len(), 1);
            assert!(warnings[0].contains("Legacy Gemini Live model migrated"));
        }
    }

    #[test]
    fn v15_custom_live_model_is_preserved() {
        let mut settings = json!({"gemini_live_model": "owner-custom-live"});
        let mut warnings = Vec::new();

        migrate_v15_to_v16(&mut settings, &mut warnings);

        assert_eq!(settings["gemini_live_model"], "owner-custom-live");
        assert!(warnings.is_empty());
    }

    #[test]
    fn v16_to_v17_removes_retired_news_and_research_settings() {
        let mut settings = json!({
            "news_feed_enabled": true,
            "news_feed_interval_hours": 4,
            "news_health_region": {"city": "X", "country": "Y"},
            "web_research": true,
            "web_research_max_searches": 8,
            "web_research_max_pages": 10,
            "web_research_max_seconds": 90,
            "web_research_max_chars": 9000,
            "web_read_timeout": 15,
            "web_read_max_mb": 2.5,
            "web_max_redirects": 4,
            "web_search": true,
            "web_fallback": true,
            "gemini_live_model": "gemini-live-1",
            "character_voice": {"kira": {"voice": "voice-kira"}}
        });

        migrate_v16_to_v17(&mut settings);

        for key in [
            "news_feed_enabled",
            "news_feed_interval_hours",
            "news_health_region",
            "web_research",
            "web_research_max_searches",
            "web_research_max_pages",
            "web_research_max_seconds",
            "web_research_max_chars",
            "web_read_timeout",
            "web_read_max_mb",
            "web_max_redirects",
        ] {
            assert!(settings.get(key).is_none(), "retired key remained: {key}");
        }
        assert_eq!(settings["web_search"], true);
        assert_eq!(settings["web_fallback"], true);
        assert_eq!(settings["gemini_live_model"], "gemini-live-1");
        assert_eq!(settings["character_voice"]["kira"]["voice"], "voice-kira");
    }

    #[test]
    fn current_schema_defaults_to_gemini_live_1() {
        let schema = SettingsSchema::current().expect("compiled settings schema");
        assert_eq!(
            schema
                .defaults
                .get("gemini_live_model")
                .and_then(serde_json::Value::as_str),
            Some("gemini-live-1"),
        );
        assert_eq!(
            schema
                .defaults
                .get("settings_version")
                .and_then(serde_json::Value::as_u64),
            Some(17)
        );
    }
}
