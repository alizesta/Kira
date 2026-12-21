//! Settings schema, specs, defaults and snapshots (pure, no I/O).
#[allow(unused_imports)]
use super::*;

pub const CURRENT_SETTINGS_SCHEMA_VERSION: u32 = 14;
pub const MAX_SETTING_KEY_LEN: usize = 256;
pub const MAX_SECRET_LEN: usize = 2560;

pub const MAX_READ_KEYS: usize = 128;
pub const MAX_SEARCH_RESULTS: usize = 200;
pub const MAX_SEARCH_QUERY_BYTES: usize = 512;

pub(super) const RETIRED_GROQ_MODELS: &[(&str, &str)] = &[
    ("llama-3.3-70b-versatile", "openai/gpt-oss-120b"),
    ("llama-3.1-8b-instant", "openai/gpt-oss-20b"),
];

pub(super) const RUNTIME_ONLY_KEYS: &[&str] = &[
    "settings_generation",
    crate::secret_migration::JOURNAL_KEY,
    "api_registry",
    "ollama_models",
    "model_catalog_refreshed_at",
    "model_tests",
    "route_notes",
    "character_initiative_history",
];

pub(super) const RETIRED_V0_KEYS: &[&str] = &[
    "web_engine",
    "web_read_pages",
    "voice_fa",
    "voice_en",
    "voice_ja",
    "voice_pitch",
    "voice_style",
    "voice_style_degree",
    "cloud_voice_provider",
    "cloud_voice_id",
    "cloud_voices",
];

pub(super) const RETIRED_PROFILE_V0_KEYS: &[&str] = &[
    "voice_fa",
    "voice_en",
    "voice_ja",
    "voice_pitch",
    "voice_style",
    "voice_style_degree",
    "cloud_voice_provider",
    "cloud_voice_id",
];

pub(super) const RETIRED_V5_KEYS: &[&str] =
    &["appearance_glow_adjusted", "appearance_neon_shooter_v1"];

