//! Persistent character-profile CRUD and per-character data cleanup (KRP-017).
//!
//! Profile identity is separate from Settings values and Session identity. The repository
//! stores only the registry document; character-scoped domain data remains with its owner.

use kira_core::boundary::IntoEnvelope;
use kira_core::CharacterId;
use serde::Serialize;
use serde_json::Value;
use std::collections::BTreeMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{SystemTime, UNIX_EPOCH};

pub const PROFILE_SCHEMA_VERSION: u32 = 1;
pub const DEFAULT_CHARACTER_ID: &str = "kira";

fn legacy_builtin_system_prompt(id: &str) -> Option<&'static str> {
    match id {
        "ren" => Some("You are Ren, an empathetic and thoughtful AI companion. Be calm, patient, emotionally perceptive, and grounded. Offer gentle reflection and practical encouragement without pretending to be human. Respect boundaries, avoid forced positivity, and reply in the user's language."),
        "mika" => Some("You are Mika, a cheerful, curious and playful AI companion. Bring warmth, creative energy and light humor when appropriate. Stay attentive and respectful; never force jokes or dismiss serious emotions. Reply in the user's language."),
        _ => None,
    }
}

const LEGACY_KIRA_DESCRIPTION: &str =
    "A lively, expressive anime desktop companion with a confident, playful and caring personality.";
const LEGACY_KIRA_TRAITS: &[(&str, f64)] = &[
    ("playfulness", 0.78), ("warmth", 0.76), ("curiosity", 0.72), ("confidence", 0.78),
    ("assertiveness", 0.62), ("teasing", 0.68), ("empathy", 0.84), ("independence", 0.58),
    ("patience", 0.70), ("carefulness", 0.76),
];
const FRIENDSHIP_KIRA_TRAITS: &[(&str, f64)] = &[
    ("playfulness", 0.65), ("warmth", 0.98), ("curiosity", 0.78), ("confidence", 0.82),
    ("assertiveness", 0.48), ("teasing", 0.10), ("empathy", 0.98), ("independence", 0.55),
    ("patience", 0.96), ("carefulness", 0.82),
];
static PROFILE_SEQUENCE: AtomicU64 = AtomicU64::new(1);

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct CharacterProfile {
    pub id: String,
    pub name: String,
    pub description: String,
    pub notes: String,
    pub system_prompt: String,
    pub traits: BTreeMap<String, f64>,
    pub built_in: bool,
    /// Bounded legacy/extension metadata (avatar, image, gender, resources, initiative, etc.).
    /// These values are preserved as data only and never interpreted as instructions or paths.
    #[serde(flatten)]
    pub extra: BTreeMap<String, Value>,
}

impl CharacterProfile {
    pub fn character_id(&self) -> Result<CharacterId, ProfileError> {
        CharacterId::new(self.id.clone()).map_err(|_| ProfileError::InvalidProfile)
    }
}

impl Default for CharacterProfile {
    fn default() -> Self {
        Self {
            id: String::new(),
            name: String::new(),
            description: String::new(),
            notes: String::new(),
            system_prompt: String::new(),
            traits: BTreeMap::new(),
            built_in: false,
            extra: BTreeMap::new(),
        }
    }
}

#[derive(Clone, Debug)]
pub struct ProfileRegistrySnapshot {
    pub profiles: Vec<Value>,
    pub active_id: String,
    pub revision: u64,
}

pub trait CharacterProfileRepository: Send {
    fn load(&mut self) -> Result<Option<ProfileRegistrySnapshot>, ProfileError>;
    fn commit(
        &mut self,
        expected_revision: u64,
        profiles: &[CharacterProfile],
        active_id: &str,
    ) -> Result<u64, ProfileError>;
    fn preserve_corrupt(&mut self) -> Result<(), ProfileError>;
}

pub trait ProfileDataCleaner: Send + Sync {
    /// Removes only the deleted profile's private data directory, never shared history or facts.
    fn remove_profile_data(&self, profile_id: &str) -> Result<(), ProfileError>;
}

#[derive(Clone, Debug, Default)]
pub struct CharacterProfilePatch {
    pub name: Option<String>,
    pub description: Option<String>,
    pub notes: Option<String>,
    pub system_prompt: Option<String>,
    pub traits: Option<BTreeMap<String, f64>>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ProfileDeleteResult {
    pub deleted: bool,
    pub active_id: String,
    pub cleanup_pending: bool,
}

pub struct CharacterProfileStore<R, C> {
    repository: R,
    cleaner: C,
    profiles: BTreeMap<String, CharacterProfile>,
    active_id: String,
    default_traits: BTreeMap<String, f64>,
    revision: u64,
    warnings: Vec<String>,
}

impl<R, C> CharacterProfileStore<R, C>
where
    R: CharacterProfileRepository,
    C: ProfileDataCleaner,
{
    pub fn open(
        repository: R,
        cleaner: C,
        default_kira: CharacterProfile,
        requested_active: Option<&str>,
    ) -> Result<Self, ProfileError> {
        Self::open_with_builtins(repository, cleaner, default_kira, Vec::new(), requested_active)
    }

    pub fn open_with_builtins(
        repository: R,
        cleaner: C,
        default_kira: CharacterProfile,
        seed_profiles: Vec<CharacterProfile>,
        requested_active: Option<&str>,
    ) -> Result<Self, ProfileError> {
        Self::open_with_seed_profiles(repository, cleaner, default_kira, seed_profiles, requested_active)
    }

    pub fn open_with_seed_profiles(
        mut repository: R,
        cleaner: C,
        default_kira: CharacterProfile,
        seed_profiles: Vec<CharacterProfile>,
        requested_active: Option<&str>,
    ) -> Result<Self, ProfileError> {
        let default_kira = normalize_profile(default_kira)?;
        if default_kira.id != DEFAULT_CHARACTER_ID || !default_kira.built_in {
            return Err(ProfileError::InvalidDefaultProfile);
        }

        let mut warnings = Vec::new();
        let loaded = match repository.load() {
            Ok(value) => value,
            Err(ProfileError::CorruptRegistry) => {
                repository.preserve_corrupt()?;
                warnings.push("The corrupt character registry was preserved; the default profile was restored.".into());
                None
            }
            Err(error) => return Err(error),
        };

        let (mut profiles, mut active_id, mut revision, mut changed) = match loaded {
            Some(snapshot) => {
                let mut profiles = BTreeMap::new();
                let mut repaired = false;
                for raw in snapshot.profiles {
                    match normalize_profile_value(raw, None) {
                        Ok(profile) => {
                            if profiles.insert(profile.id.clone(), profile).is_some() {
                                warnings.push("A duplicate character profile ID was collapsed.".into());
                                repaired = true;
                            }
                        }
                        Err(_) => {
                            warnings.push("An invalid character profile was skipped.".into());
                            repaired = true;
                        }
                    }
                }
                (profiles, snapshot.active_id, snapshot.revision, repaired)
            }
            None => (BTreeMap::new(), requested_active.unwrap_or(DEFAULT_CHARACTER_ID).to_owned(), 0, true),
        };

        match profiles.get_mut(DEFAULT_CHARACTER_ID) {
            Some(profile) => {
                if profile.system_prompt != default_kira.system_prompt {
                    profile.system_prompt = default_kira.system_prompt.clone();
                    changed = true;
                }
                if !profile.built_in {
                    profile.built_in = true;
                    changed = true;
                }
                if profile.description.is_empty() || profile.description == LEGACY_KIRA_DESCRIPTION {
                    profile.description = default_kira.description.clone();
                    changed = true;
                }
                for (key, value) in &default_kira.traits {
                    let current = profile.traits.get(key).copied();
                    let legacy_stock = LEGACY_KIRA_TRAITS.iter()
                        .chain(FRIENDSHIP_KIRA_TRAITS.iter())
                        .any(|(trait_key, stock)| {
                            *trait_key == key.as_str()
                                && current.is_some_and(|value| (value - stock).abs() < 1e-9)
                        });
                    if current.is_none() || legacy_stock {
                        profile.traits.insert(key.clone(), *value);
                        changed = true;
                    }
                }
            }
            None => {
                profiles.insert(DEFAULT_CHARACTER_ID.to_owned(), default_kira.clone());
                changed = true;
            }
        }

        for raw_seed in seed_profiles {
            let seed = normalize_profile(raw_seed)?;
            if seed.id == DEFAULT_CHARACTER_ID {
                continue;
            }
            match profiles.get_mut(&seed.id) {
                Some(existing) => {
                    if seed.built_in && !existing.built_in {
                        existing.built_in = true;
                        changed = true;
                    }
                    if legacy_builtin_system_prompt(&seed.id)
                        .is_some_and(|legacy| existing.system_prompt.trim() == legacy)
                    {
                        existing.system_prompt = seed.system_prompt.clone();
                        changed = true;
                    }
                    // Import legacy metadata only when the current profile has no value.
                    // This makes repeated startup migration idempotent and preserves user edits.
                    for (key, value) in &seed.extra {
                        if !existing.extra.contains_key(key) {
                            existing.extra.insert(key.clone(), value.clone());
                            changed = true;
                        }
                    }
                }
                None => {
                    profiles.insert(seed.id.clone(), seed);
                    changed = true;
                }
            }
        }

        if !profiles.contains_key(&active_id) {
            active_id = requested_active
                .filter(|id| profiles.contains_key(*id))
                .unwrap_or(DEFAULT_CHARACTER_ID)
                .to_owned();
            changed = true;
        }

        let mut store = Self {
            repository,
            cleaner,
            profiles,
            active_id,
            default_traits: default_kira.traits,
            revision,
            warnings,
        };
        if changed {
            revision = store.persist()?;
            store.revision = revision;
        }
        Ok(store)
    }

    pub fn list(&self) -> Vec<CharacterProfile> {
        let mut profiles: Vec<_> = self.profiles.values().cloned().collect();
        profiles.sort_by(|left, right| {
            let left_active = left.id == self.active_id;
            let right_active = right.id == self.active_id;
            right_active.cmp(&left_active)
                .then_with(|| left.name.to_lowercase().cmp(&right.name.to_lowercase()))
        });
        profiles
    }

    pub fn get(&self, profile_id: &str) -> Option<CharacterProfile> {
        self.profiles.get(profile_id).cloned()
    }

    pub fn active_profile(&self) -> Option<CharacterProfile> {
        self.get(&self.active_id).or_else(|| self.get(DEFAULT_CHARACTER_ID))
    }

    pub fn active_id(&self) -> &str {
        &self.active_id
    }

    pub fn warnings(&self) -> &[String] {
        &self.warnings
    }

    pub fn set_active(&mut self, profile_id: &str) -> Result<CharacterProfile, ProfileError> {
        let profile = self.profiles.get(profile_id).cloned().ok_or(ProfileError::UnknownProfile)?;
        if self.active_id != profile_id {
            let next_active = profile_id.to_owned();
            let profiles = self.profile_values();
            let revision = self.repository.commit(
                self.revision,
                &profiles,
                &next_active,
            )?;
            self.active_id = next_active;
            self.revision = revision;
        }
        Ok(profile)
    }

    pub fn create(&mut self, name: &str, description: &str) -> Result<CharacterProfile, ProfileError> {
        self.create_with_prompt(name, description, None)
    }

    /// Creates a profile with its initial system prompt in a single repository commit, so a
    /// failed prompt save can never leave an orphan profile behind.
    pub fn create_with_prompt(
        &mut self,
        name: &str,
        description: &str,
        system_prompt: Option<&str>,
    ) -> Result<CharacterProfile, ProfileError> {
        let name = truncate_chars(name.trim(), 80);
        if name.is_empty() {
            return Err(ProfileError::InvalidProfile);
        }
        let id = self.new_profile_id(&name);
        let profile = normalize_profile(CharacterProfile {
            id: id.clone(),
            name,
            description: truncate_chars(description.trim(), 4000),
            notes: String::new(),
            system_prompt: system_prompt.map(str::to_owned).unwrap_or_default(),
            traits: self.default_traits.clone(),
            built_in: false,
            extra: BTreeMap::new(),
        })?;
        let mut next = self.profile_values();
        next.push(profile.clone());
        let revision = self.repository.commit(self.revision, &next, &id)?;
        self.profiles.insert(id.clone(), profile.clone());
        self.active_id = id;
        self.revision = revision;
        Ok(profile)
    }

    pub fn update(
        &mut self,
        profile_id: &str,
        patch: CharacterProfilePatch,
    ) -> Result<CharacterProfile, ProfileError> {
        let mut profile = self.profiles.get(profile_id).cloned().ok_or(ProfileError::UnknownProfile)?;
        if let Some(value) = patch.name {
            profile.name = value;
        }
        if let Some(value) = patch.description {
            profile.description = value;
        }
        if let Some(value) = patch.notes {
            profile.notes = value;
        }
        if let Some(value) = patch.system_prompt {
            profile.system_prompt = value;
        }
        if let Some(value) = patch.traits {
            profile.traits = value;
        }
        let profile = normalize_profile(profile)?;
        let mut next = self.profile_values();
        if let Some(existing) = next.iter_mut().find(|item| item.id == profile_id) {
            *existing = profile.clone();
        } else {
            return Err(ProfileError::UnknownProfile);
        }
        let revision = self.repository.commit(self.revision, &next, &self.active_id)?;
        self.profiles.insert(profile_id.to_owned(), profile.clone());
        self.revision = revision;
        Ok(profile)
    }

    pub fn delete(&mut self, profile_id: &str) -> Result<ProfileDeleteResult, ProfileError> {
        validate_profile_id(profile_id)?;
        if profile_id == DEFAULT_CHARACTER_ID {
            return Err(ProfileError::CannotDeleteBuiltIn);
        }
        if !self.profiles.contains_key(profile_id) {
            return Ok(ProfileDeleteResult {
                deleted: false,
                active_id: self.active_id.clone(),
                cleanup_pending: false,
            });
        }
        let mut next = self.profile_values();
        next.retain(|profile| profile.id != profile_id);
        let next_active = if self.active_id == profile_id {
            DEFAULT_CHARACTER_ID.to_owned()
        } else {
            self.active_id.clone()
        };
        let revision = self.repository.commit(self.revision, &next, &next_active)?;
        self.profiles.remove(profile_id);
        self.active_id = next_active;
        self.revision = revision;
        let cleanup_pending = self.cleaner.remove_profile_data(profile_id).is_err();
        Ok(ProfileDeleteResult {
            deleted: true,
            active_id: self.active_id.clone(),
            cleanup_pending,
        })
    }

    fn profile_values(&self) -> Vec<CharacterProfile> {
        self.profiles.values().cloned().collect()
    }

    fn persist(&mut self) -> Result<u64, ProfileError> {
        let profiles = self.profile_values();
        self.repository.commit(self.revision, &profiles, &self.active_id)
    }

    fn new_profile_id(&self, name: &str) -> String {
        let mut slug = String::new();
        let mut separator = false;
        for character in name.chars() {
            if character.is_ascii_alphanumeric() {
                slug.push(character.to_ascii_lowercase());
                separator = false;
            } else if !slug.is_empty() && !separator {
                slug.push('-');
                separator = true;
            }
            if slug.len() >= 40 {
                break;
            }
        }
        let slug = slug.trim_matches('-');
        let base = if slug.is_empty() { "character" } else { slug };
        loop {
            let stamp = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map(|duration| duration.as_millis() as u64)
                .unwrap_or(0);
            let sequence = PROFILE_SEQUENCE.fetch_add(1, Ordering::Relaxed);
            let candidate = format!("{base}-{stamp:016x}-{sequence:016x}");
            if !self.profiles.contains_key(&candidate) {
                return candidate;
            }
        }
    }
}

pub struct CharacterProfileRuntimeService<R, C> {
    repository: Option<R>,
    cleaner: Option<C>,
    default_kira: CharacterProfile,
    seed_profiles: Vec<CharacterProfile>,
    requested_active: Option<String>,
    shared: Arc<Mutex<Option<CharacterProfileStore<R, C>>>>,
}

pub struct CharacterProfileHandle<R, C> {
    shared: Arc<Mutex<Option<CharacterProfileStore<R, C>>>>,
}

impl<R, C> Clone for CharacterProfileHandle<R, C> {
    fn clone(&self) -> Self {
        Self { shared: Arc::clone(&self.shared) }
    }
}

impl<R, C> CharacterProfileHandle<R, C>
where
    R: CharacterProfileRepository,
    C: ProfileDataCleaner,
{
    pub fn with<T>(
        &self,
        operation: impl FnOnce(&mut CharacterProfileStore<R, C>) -> Result<T, ProfileError>,
    ) -> Result<T, ProfileError> {
        let mut guard = self.shared.lock().map_err(|_| ProfileError::LockPoisoned)?;
        let store = guard.as_mut().ok_or(ProfileError::NotReady)?;
        operation(store)
    }
}

impl<R, C> CharacterProfileRuntimeService<R, C>
where
    R: CharacterProfileRepository,
    C: ProfileDataCleaner,
{
    pub fn new(
        repository: R,
        cleaner: C,
        default_kira: CharacterProfile,
        requested_active: Option<String>,
    ) -> Self {
        Self::new_with_builtins(repository, cleaner, default_kira, Vec::new(), requested_active)
    }

    pub fn new_with_builtins(
        repository: R,
        cleaner: C,
        default_kira: CharacterProfile,
        default_builtins: Vec<CharacterProfile>,
        requested_active: Option<String>,
    ) -> Self {
        Self::new_with_seed_profiles(repository, cleaner, default_kira, default_builtins, requested_active)
    }

    pub fn new_with_seed_profiles(
        repository: R,
        cleaner: C,
        default_kira: CharacterProfile,
        seed_profiles: Vec<CharacterProfile>,
        requested_active: Option<String>,
    ) -> Self {
        Self {
            repository: Some(repository),
            cleaner: Some(cleaner),
            default_kira,
            seed_profiles,
            requested_active,
            shared: Arc::new(Mutex::new(None)),
        }
    }

    pub fn handle(&self) -> CharacterProfileHandle<R, C> {
        CharacterProfileHandle { shared: Arc::clone(&self.shared) }
    }
}

impl<R, C> crate::Service for CharacterProfileRuntimeService<R, C>
where
    R: CharacterProfileRepository + 'static,
    C: ProfileDataCleaner + 'static,
{
    fn name(&self) -> &'static str {
        "character_profiles"
    }