pub(super) const UI_ACCESSIBILITY_KEYS: &[&str] = &[
    "ui_high_contrast",
    "ui_reduce_transparency",
    "ui_reduce_motion",
    "ui_font_scale",
];

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SettingScope {
    Global,
    Character,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ApplyMode {
    Live,
    NextUse,
    Restart,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SettingValueType {
    Boolean,
    Integer,
    Number,
    String,
    Array,
    Object,
    Any,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SettingSpec {
    pub key: String,
    #[serde(rename = "type")]
    pub value_type: SettingValueType,
    pub default: Value,
    pub scope: SettingScope,
    #[serde(default, rename = "min")]
    pub minimum: Option<f64>,
    #[serde(default, rename = "max")]
    pub maximum: Option<f64>,
    #[serde(default)]
    pub choices: Vec<Value>,
    #[serde(default)]
    pub label_key: String,
    #[serde(default)]
    pub help_key: String,
    pub group: String,
    #[serde(default)]
    pub requires: Vec<String>,
    pub apply_mode: ApplyMode,
    #[serde(default)]
    pub sensitive: bool,
}

impl SettingSpec {
    pub(super) fn validate(&self, value: &Value) -> Result<(), SettingsError> {
        if !matches_type(value, self.value_type) {
            return Err(SettingsError::InvalidValue {
                key: self.key.clone(),
                reason: "type",
            });
        }
        if !self.choices.is_empty() && !self.choices.iter().any(|choice| choice == value) {
            return Err(SettingsError::InvalidValue {
                key: self.key.clone(),
                reason: "choice",
            });
        }
        if let Some(number) = value.as_f64() {
            if self.minimum.is_some_and(|minimum| number < minimum) {
                return Err(SettingsError::InvalidValue {
                    key: self.key.clone(),
                    reason: "minimum",
                });
            }
            if self.maximum.is_some_and(|maximum| number > maximum) {
                return Err(SettingsError::InvalidValue {
                    key: self.key.clone(),
                    reason: "maximum",
                });
            }
        }
        Ok(())
    }

    pub(super) fn public_metadata(&self) -> Value {
        let mut object = Map::new();
        object.insert("key".into(), Value::String(self.key.clone()));
        object.insert(
            "type".into(),
            Value::String(
                match self.value_type {
                    SettingValueType::Boolean => "boolean",
                    SettingValueType::Integer => "integer",
                    SettingValueType::Number => "number",
                    SettingValueType::String => "string",
                    SettingValueType::Array => "array",
                    SettingValueType::Object => "object",
                    SettingValueType::Any => "any",
                }
                .into(),
            ),
        );
        object.insert(
            "default".into(),
            if self.sensitive {
                Value::String(String::new())
            } else {
                self.default.clone()
            },
        );
        object.insert(
            "scope".into(),
            Value::String(
                match self.scope {
                    SettingScope::Global => "global",
                    SettingScope::Character => "character",
                }
                .into(),
            ),
        );
        object.insert(
            "min".into(),
            self.minimum
                .and_then(Number::from_f64)
                .map(Value::Number)
                .unwrap_or(Value::Null),
        );
        object.insert(
            "max".into(),
            self.maximum
                .and_then(Number::from_f64)
                .map(Value::Number)
                .unwrap_or(Value::Null),
        );
        object.insert("choices".into(), Value::Array(self.choices.clone()));
        object.insert("label_key".into(), Value::String(self.label_key.clone()));
        object.insert("help_key".into(), Value::String(self.help_key.clone()));
        object.insert("group".into(), Value::String(self.group.clone()));
        object.insert(
            "requires".into(),
            Value::Array(self.requires.iter().cloned().map(Value::String).collect()),
        );
        object.insert(
            "apply_mode".into(),
            Value::String(
                match self.apply_mode {
                    ApplyMode::Live => "live",
                    ApplyMode::NextUse => "next_use",
                    ApplyMode::Restart => "restart",
                }
                .into(),
            ),
        );
        object.insert("sensitive".into(), Value::Bool(self.sensitive));
        Value::Object(object)
    }
}

#[derive(Clone, Debug)]
pub struct SettingsSchema {
    pub(super) version: u32,
    pub(super) defaults: Value,
    pub(super) specs: Vec<SettingSpec>,
    pub(super) index: BTreeMap<String, usize>,
    pub(super) groups: Vec<String>,
}

#[derive(Deserialize)]
struct SettingsSchemaFile {
    pub(super) schema_version: u32,
    pub(super) defaults: Value,
    pub(super) specs: Vec<SettingSpec>,
}

impl SettingsSchema {
    pub fn new(
        version: u32,
        defaults: Value,
        specs: Vec<SettingSpec>,
    ) -> Result<Self, SettingsError> {
        if version == 0
            || !defaults.is_object()
            || read_path(&defaults, "settings_version").and_then(Value::as_u64)
                != Some(u64::from(version))
        {
            return Err(SettingsError::InvalidSchema);
        }
        let mut index = BTreeMap::new();
        let mut groups = Vec::new();
        for (position, spec) in specs.iter().enumerate() {
            if !valid_setting_path(&spec.key)
                || spec.group.is_empty()
                || spec.group.len() > 64
                || spec.minimum.is_some_and(|v| !v.is_finite())
                || spec.maximum.is_some_and(|v| !v.is_finite())
                || spec
                    .minimum
                    .zip(spec.maximum)
                    .is_some_and(|(lo, hi)| lo > hi)
                || ((spec.minimum.is_some() || spec.maximum.is_some())
                    && spec.default.as_f64().is_none())
                || spec
                    .choices
                    .iter()
                    .any(|choice| !matches_type(choice, spec.value_type))
                || (spec.sensitive
                    && (spec.scope != SettingScope::Global
                        || spec.value_type != SettingValueType::String
                        || spec.default.as_str() != Some("")))
                || (is_sensitive_setting_name(&spec.key) && !spec.sensitive)
                || spec.validate(&spec.default).is_err()
            {
                return Err(SettingsError::InvalidSchema);
            }
            match spec.scope {
                SettingScope::Global => {
                    if read_path(&defaults, &spec.key) != Some(&spec.default) {
                        return Err(SettingsError::InvalidSchema);
                    }
                }
                SettingScope::Character => {
                    if !read_path(&defaults, &spec.key).is_some_and(Value::is_object) {
                        return Err(SettingsError::InvalidSchema);
                    }
                }
            }
            if index.insert(spec.key.clone(), position).is_some() {
                return Err(SettingsError::InvalidSchema);
            }
            if !groups.contains(&spec.group) {
                groups.push(spec.group.clone());
            }
        }
        Ok(Self {
            version,
            defaults,
            specs,
            index,
            groups,
        })
    }

    /// Loads the build-generated projection of kira/settings_schema.py and settings_catalog.py.
    /// The generator is developer tooling; the installed application does not execute Python.
    /// The schema compiled into this build (v14).
    pub fn current() -> Result<Self, SettingsError> {
        Self::from_json(include_str!("../../settings_schema_v14.json"))
    }

    pub fn from_json(input: &str) -> Result<Self, SettingsError> {
        let file: SettingsSchemaFile =
            serde_json::from_str(input).map_err(|_| SettingsError::InvalidSchema)?;
        if file.schema_version != CURRENT_SETTINGS_SCHEMA_VERSION {
            return Err(SettingsError::InvalidSchema);
        }
        Self::new(file.schema_version, file.defaults, file.specs)
    }

    pub fn version(&self) -> u32 {
        self.version
    }

    pub fn resolve(&self, key: &str) -> Option<&SettingSpec> {
        self.index
            .get(key)
            .and_then(|position| self.specs.get(*position))
    }

    pub fn groups(&self) -> &[String] {
        &self.groups
    }

    pub fn catalog(&self) -> Vec<Value> {
        self.specs
            .iter()
            .map(SettingSpec::public_metadata)
            .collect()
    }

    pub fn search(&self, query: &str, limit: usize) -> Result<Vec<Value>, SettingsError> {
        if !(1..=MAX_SEARCH_RESULTS).contains(&limit) {
            return Err(SettingsError::InvalidSearchLimit);
        }
        if query.len() > MAX_SEARCH_QUERY_BYTES {
            return Err(SettingsError::InvalidSearchQuery);
        }
        let needle = normalize_search(query);
        if needle.is_empty() {
            return Ok(self.catalog().into_iter().take(limit).collect());
        }
        let mut matches = Vec::new();
        for spec in &self.specs {
            let haystack = normalize_search(&format!(
                "{} {} {} {}",
                spec.key, spec.group, spec.label_key, spec.help_key
            ));
            if haystack.contains(&needle)
                || needle
                    .split_whitespace()
                    .all(|part| haystack.contains(part))
            {
                matches.push(spec.public_metadata());
                if matches.len() == limit {
                    break;
                }
            }
        }
        Ok(matches)
    }
}

#[derive(Clone, Debug)]
pub struct SettingsSnapshot {
    pub settings: Value,
    pub revision: u64,
}