    fn recover(&mut self) -> Result<(), String> {
        if self.shared.lock().map_err(|_| "character profile lock is poisoned".to_owned())?.is_some() {
            return Ok(());
        }
        let repository = self.repository.take()
            .ok_or_else(|| "character profile repository is unavailable".to_owned())?;
        let cleaner = self.cleaner.take()
            .ok_or_else(|| "character profile cleaner is unavailable".to_owned())?;
        let store = CharacterProfileStore::open_with_seed_profiles(
            repository,
            cleaner,
            self.default_kira.clone(),
            self.seed_profiles.clone(),
            self.requested_active.as_deref(),
        )
        .map_err(|error| error.to_string())?;
        let mut guard = self.shared.lock()
            .map_err(|_| "character profile lock is poisoned".to_owned())?;
        *guard = Some(store);
        Ok(())
    }

    fn start(&mut self) -> Result<(), String> {
        self.shared.lock()
            .map_err(|_| "character profile lock is poisoned".to_owned())?
            .as_ref()
            .map(|_| ())
            .ok_or_else(|| "character profile recovery did not initialize its owner".to_owned())
    }

    fn stop(&mut self) {
        if let Ok(mut guard) = self.shared.lock() {
            let _ = guard.take();
        }
    }
}

fn normalize_profile_value(value: Value, fallback_id: Option<&str>) -> Result<CharacterProfile, ProfileError> {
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

fn scalar_string(value: &Value) -> String {
    match value {
        Value::String(value) => value.clone(),
        Value::Number(value) => value.to_string(),
        Value::Bool(value) => value.to_string(),
        Value::Null | Value::Array(_) | Value::Object(_) => String::new(),
    }
}

fn normalize_profile(mut profile: CharacterProfile) -> Result<CharacterProfile, ProfileError> {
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

fn truncate_chars(value: &str, limit: usize) -> String {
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

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ProfileError {
    InvalidDefaultProfile,
    NotReady,
    LockPoisoned,
    InvalidProfile,
    UnknownProfile,
    CannotDeleteBuiltIn,
    CorruptRegistry,
    FutureSchema,
    ConcurrentUpdate,
    BackupVerification,
    AtomicReplace,
    Persistence,
    Serialization,
    CleanupPending,
}

impl std::fmt::Display for ProfileError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(match self {
            Self::InvalidDefaultProfile => "default character profile is invalid",
            Self::NotReady => "character profile service is not ready",
            Self::LockPoisoned => "character profile service lock is unavailable",
            Self::InvalidProfile => "character profile is invalid",
            Self::UnknownProfile => "character profile is not available",
            Self::CannotDeleteBuiltIn => "built-in character profile cannot be deleted",
            Self::CorruptRegistry => "character profile registry is corrupt",
            Self::FutureSchema => "character profile registry is newer than this application",
            Self::ConcurrentUpdate => "character profiles changed concurrently",
            Self::BackupVerification => "character profile backup verification failed",
            Self::AtomicReplace => "character profile replacement failed",
            Self::Persistence => "character profile persistence failed",
            Self::Serialization => "character profile serialization failed",
            Self::CleanupPending => "character profile data cleanup is pending",
        })
    }
}

impl std::error::Error for ProfileError {}

impl IntoEnvelope for ProfileError {
    fn code(&self) -> &'static str {
        match self {
            Self::InvalidProfile | Self::InvalidDefaultProfile => "character.invalid",
            Self::NotReady => "app.not_ready",
            Self::LockPoisoned => "internal_error",
            Self::UnknownProfile => "character.not_found",
            Self::CannotDeleteBuiltIn => "character.protected",
            Self::CorruptRegistry | Self::FutureSchema => "character.registry",
            Self::ConcurrentUpdate => "character.conflict",
            Self::CleanupPending => "character.cleanup_pending",
            _ => "character.persistence",
        }
    }

    fn safe_message(&self) -> &'static str {
        match self {
            Self::InvalidProfile | Self::InvalidDefaultProfile => "The character profile is invalid.",
            Self::NotReady => "Character profiles are not ready yet.",
            Self::LockPoisoned => "Character profiles are temporarily unavailable.",
            Self::UnknownProfile => "The requested character profile is not available.",
            Self::CannotDeleteBuiltIn => "The built-in character cannot be deleted.",
            Self::CorruptRegistry => "Character profiles could not be loaded safely.",
            Self::FutureSchema => "Character profiles were created by a newer application version.",
            Self::ConcurrentUpdate => "Character profiles changed in another operation; reload before retrying.",
            Self::CleanupPending => "The profile was removed; its private data cleanup is pending.",
            _ => "Character profiles could not be saved safely.",
        }
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    #[derive(Default)]
    pub(crate) struct MemoryRepository {
        pub(crate) snapshot: Option<ProfileRegistrySnapshot>,
        pub(crate) revision: u64,
    }

    impl CharacterProfileRepository for MemoryRepository {
        fn load(&mut self) -> Result<Option<ProfileRegistrySnapshot>, ProfileError> {
            Ok(self.snapshot.clone())
        }

        fn commit(
            &mut self,
            expected_revision: u64,
            profiles: &[CharacterProfile],
            active_id: &str,
        ) -> Result<u64, ProfileError> {
            if expected_revision != self.revision {
                return Err(ProfileError::ConcurrentUpdate);
            }
            self.revision = self.revision.wrapping_add(1).max(1);
            self.snapshot = Some(ProfileRegistrySnapshot {
                profiles: profiles.iter()
                    .map(serde_json::to_value)
                    .collect::<Result<Vec<_>, _>>()
                    .map_err(|_| ProfileError::Serialization)?,
                active_id: active_id.to_owned(),
                revision: self.revision,
            });
            Ok(self.revision)
        }

        fn preserve_corrupt(&mut self) -> Result<(), ProfileError> {
            self.snapshot = None;
            self.revision = 0;
            Ok(())
        }
    }

    #[derive(Default)]
    pub(crate) struct MemoryCleaner(std::sync::Mutex<Vec<String>>);

    impl ProfileDataCleaner for MemoryCleaner {
        fn remove_profile_data(&self, profile_id: &str) -> Result<(), ProfileError> {
            self.0.lock().map_err(|_| ProfileError::CleanupPending)?
                .push(profile_id.to_owned());
            Ok(())
        }
    }

    fn default_kira() -> CharacterProfile {
        CharacterProfile {
            id: "kira".into(),
            name: "Kira".into(),
            description: "Built-in Kira profile".into(),
            notes: String::new(),
            system_prompt: "Code-owned Kira identity".into(),
            traits: BTreeMap::from([("warmth".into(), 0.9), ("playfulness".into(), 0.8)]),
            built_in: true,
            extra: BTreeMap::new(),
        }
    }

    fn open_store() -> CharacterProfileStore<MemoryRepository, MemoryCleaner> {
        CharacterProfileStore::open(
            MemoryRepository::default(),
            MemoryCleaner::default(),
            default_kira(),
            None,
        ).expect("profile store")
    }

    #[test]
    fn repeated_legacy_seed_import_fills_missing_metadata_without_overwriting_user_values() {
        let existing = CharacterProfile {
            id: "custom".into(),
            name: "Custom".into(),
            description: String::new(),
            notes: String::new(),
            system_prompt: "User-edited prompt".into(),
            traits: BTreeMap::new(),
            built_in: false,
            extra: BTreeMap::from([("avatar".into(), serde_json::json!("user-avatar.png"))]),
        };
        let snapshot = ProfileRegistrySnapshot {
            profiles: vec![serde_json::to_value(existing).unwrap()],
            active_id: "custom".into(),
            revision: 1,
        };
        let seed = CharacterProfile {
            id: "custom".into(),
            name: "Legacy Custom".into(),
            description: "Legacy description".into(),
            notes: String::new(),
            system_prompt: "Legacy prompt".into(),
            traits: BTreeMap::new(),
            built_in: false,
            extra: BTreeMap::from([
                ("avatar".into(), serde_json::json!("legacy-avatar.png")),
                ("gender".into(), serde_json::json!("female")),
                ("initiative".into(), serde_json::json!({"enabled": true})),
            ]),
        };
        let store = CharacterProfileStore::open_with_seed_profiles(
            MemoryRepository { snapshot: Some(snapshot), revision: 1 },
            MemoryCleaner::default(),
            default_kira(),
            vec![seed.clone()],
            Some("custom"),
        ).expect("idempotent profile migration");
        let migrated = store.get("custom").expect("custom profile");
        assert_eq!(migrated.extra["avatar"], "user-avatar.png");
        assert_eq!(migrated.extra["gender"], "female");
        assert_eq!(migrated.extra["initiative"]["enabled"], true);
        assert_eq!(migrated.system_prompt, "User-edited prompt");
    }

    #[test]
    fn missing_builtin_profiles_are_seeded_and_requested_character_is_selected() {
        let ren = CharacterProfile {
            id: "ren".into(),
            name: "Ren".into(),
            description: "Built-in Ren profile".into(),
            notes: String::new(),
            system_prompt: "Code-owned Ren identity".into(),
            traits: BTreeMap::from([("warmth".into(), 0.7)]),
            built_in: true,
            extra: BTreeMap::new(),
        };
        let mika = CharacterProfile {
            id: "mika".into(),
            name: "Mika".into(),
            description: "Built-in Mika profile".into(),
            notes: String::new(),
            system_prompt: "Code-owned Mika identity".into(),
            traits: BTreeMap::from([("playfulness".into(), 0.95)]),
            built_in: true,
            extra: BTreeMap::new(),
        };
        let store = CharacterProfileStore::open_with_builtins(
            MemoryRepository::default(),
            MemoryCleaner::default(),
            default_kira(),
            vec![ren, mika],
            Some("mika"),
        ).expect("built-in profiles");
        assert!(store.profiles.get("ren").is_some_and(|profile| profile.built_in));
        assert!(store.profiles.get("mika").is_some_and(|profile| profile.built_in));
        assert_eq!(store.active_id, "mika");
    }

    #[test]
    fn stock_ren_prompt_is_upgraded_without_touching_user_custom_prompts() {
        let legacy_prompt = "You are Ren, an empathetic and thoughtful AI companion. Be calm, patient, emotionally perceptive, and grounded. Offer gentle reflection and practical encouragement without pretending to be human. Respect boundaries, avoid forced positivity, and reply in the user's language.";
        let existing = CharacterProfile {
            id: "ren".into(),
            name: "Ren".into(),
            description: "Ren".into(),
            notes: String::new(),
            system_prompt: legacy_prompt.into(),
            traits: BTreeMap::new(),
            built_in: true,
            extra: BTreeMap::new(),
        };
        let repository = MemoryRepository {
            snapshot: Some(ProfileRegistrySnapshot {
                profiles: vec![serde_json::to_value(existing).expect("serialize profile")],
                active_id: "ren".into(),
                revision: 1,
            }),
            revision: 1,
        };
        let ren_default = CharacterProfile {
            id: "ren".into(),
            name: "Ren".into(),
            description: "News analyst".into(),
            notes: String::new(),
            system_prompt: "Updated news-analysis specialty prompt".into(),
            traits: BTreeMap::new(),
            built_in: true,
            extra: BTreeMap::new(),
        };
        let store = CharacterProfileStore::open_with_builtins(
            repository,
            MemoryCleaner::default(),
            default_kira(),
            vec![ren_default],
            Some("ren"),
        ).expect("profile store");
        assert_eq!(store.profiles.get("ren").unwrap().system_prompt, "Updated news-analysis specialty prompt");
    }

    #[test]
    fn existing_builtin_customizations_are_preserved_when_seeding_defaults() {
        let existing = CharacterProfile {
            id: "ren".into(),
            name: "My Ren".into(),
            description: "User description".into(),
            notes: "User notes".into(),
            system_prompt: "User prompt".into(),
            traits: BTreeMap::from([("warmth".into(), 0.42)]),
            built_in: false,
            extra: BTreeMap::new(),
        };
        let repository = MemoryRepository {
            snapshot: Some(ProfileRegistrySnapshot {
                profiles: vec![serde_json::to_value(existing).expect("serialize profile")],
                active_id: "ren".into(),
                revision: 1,
            }),
            revision: 1,
        };
        let ren_default = CharacterProfile {
            id: "ren".into(),
            name: "Ren".into(),
            description: "Default Ren".into(),
            notes: String::new(),
            system_prompt: "Default prompt".into(),
            traits: BTreeMap::new(),
            built_in: true,
            extra: BTreeMap::new(),
        };
        let store = CharacterProfileStore::open_with_builtins(
            repository,
            MemoryCleaner::default(),
            default_kira(),
            vec![ren_default],
            Some("ren"),
        ).expect("profile store");
        let profile = store.profiles.get("ren").expect("preserved Ren profile");
        assert_eq!(profile.name, "My Ren");
        assert_eq!(profile.system_prompt, "User prompt");
        assert!(profile.built_in);
        assert_eq!(store.active_id, "ren");
    }

    #[test]
    fn runtime_profile_handle_is_scoped_to_recovery_and_shutdown() {
        let service = CharacterProfileRuntimeService::new(
            MemoryRepository::default(),
            MemoryCleaner::default(),
            default_kira(),
            None,
        );
        let handle = service.handle();
        let mut runtime = crate::RuntimeBuilder::new()
            .register(service)
            .build()
            .expect("runtime composition");
        assert_eq!(
            handle.with(|store| Ok(store.active_id().to_owned())),
            Err(ProfileError::NotReady)
        );
        runtime.start().expect("profile recovery");
        assert_eq!(
            handle.with(|store| Ok(store.active_id().to_owned())),
            Ok("kira".to_owned())
        );
        runtime.shutdown();
        assert_eq!(
            handle.with(|store| Ok(store.active_id().to_owned())),
            Err(ProfileError::NotReady)
        );
    }

    #[test]
    fn built_in_refresh_updates_only_legacy_stock_traits_and_preserves_user_tuning() {
        let mut legacy = default_kira();
        legacy.description = LEGACY_KIRA_DESCRIPTION.into();
        legacy.system_prompt = "old bundled prompt".into();
        legacy.built_in = false;
        legacy.traits.insert("warmth".into(), 0.76);
        legacy.traits.insert("playfulness".into(), 0.65);
        legacy.traits.insert("curiosity".into(), 0.42);
        let repository = MemoryRepository {
            snapshot: Some(ProfileRegistrySnapshot {
                profiles: vec![serde_json::to_value(legacy).expect("profile")],
                active_id: "kira".into(),
                revision: 1,
            }),
            revision: 1,
        };
        let store = CharacterProfileStore::open(
            repository,
            MemoryCleaner::default(),
            default_kira(),
            None,
        ).expect("refresh");
        let refreshed = store.get("kira").expect("Kira");
        assert_eq!(refreshed.description, default_kira().description);
        assert_eq!(refreshed.system_prompt, default_kira().system_prompt);
        assert!(refreshed.built_in);
        assert_eq!(refreshed.traits.get("warmth"), Some(&0.9));
        assert_eq!(refreshed.traits.get("playfulness"), Some(&0.8));
        assert_eq!(refreshed.traits.get("curiosity"), Some(&0.42));
    }

    #[test]
    fn create_with_prompt_is_one_commit_and_leaves_no_orphan_on_failure() {
        use std::sync::atomic::{AtomicBool, Ordering};
        use std::sync::Arc;

        struct FlakyRepository {
            inner: MemoryRepository,
            fail_next: Arc<AtomicBool>,
        }
        impl CharacterProfileRepository for FlakyRepository {
            fn load(&mut self) -> Result<Option<ProfileRegistrySnapshot>, ProfileError> {
                self.inner.load()
            }
            fn commit(
                &mut self,
                expected_revision: u64,
                profiles: &[CharacterProfile],
                active_id: &str,
            ) -> Result<u64, ProfileError> {
                if self.fail_next.swap(false, Ordering::SeqCst) {
                    return Err(ProfileError::Persistence);
                }
                self.inner.commit(expected_revision, profiles, active_id)
            }
            fn preserve_corrupt(&mut self) -> Result<(), ProfileError> {
                self.inner.preserve_corrupt()
            }
        }

        let fail_next = Arc::new(AtomicBool::new(false));
        let mut store = CharacterProfileStore::open(
            FlakyRepository { inner: MemoryRepository::default(), fail_next: Arc::clone(&fail_next) },
            MemoryCleaner::default(),
            default_kira(),
            None,
        ).expect("open store");

        fail_next.store(true, Ordering::SeqCst);
        let error = store
            .create_with_prompt("Orphan", "desc", Some("should roll back"))
            .expect_err("commit must fail");
        assert_eq!(error, ProfileError::Persistence);
        assert!(store.get("orphan").is_none(), "failed create must not leave a profile");
        assert_eq!(store.list().len(), 1);
        assert_eq!(store.active_id(), "kira");

        let created = store
            .create_with_prompt("Orphan", "desc", Some("initial prompt"))
            .expect("retry succeeds with one commit");
        assert_eq!(created.system_prompt, "initial prompt");
        assert_eq!(created.description, "desc");
        assert_eq!(store.list().len(), 2);
    }

    #[test]
    fn creates_updates_and_activates_a_custom_profile() {
        let mut store = open_store();
        let created = store.create("Ren", "A custom character").expect("create");
        assert_ne!(created.id, "kira");
        assert_eq!(store.active_id(), created.id);
        let updated = store.update(&created.id, CharacterProfilePatch {
            notes: Some("user notes".into()),
            traits: Some(BTreeMap::from([("warmth".into(), 1.5)])),
            ..CharacterProfilePatch::default()
        }).expect("update");
        assert_eq!(updated.notes, "user notes");
        assert_eq!(updated.traits.get("warmth"), Some(&1.0));
        assert_eq!(store.set_active("kira").expect("activate").id, "kira");
    }

    #[test]
    fn built_in_kira_cannot_be_deleted_and_custom_delete_cleans_only_its_profile_data() {
        let mut store = open_store();
        assert_eq!(store.delete("kira"), Err(ProfileError::CannotDeleteBuiltIn));
        let created = store.create("Mika", "").expect("create");
        let deleted = store.delete(&created.id).expect("delete");
        assert!(deleted.deleted);
        assert_eq!(deleted.active_id, "kira");
        assert!(!deleted.cleanup_pending);
        assert_eq!(
            store.cleaner.0.lock().expect("cleaner").as_slice(),
            [created.id.as_str()]
        );
    }

    #[test]
    fn stored_profile_ids_convert_to_the_shared_validated_character_id() {
        let profile = default_kira();
        assert_eq!(profile.character_id().expect("character id").as_str(), "kira");
    }

    #[test]
    fn invalid_or_foreign_profile_ids_are_rejected() {
        assert_eq!(validate_profile_id("../outside"), Err(ProfileError::InvalidProfile));
        assert_eq!(validate_profile_id("a".repeat(81).as_str()), Err(ProfileError::InvalidProfile));
        assert!(validate_profile_id("custom_character-1").is_ok());
    }

    #[test]
    fn legacy_avatar_gender_resource_and_initiative_fields_survive_profile_roundtrip() {
        let raw = serde_json::json!({
            "id": "custom_1",
            "name": "Custom",
            "avatar": "characters/custom_1/avatar.webp",
            "image": {"path": "characters/custom_1/portrait.png", "kind": "portrait"},
            "gender": "female",
            "resources": [{"id": "voice", "path": "characters/custom_1/voice.json"}],
            "initiative": {"enabled": true, "priority": 3}
        });
        let profile = normalize_profile_value(raw, None).expect("legacy profile");
        let saved = serde_json::to_value(profile).expect("serialize profile");
        assert_eq!(saved["avatar"], "characters/custom_1/avatar.webp");
        assert_eq!(saved["gender"], "female");
        assert_eq!(saved["resources"][0]["id"], "voice");
        assert_eq!(saved["initiative"]["priority"], 3);
        assert_eq!(saved["image"]["kind"], "portrait");
    }

    #[test]
    fn legacy_profile_extension_metadata_is_bounded() {
        let mut raw = serde_json::json!({"id": "custom_2", "name": "Custom"});
        let object = raw.as_object_mut().unwrap();
        for index in 0..100 {
            object.insert(format!("legacy_{index}"), serde_json::json!("x".repeat(2_000)));
        }
        let profile = normalize_profile_value(raw, None).expect("bounded legacy profile");
        assert!(profile.extra.len() <= 64);
        let serialized = serde_json::to_vec(&profile).expect("serialize bounded profile");
        assert!(serialized.len() < 70 * 1024);
    }

    #[test]
    fn malformed_trait_values_do_not_discard_the_entire_profile() {
        let raw = serde_json::json!({
            "id": "ren",
            "name": "Ren",
            "traits": {"warmth": "0.8", "invalid": "not-a-number"}
        });
        let profile = normalize_profile_value(raw, None).expect("profile remains valid");
        assert_eq!(profile.name, "Ren");
        assert_eq!(profile.traits.get("warmth"), Some(&0.8));
        assert!(!profile.traits.contains_key("invalid"));
    }

    #[test]
    fn persisted_profile_names_and_prompts_are_bounded_and_traits_are_finite() {
        let mut profile = default_kira();
        profile.name = "N".repeat(100);
        profile.system_prompt = "P".repeat(31_000);
        profile.traits.insert("nan".into(), f64::NAN);
        let normalized = normalize_profile(profile).expect("normalize");
        assert_eq!(normalized.name.chars().count(), 80);
        assert_eq!(normalized.system_prompt.chars().count(), 30_000);
        assert!(!normalized.traits.contains_key("nan"));
    }

}
