//! OPT-091: Gemini model discovery and the separate Free/Paid/Unknown eligibility catalogue.
//!
//! Two sources are kept apart on purpose. `DiscoveredModel` is what ListModels returned (id,
//! display name, supported methods, limits, thinking flag); it has no tier field, so discovery
//! cannot decide Free or Paid. `eligibility_for` is a curated, versioned table with its source and
//! last-verified date; anything not in it is `Unknown`. No function here makes a generation call.
use crate::usage::FREE_MODELS;
use serde_json::Value;
use std::collections::BTreeMap;
use std::io::Read;
use std::sync::atomic::AtomicBool;
use std::time::Duration;

/// Date the curated eligibility table was last checked against AI Studio and Google's tier docs.
pub const ELIGIBILITY_VERIFIED: &str = "2026-12-20";
pub const ELIGIBILITY_SOURCE: &str = "AI Studio rate-limit page and Google Gemini API pricing (owner-confirmed)";

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Tier {
    Free,
    Paid,
    Unknown,
}

impl Tier {
    pub fn code(self) -> &'static str {
        match self {
            Tier::Free => "free",
            Tier::Paid => "paid",
            Tier::Unknown => "unknown",
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Eligibility {
    pub tier: Tier,
    pub source: &'static str,
    pub verified: &'static str,
}

/// Curated eligibility for one model id. Only models in the owner-confirmed free catalogue are
/// `Free`; every other id, including a model ListModels just returned, is `Unknown`.
pub fn eligibility_for(model_id: &str) -> Eligibility {
    // Google's official Gemini Live API examples require a paid-tier API key for
    // gemini-live-1, including its legacy BidiGenerateContent WebSocket path.
    if model_id == "gemini-live-1" {
        return Eligibility {
            tier: Tier::Paid,
            source: "Google Gemini Live API examples (paid-tier API key required)",
            verified: "2026-12-21",
        };
    }
    if FREE_MODELS.iter().any(|model| model.id == model_id) {
        Eligibility { tier: Tier::Free, source: ELIGIBILITY_SOURCE, verified: ELIGIBILITY_VERIFIED }
    } else {
        Eligibility { tier: Tier::Unknown, source: "not in the curated catalogue", verified: "" }
    }
}

/// One model exactly as ListModels described it. Nothing is inferred: capabilities that the API
/// does not report (modalities, function calling) are not guessed from the name.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct DiscoveredModel {
    /// Without the `models/` prefix.
    pub id: String,
    pub display_name: String,
    /// `supportedGenerationMethods`, for example `generateContent`, `bidiGenerateContent`.
    pub methods: Vec<String>,
    pub input_token_limit: Option<u64>,
    pub output_token_limit: Option<u64>,
    /// The `thinking` flag when the API sent one.
    pub thinking: Option<bool>,
}

impl DiscoveredModel {
    pub fn supports_method(&self, method: &str) -> bool {
        self.methods.iter().any(|m| m == method)
    }
}

/// Parse one ListModels page. Entries without a usable `name` are skipped, not fatal.
pub fn parse_list_models_page(page: &Value) -> (Vec<DiscoveredModel>, Option<String>) {
    let mut models = Vec::new();
    for item in page["models"].as_array().into_iter().flatten() {
        let Some(name) = item["name"].as_str() else { continue };
        let id = name.strip_prefix("models/").unwrap_or(name).trim();
        if id.is_empty() || id.len() > 128 {
            continue;
        }
        models.push(DiscoveredModel {
            id: id.to_owned(),
            display_name: item["displayName"].as_str().unwrap_or(id).chars().take(120).collect(),
            methods: item["supportedGenerationMethods"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|m| m.as_str().map(str::to_owned))
                .take(16)
                .collect(),
            input_token_limit: item["inputTokenLimit"].as_u64(),
            output_token_limit: item["outputTokenLimit"].as_u64(),
            thinking: item["thinking"].as_bool(),
        });
    }
    let next = page["nextPageToken"].as_str().filter(|t| !t.is_empty()).map(str::to_owned);
    (models, next)
}

/// Result of walking every page: whatever was read, plus the failure that stopped it, if any.
#[derive(Debug, Default)]
pub struct Discovery {
    pub models: Vec<DiscoveredModel>,
    pub pages: usize,
    pub error: Option<String>,
    pub truncated: bool,
}

pub const MAX_PAGES: usize = 20;

/// Walk ListModels pages through `fetch(page_token)`. A failing page keeps everything read so
/// far (a partial result is reported, never silently dropped). Duplicate ids across pages are
/// merged; a repeated page token stops the walk.
pub fn discover_all(mut fetch: impl FnMut(Option<&str>) -> Result<Value, String>) -> Discovery {
    let mut out = Discovery::default();
    let mut token: Option<String> = None;
    let mut seen_tokens: Vec<String> = Vec::new();
    loop {
        if out.pages >= MAX_PAGES {
            out.truncated = true;
            break;
        }
        match fetch(token.as_deref()) {
            Ok(page) => {
                out.pages += 1;
                let (models, next) = parse_list_models_page(&page);
                for model in models {
                    if !out.models.iter().any(|known| known.id == model.id) {
                        out.models.push(model);
                    }
                }
                match next {
                    Some(next) if !seen_tokens.contains(&next) => {
                        seen_tokens.push(next.clone());
                        token = Some(next);
                    }
                    _ => break,
                }
            }
            Err(error) => {
                out.error = Some(error);
                break;
            }
        }
    }
    out
}

/// Largest ListModels page body read (a page of ~1000 models is well under this).
const MAX_PAGE_BYTES: u64 = 2 * 1024 * 1024;

/// One authenticated ListModels request through the guarded provider agent. Only the parsed JSON
/// page is returned; errors are short safe codes (`HTTP 403`, `unreachable`, `bad_json`) and never
/// include the key, the URL or any body text.
pub fn fetch_models_page(
    base_url: &str,
    api_key: &str,
    page_token: Option<&str>,
    timeout: Duration,
    allow_loopback: bool,
    allow_public_https: bool,
) -> Result<Value, String> {
    let mut url = url::Url::parse(base_url).map_err(|_| "unreachable".to_owned())?;
    {
        let mut query = url.query_pairs_mut();
        query.append_pair("pageSize", "1000");
        if let Some(token) = page_token {
            query.append_pair("pageToken", token);
        }
    }
    let cancel = AtomicBool::new(false);
    let agent = crate::common::guarded_agent(url.as_str(), timeout, timeout, allow_loopback, allow_public_https, &cancel)
        .map_err(|_| "unreachable".to_owned())?;
    match agent.get(url.as_str()).timeout(timeout).set("x-goog-api-key", api_key).call() {
        Ok(response) => {
            let mut body = Vec::new();
            response
                .into_reader()
                .take(MAX_PAGE_BYTES)
                .read_to_end(&mut body)
                .map_err(|_| "unreachable".to_owned())?;
            serde_json::from_slice(&body).map_err(|_| "bad_json".to_owned())
        }
        Err(ureq::Error::Status(code, _)) => Err(format!("HTTP {code}")),
        Err(ureq::Error::Transport(_)) => Err("unreachable".to_owned()),
    }
}

/// Everything Check All persists: which project each key belongs to (by 1-based key position,
/// the same index the Google key commands use) and one catalogue per project.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct ModelCatalogFile {
    /// Legacy position mapping, retained for migration and UI compatibility.
    pub key_projects: BTreeMap<u32, String>,
    /// Stable SHA-256 fingerprints of credential values mapped to owner-assigned projects.
    /// Fingerprints are identifiers only; raw credentials are never persisted here.
    pub key_fingerprints: BTreeMap<String, String>,
    /// 0 means the legacy positional assignments have not yet been migrated.
    pub key_identity_version: u32,
    pub projects: BTreeMap<String, ProjectCatalog>,
}

pub const DEFAULT_PROJECT: &str = "default";

/// A project label the owner may type: short, no control characters or separators.
pub fn valid_project_label(label: &str) -> bool {
    let label = label.trim();
    !label.is_empty()
        && label.chars().count() <= 40
        && label.chars().all(|c| c.is_alphanumeric() || matches!(c, ' ' | '_' | '-' | '.'))
}

impl ModelCatalogFile {
    pub fn project_for(&self, key_index: u32) -> &str {
        self.key_projects.get(&key_index).map(String::as_str).unwrap_or(DEFAULT_PROJECT)
    }

    pub fn project_for_fingerprint(&self, fingerprint: &str) -> Option<&str> {
        self.key_fingerprints.get(fingerprint).map(String::as_str)
    }

    pub fn set_key_fingerprint(&mut self, fingerprint: &str, label: &str) -> bool {
        if fingerprint.len() != 64 || !fingerprint.bytes().all(|byte| byte.is_ascii_hexdigit())
            || !valid_project_label(label) {
            return false;
        }
        self.key_fingerprints.insert(fingerprint.to_ascii_lowercase(), label.trim().to_owned());
        true
    }

    pub fn set_key_project(&mut self, key_index: u32, label: &str) -> bool {
        if key_index == 0 || !valid_project_label(label) {
            return false;
        }
        self.key_projects.insert(key_index, label.trim().to_owned());
        true
    }

    /// A key was removed: drop its label and shift the labels of the keys after it, so labels
    /// keep following the keys (positions are what the key commands use).
    pub fn forget_key(&mut self, removed_index: u32) {
        self.key_projects = std::mem::take(&mut self.key_projects)
            .into_iter()
            .filter(|(index, _)| *index != removed_index)
            .map(|(index, label)| (if index > removed_index { index - 1 } else { index }, label))
            .collect();
    }

    pub fn catalog_mut(&mut self, project: &str) -> &mut ProjectCatalog {
        self.projects.entry(project.to_owned()).or_insert_with(|| ProjectCatalog::new(project))
    }

    pub fn to_json(&self) -> Value {
        serde_json::json!({
            "version": 1,
            "key_projects": self.key_projects.iter().map(|(i, l)| (i.to_string(), Value::String(l.clone()))).collect::<serde_json::Map<_, _>>(),
            "key_fingerprints": self.key_fingerprints.iter().map(|(fingerprint, label)| (fingerprint.clone(), Value::String(label.clone()))).collect::<serde_json::Map<_, _>>(),
            "key_identity_version": self.key_identity_version,
            "projects": self.projects.values().map(ProjectCatalog::to_json).collect::<Vec<_>>(),
        })
    }

    pub fn from_json(value: &Value) -> Self {
        let mut file = Self::default();
        if value["version"].as_u64() != Some(1) {
            return file;
        }
        for (index, label) in value["key_projects"].as_object().into_iter().flatten() {
            if let (Ok(index), Some(label)) = (index.parse::<u32>(), label.as_str()) {
                file.set_key_project(index, label);
            }
        }
        for (fingerprint, label) in value["key_fingerprints"].as_object().into_iter().flatten() {
            if let Some(label) = label.as_str() {
                file.set_key_fingerprint(fingerprint, label);
            }
        }
        file.key_identity_version = value["key_identity_version"].as_u64()
            .and_then(|version| u32::try_from(version).ok()).unwrap_or(0);
        for item in value["projects"].as_array().into_iter().flatten() {
            let catalog = ProjectCatalog::from_json(item);
            if valid_project_label(&catalog.project) {
                file.projects.insert(catalog.project.clone(), catalog);
            }
        }
        file
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Presence {
    Present,
    /// Not returned by the latest complete discovery; kept so owner choices survive.
    Removed,
}

/// Owner choices and discovery state for one model inside one project.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ModelEntry {
    pub model: DiscoveredModel,
    pub presence: Presence,
    pub enabled: bool,
    /// Lower runs first; `None` = no owner priority.
    pub priority: Option<u32>,
    /// Owner explicitly allows an Unknown/Paid model for fallback.
    pub owner_allowed: bool,
}

/// All models of one Google project (keys in a project share one quota pool).
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct ProjectCatalog {
    pub project: String,
    pub entries: BTreeMap<String, ModelEntry>,
}

impl ProjectCatalog {
    pub fn new(project: &str) -> Self {
        Self { project: project.to_owned(), entries: BTreeMap::new() }
    }

    /// Merge a discovery. New ids start disabled (the owner opts in). Ids missing from a
    /// COMPLETE discovery become `Removed` but keep their owner settings; after a partial one
    /// (error or truncation) nothing is marked removed because the list may be incomplete.
    pub fn merge(&mut self, discovery: &Discovery) {
        for model in &discovery.models {
            self.entries
                .entry(model.id.clone())
                .and_modify(|entry| {
                    entry.model = model.clone();
                    entry.presence = Presence::Present;
                })
                .or_insert_with(|| ModelEntry {
                    model: model.clone(),
                    presence: Presence::Present,
                    enabled: false,
                    priority: None,
                    owner_allowed: false,
                });
        }
        if discovery.error.is_none() && !discovery.truncated {
            for (id, entry) in self.entries.iter_mut() {
                if !discovery.models.iter().any(|model| &model.id == id) {
                    entry.presence = Presence::Removed;
                }
            }
        }
    }

    /// Owner controls; each returns false for an unknown model id.
    pub fn set_enabled(&mut self, id: &str, enabled: bool) -> bool {
        self.entries.get_mut(id).map(|entry| entry.enabled = enabled).is_some()
    }

    pub fn set_priority(&mut self, id: &str, priority: Option<u32>) -> bool {
        self.entries.get_mut(id).map(|entry| entry.priority = priority).is_some()
    }

    pub fn set_owner_allowed(&mut self, id: &str, allowed: bool) -> bool {
        self.entries.get_mut(id).map(|entry| entry.owner_allowed = allowed).is_some()
    }

    /// Versioned JSON for the data directory. It holds model metadata and owner choices only;
    /// no key, no response body. Eligibility is recomputed from the curated table on read, so a
    /// stored file can never carry a tier.
    pub fn to_json(&self) -> Value {
        let entries: Vec<Value> = self
            .entries
            .values()
            .map(|e| {
                serde_json::json!({
                    "id": e.model.id, "display_name": e.model.display_name, "methods": e.model.methods,
                    "input_token_limit": e.model.input_token_limit, "output_token_limit": e.model.output_token_limit,
                    "thinking": e.model.thinking,
                    "present": e.presence == Presence::Present,
                    "enabled": e.enabled, "priority": e.priority, "owner_allowed": e.owner_allowed,
                })
            })
            .collect();
        serde_json::json!({"version": 1, "project": self.project, "models": entries})
    }

    /// Read `to_json` output. Unknown versions and malformed entries yield an empty catalogue
    /// for that project instead of an error, so a bad file never blocks Check All.
    pub fn from_json(value: &Value) -> Self {
        let mut catalog = Self::new(value["project"].as_str().unwrap_or_default());
        if value["version"].as_u64() != Some(1) {
            return catalog;
        }
        for item in value["models"].as_array().into_iter().flatten() {
            let Some(id) = item["id"].as_str().filter(|id| !id.is_empty()) else { continue };
            catalog.entries.insert(
                id.to_owned(),
                ModelEntry {
                    model: DiscoveredModel {
                        id: id.to_owned(),
                        display_name: item["display_name"].as_str().unwrap_or(id).to_owned(),
                        methods: item["methods"].as_array().into_iter().flatten().filter_map(|m| m.as_str().map(str::to_owned)).collect(),
                        input_token_limit: item["input_token_limit"].as_u64(),
                        output_token_limit: item["output_token_limit"].as_u64(),
                        thinking: item["thinking"].as_bool(),
                    },
                    presence: if item["present"].as_bool().unwrap_or(true) { Presence::Present } else { Presence::Removed },
                    enabled: item["enabled"].as_bool().unwrap_or(false),
                    priority: item["priority"].as_u64().and_then(|p| u32::try_from(p).ok()),
                    owner_allowed: item["owner_allowed"].as_bool().unwrap_or(false),
                },
            );
        }
        catalog
    }

    /// General chat fallback excludes models whose documented API is specialised (TTS, ASR,
    /// Live, embeddings, or Decisions). Unknown models remain eligible only when explicitly
    /// owner-allowed and ListModels confirms the requested method.
    pub fn fallback_candidates(&self, method: &str) -> Vec<&ModelEntry> {
        self.fallback_candidates_for("chat", method)
    }

    /// Selects candidates for a workload using both the discovered method and curated API family.
    /// Specialised capabilities never leak into ordinary chat just because an API happens to
    /// expose a GenerateContent method.
    pub fn fallback_candidates_for(&self, workload: &str, method: &str) -> Vec<&ModelEntry> {
        let mut out: Vec<&ModelEntry> = self
            .entries
            .values()
            .filter(|entry| {
                let workload_matches = match capability_for(&entry.model.id) {
                    Some(capability) => capability.workload == workload
                        && capability.api_methods.iter().any(|candidate| *candidate == method),
                    None => workload == "chat",
                };
                entry.presence == Presence::Present
                    && entry.enabled
                    && entry.model.supports_method(method)
                    && workload_matches
                    && (eligibility_for(&entry.model.id).tier == Tier::Free || entry.owner_allowed)
            })
            .collect();
        out.sort_by(|a, b| {
            a.priority
                .unwrap_or(u32::MAX)
                .cmp(&b.priority.unwrap_or(u32::MAX))
                .then_with(|| a.model.id.cmp(&b.model.id))
        });
        out
    }
}


/// Curated API capability evidence kept separate from ListModels discovery. ListModels does not
/// report modalities, tool/function support, API-family routing or session limits; these fields
/// therefore come only from the versioned official-documentation/owner-evidence table below.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct CapabilityEvidence {
    pub model_id: &'static str,
    /// Kira workload key used to prevent specialised endpoints from entering ordinary chat fallback.
    pub workload: &'static str,
    pub api_family: &'static str,
    pub api_methods: &'static [&'static str],
    pub input_modalities: &'static [&'static str],
    pub output_modalities: &'static [&'static str],
    pub function_calling: Option<bool>,
    pub thinking: Option<bool>,
    /// AI Studio Free-tier policy; this is project/tier scoped, not a model-wide platform limit.
    pub free_tier_context_caching: Option<bool>,
    pub context_caching_scope: &'static str,
    pub max_session_seconds: Option<u64>,
    pub session_resumption: Option<bool>,
    pub availability: &'static str,
    pub source: &'static str,
    pub verified: &'static str,
}

pub const CAPABILITY_VERIFIED: &str = "2026-12-21";

/// Source-backed entries for specialised APIs and selected general models. Unknown model IDs are
/// deliberately absent; the caller must not infer their modality or API family from the name.
pub const MODEL_CAPABILITIES: &[CapabilityEvidence] = &[
    CapabilityEvidence {
        model_id: "gemini-3.8-flash",
        workload: "chat",
        api_family: "GenerateContent API",
        api_methods: &["generateContent"],
        input_modalities: &["text", "image", "audio", "video"],
        output_modalities: &["text"],
        function_calling: Some(true),
        thinking: Some(true),
        free_tier_context_caching: None,
        context_caching_scope: "",
        max_session_seconds: None,
        session_resumption: None,
        availability: "GA",
        source: "https://docs.cloud.google.com/gemini/platform/models/gemini/3-8-flash",
        verified: CAPABILITY_VERIFIED,
    },
    CapabilityEvidence {
        model_id: "gemini-3.5-flash-lite",
        workload: "chat",
        api_family: "GenerateContent API",
        api_methods: &["generateContent"],
        input_modalities: &["text", "image", "audio", "video"],
        output_modalities: &["text"],
        function_calling: Some(true),
        thinking: Some(true),
        // This restriction is the owner's AI Studio Free-project observation. Cloud Platform's
        // general model page reports caching support, so keep the narrower scope explicit.
        free_tier_context_caching: Some(false),
        context_caching_scope: "AI Studio Free tier; owner-confirmed project policy",
        max_session_seconds: None,
        session_resumption: None,
        availability: "GA",
        source: "https://docs.cloud.google.com/gemini/platform/models/gemini/3-5-flash-lite ; AI Studio Free-tier owner confirmation",
        verified: CAPABILITY_VERIFIED,
    },
    CapabilityEvidence {
        model_id: "gemini-3.8-flash-tts",
        workload: "tts",
        api_family: "Gemini TTS / GenerateContent API",
        api_methods: &["generateContent"],
        input_modalities: &["text"],
        output_modalities: &["audio"],
        function_calling: None,
        thinking: None,
        free_tier_context_caching: None,
        context_caching_scope: "",
        max_session_seconds: None,
        session_resumption: None,
        availability: "GA",
        source: "https://docs.cloud.google.com/gemini/platform/models/gemini/3-8-flash-tts",
        verified: CAPABILITY_VERIFIED,
    },
    CapabilityEvidence {
        model_id: "gemini-3.8-flash-lite-tts",
        workload: "tts",
        api_family: "Gemini TTS / Agent Platform GenerateContent API",
        api_methods: &["generateContent", "streamGenerateContent"],
        input_modalities: &["text"],
        output_modalities: &["audio"],
        function_calling: None,
        thinking: None,
        free_tier_context_caching: None,
        context_caching_scope: "",
        max_session_seconds: None,
        session_resumption: None,
        availability: "GA (Agent Platform; streaming supported)",
        source: "https://ai.google.dev/gemini-api/docs/speech-generation",
        verified: CAPABILITY_VERIFIED,
    },
    CapabilityEvidence {
        model_id: "gemini-transcribe-1",
        workload: "recorded_transcription",
        api_family: "GenerateContent API; Interactions API for long-form/background jobs",
        api_methods: &["generateContent", "Interactions API"],
        input_modalities: &["audio"],
        output_modalities: &["text"],
        function_calling: None,
        thinking: Some(false),
        free_tier_context_caching: None,
        context_caching_scope: "",
        max_session_seconds: None,
        session_resumption: None,
        availability: "GA",
        source: "https://docs.cloud.google.com/gemini/platform/models/gemini/transcribe-1",
        verified: CAPABILITY_VERIFIED,
    },
    CapabilityEvidence {
        model_id: "gemini-transcribe-live-1",
        workload: "streaming_transcription",
        api_family: "Gemini Live API / WebSocket",
        api_methods: &["bidiGenerateContent"],
        input_modalities: &["audio"],
        output_modalities: &["text"],
        function_calling: None,
        thinking: Some(false),
        free_tier_context_caching: None,
        context_caching_scope: "",
        max_session_seconds: Some(600),
        session_resumption: Some(true),
        availability: "GA",
        source: "https://docs.cloud.google.com/gemini/platform/models/gemini/transcribe-1",
        verified: CAPABILITY_VERIFIED,
    },
    CapabilityEvidence {
        model_id: "gemini-3.8-live",
        workload: "legacy_live",
        api_family: "Gemini Live API / WebSocket",
        api_methods: &["bidiGenerateContent"],
        input_modalities: &["audio", "video"],
        output_modalities: &["audio", "text"],
        function_calling: Some(true),
        thinking: None,
        free_tier_context_caching: None,
        context_caching_scope: "",
        max_session_seconds: None,
        session_resumption: None,
        availability: "GA",
        source: "https://docs.cloud.google.com/gemini/platform/models/live-api",
        verified: CAPABILITY_VERIFIED,
    },
    CapabilityEvidence {
        model_id: "gemini-4-live",
        workload: "legacy_live",
        api_family: "Gemini Live API / WebSocket",
        api_methods: &["bidiGenerateContent"],
        input_modalities: &["audio", "video"],
        output_modalities: &["audio", "text"],
        function_calling: Some(true),
        thinking: Some(true),
        free_tier_context_caching: None,
        context_caching_scope: "",
        max_session_seconds: None,
        session_resumption: None,
        availability: "Rollout",
        source: "https://blog.google/innovation-and-ai/models-and-research/gemini-models/gemini-4-live-gemini-4-live-translate/ ; https://github.com/google-gemini/gemini-live-api-examples",
        verified: CAPABILITY_VERIFIED,
    },
    CapabilityEvidence {
        model_id: "gemini-live-1",
        workload: "live",
        api_family: "Gemini Live API / Live Interactions API; legacy BidiGenerateContent WebSocket",
        api_methods: &["bidiGenerateContent"],
        input_modalities: &["audio", "video"],
        output_modalities: &["audio", "text"],
        function_calling: Some(true),
        thinking: None,
        free_tier_context_caching: None,
        context_caching_scope: "",
        max_session_seconds: None,
        session_resumption: None,
        availability: "Available (paid-tier API key required)",
        source: "https://blog.google/innovation-and-ai/models-and-research/gemini-models/gemini-live-duplex-1/ ; https://github.com/google-gemini/gemini-live-api-examples",
        verified: CAPABILITY_VERIFIED,
    },
    CapabilityEvidence {
        model_id: "gemini-live-duplex-1",
        workload: "live",
        api_family: "Live Interactions API",
        api_methods: &["Live Interactions API"],
        input_modalities: &["audio", "video"],
        output_modalities: &["audio", "text"],
        function_calling: None,
        thinking: None,
        free_tier_context_caching: None,
        context_caching_scope: "",
        max_session_seconds: None,
        session_resumption: None,
        availability: "Announced",
        source: "https://blog.google/innovation-and-ai/models-and-research/gemini-models/gemini-live-duplex-1/",
        verified: CAPABILITY_VERIFIED,
    },
    CapabilityEvidence {
        model_id: "gemini-4-live-translate",
        workload: "live_translation",
        api_family: "Gemini Live API / WebSocket",
        api_methods: &["bidiGenerateContent"],
        input_modalities: &["audio"],
        output_modalities: &["audio"],
        function_calling: None,
        thinking: None,
        free_tier_context_caching: None,
        context_caching_scope: "",
        max_session_seconds: None,
        session_resumption: None,
        availability: "Rollout",
        source: "https://blog.google/innovation-and-ai/models-and-research/gemini-models/gemini-4-live-gemini-4-live-translate/",
        verified: CAPABILITY_VERIFIED,
    },
    CapabilityEvidence {
        model_id: "gemini-embedding-001",
        workload: "embedding",
        api_family: "Gemini Embeddings API",
        api_methods: &["embedContent", "batchEmbedContents"],
        input_modalities: &["text"],
        output_modalities: &["embedding"],
        function_calling: None,
        thinking: None,
        free_tier_context_caching: None,
        context_caching_scope: "",
        max_session_seconds: None,
        session_resumption: None,
        availability: "GA",
        source: "https://docs.cloud.google.com/gemini/platform/models/google-models",
        verified: CAPABILITY_VERIFIED,
    },
    CapabilityEvidence {
        model_id: "gemini-embedding-2",
        workload: "embedding",
        api_family: "Gemini Embeddings API",
        api_methods: &["embedContent", "batchEmbedContents"],
        input_modalities: &["text", "image", "audio", "video"],
        output_modalities: &["embedding"],
        function_calling: None,
        thinking: None,
        free_tier_context_caching: None,
        context_caching_scope: "",
        max_session_seconds: None,
        session_resumption: None,
        availability: "GA",
        source: "https://docs.cloud.google.com/gemini/platform/models/google-models",
        verified: CAPABILITY_VERIFIED,
    },
    CapabilityEvidence {
        model_id: "gemini-decision-2",
        workload: "decisions",
        api_family: "Decisions API only",
        api_methods: &["decisions"],
        input_modalities: &["text", "image", "audio", "video", "pdf"],
        output_modalities: &["typed_decision", "probabilities"],
        function_calling: None,
        thinking: None,
        free_tier_context_caching: None,
        context_caching_scope: "",
        max_session_seconds: None,
        session_resumption: None,
        availability: "Preview",
        source: "https://docs.cloud.google.com/gemini/platform/models/capabilities/decisions",
        verified: CAPABILITY_VERIFIED,
    },
    CapabilityEvidence {
        model_id: "gemini-decision-1",
        workload: "unverified",
        api_family: "Unknown — do not call until the model ID is confirmed",
        api_methods: &[],
        input_modalities: &[],
        output_modalities: &[],
        function_calling: None,
        thinking: None,
        free_tier_context_caching: None,
        context_caching_scope: "",
        max_session_seconds: None,
        session_resumption: None,
        availability: "Owner-reported ID; not found in current official documentation",
        source: "Owner-provided model inventory only",
        verified: "",
    },
];

pub fn capability_for(model_id: &str) -> Option<&'static CapabilityEvidence> {
    MODEL_CAPABILITIES.iter().find(|capability| capability.model_id == model_id)
}

pub fn capability_catalog_json() -> Value {
    Value::Array(
        MODEL_CAPABILITIES.iter().map(|capability| {
            serde_json::json!({
                "model_id": capability.model_id,
                "workload": capability.workload,
                "api_family": capability.api_family,
                "api_methods": capability.api_methods,
                "input_modalities": capability.input_modalities,
                "output_modalities": capability.output_modalities,
                "function_calling": capability.function_calling,
                "thinking": capability.thinking,
                "free_tier_context_caching": capability.free_tier_context_caching,
                "context_caching_scope": capability.context_caching_scope,
                "max_session_seconds": capability.max_session_seconds,
                "session_resumption": capability.session_resumption,
                "availability": capability.availability,
                "source": capability.source,
                "verified": capability.verified,
            })
        }).collect(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn page(models: Value, next: Option<&str>) -> Value {
        let mut page = json!({ "models": models });
        if let Some(next) = next {
            page["nextPageToken"] = json!(next);
        }
        page
    }

    fn model(name: &str, methods: &[&str]) -> Value {
        json!({"name": format!("models/{name}"), "displayName": name, "supportedGenerationMethods": methods,
               "inputTokenLimit": 1_000_000, "outputTokenLimit": 8192, "thinking": true})
    }

    #[test]
    fn parses_ids_methods_and_limits_without_inventing_fields() {
        let (models, next) = parse_list_models_page(&page(
            json!([model("gemini-helium", &["generateContent"]), {"name": ""}, {"displayName": "no name"}]),
            Some("p2"),
        ));
        assert_eq!(next.as_deref(), Some("p2"));
        assert_eq!(models.len(), 1);
        assert_eq!(models[0].id, "gemini-helium");
        assert_eq!(models[0].methods, ["generateContent"]);
        assert_eq!((models[0].input_token_limit, models[0].thinking), (Some(1_000_000), Some(true)));
        let bare = parse_list_models_page(&json!({"models": [{"name": "models/x"}]})).0;
        assert_eq!((bare[0].thinking, bare[0].input_token_limit, bare[0].methods.len()), (None, None, 0));
    }

    #[test]
    fn pagination_dedupes_and_reports_partial_failure() {
        let pages = [
            Ok(page(json!([model("a", &["generateContent"]), model("b", &["generateContent"])]), Some("t1"))),
            Ok(page(json!([model("b", &["generateContent"]), model("c", &["bidiGenerateContent"])]), Some("t2"))),
            Err("HTTP 503".to_owned()),
        ];
        let mut calls = Vec::new();
        let mut it = pages.into_iter();
        let found = discover_all(|token| {
            calls.push(token.map(str::to_owned));
            it.next().unwrap()
        });
        assert_eq!(calls, [None, Some("t1".into()), Some("t2".into())]);
        assert_eq!(found.models.iter().map(|m| m.id.as_str()).collect::<Vec<_>>(), ["a", "b", "c"]);
        assert_eq!((found.pages, found.error.as_deref()), (2, Some("HTTP 503")));
    }

    #[test]
    fn a_repeated_token_or_endless_pages_stop_the_walk() {
        let looped = discover_all(|_| Ok(page(json!([model("a", &[])]), Some("same"))));
        assert_eq!((looped.pages, looped.error), (2, None));
        let mut n = 0;
        let endless = discover_all(|_| {
            n += 1;
            Ok(page(json!([]), Some(&format!("t{n}"))))
        });
        assert!(endless.truncated);
        assert_eq!(endless.pages, MAX_PAGES);
    }

    #[test]
    fn discovery_cannot_make_a_model_free() {
        // ListModels returns this model; nothing in the response makes it Free.
        let (models, _) = parse_list_models_page(&page(json!([model("gemini-brand-new", &["generateContent"])]), None));
        assert_eq!(eligibility_for(&models[0].id).tier, Tier::Unknown);
        assert_eq!(eligibility_for("gemini-helium").tier, Tier::Free);
        assert_eq!(eligibility_for("gemini-helium").verified, ELIGIBILITY_VERIFIED);
        assert_eq!(eligibility_for("gemini-2.5-pro").tier, Tier::Unknown); // retired: not listed
    }

    #[test]
    fn merge_keeps_owner_choices_and_marks_removed_only_after_complete_discovery() {
        let mut catalog = ProjectCatalog::new("proj-a");
        let full = Discovery {
            models: parse_list_models_page(&page(json!([model("gemini-helium", &["generateContent"]), model("old", &["generateContent"])]), None)).0,
            pages: 1,
            ..Default::default()
        };
        catalog.merge(&full);
        catalog.entries.get_mut("gemini-helium").unwrap().enabled = true;
        catalog.entries.get_mut("gemini-helium").unwrap().priority = Some(1);

        // Partial discovery that only saw helium: "old" must NOT be marked removed.
        let partial = Discovery { models: full.models[..1].to_vec(), pages: 1, error: Some("HTTP 500".into()), ..Default::default() };
        catalog.merge(&partial);
        assert_eq!(catalog.entries["old"].presence, Presence::Present);

        // Complete discovery without "old": removed, but the owner's helium choices survive.
        let complete = Discovery { models: full.models[..1].to_vec(), pages: 1, ..Default::default() };
        catalog.merge(&complete);
        assert_eq!(catalog.entries["old"].presence, Presence::Removed);
        assert!(catalog.entries["gemini-helium"].enabled);
        assert_eq!(catalog.entries["gemini-helium"].priority, Some(1));
        assert!(!catalog.entries["old"].enabled, "new models start disabled");
    }

    #[test]
    fn gemini_live_1_requires_paid_tier_and_supports_legacy_bidi_transport() {
        let eligibility = eligibility_for("gemini-live-1");
        assert_eq!(eligibility.tier, Tier::Paid);
        assert!(eligibility.source.contains("paid-tier"));
        let capability = capability_for("gemini-live-1").expect("Live 1 capability");
        assert_eq!(capability.workload, "live");
        assert!(capability.api_methods.contains(&"bidiGenerateContent"));
    }

    #[test]
    fn fallback_uses_only_enabled_compatible_free_or_owner_allowed_models() {
        let mut catalog = ProjectCatalog::new("proj-a");
        let found = Discovery {
            models: parse_list_models_page(&page(
                json!([
                    model("gemini-helium", &["generateContent"]),
                    model("gemini-3.8-flash", &["generateContent"]),
                    model("gemini-4-live", &["bidiGenerateContent"]),
                    model("gemini-3.8-live", &["bidiGenerateContent"]),
                    model("gemini-live-1", &["bidiGenerateContent"]),
                    model("mystery-model", &["generateContent"]),
                    model("disabled-free", &["generateContent"]),
                ]),
                None,
            ))
            .0,
            pages: 1,
            ..Default::default()
        };
        catalog.merge(&found);
        for id in ["gemini-helium", "gemini-3.8-flash", "gemini-4-live", "gemini-3.8-live", "gemini-live-1", "mystery-model"] {
            catalog.entries.get_mut(id).unwrap().enabled = true;
        }
        catalog.entries.get_mut("gemini-3.8-flash").unwrap().priority = Some(0);
        catalog.entries.get_mut("gemini-live-1").unwrap().priority = Some(0);
        catalog.entries.get_mut("gemini-4-live").unwrap().priority = Some(1);
        catalog.entries.get_mut("gemini-3.8-live").unwrap().priority = Some(2);
        catalog.entries.get_mut("gemini-live-1").unwrap().owner_allowed = true;
        fn ids(catalog: &ProjectCatalog, method: &str) -> Vec<String> {
            catalog.fallback_candidates(method).iter().map(|e| e.model.id.clone()).collect()
        }
        // mystery-model is Unknown and not owner-allowed; Live model is not a generateContent model.
        assert_eq!(ids(&catalog, "generateContent"), ["gemini-3.8-flash", "gemini-helium"]);
        assert!(ids(&catalog, "bidiGenerateContent").is_empty(), "Live must not leak into chat fallback");
        assert_eq!(
            catalog.fallback_candidates_for("live", "bidiGenerateContent").iter().map(|e| e.model.id.as_str()).collect::<Vec<_>>(),
            ["gemini-live-1"]
        );
        catalog.entries.get_mut("mystery-model").unwrap().owner_allowed = true;
        assert_eq!(ids(&catalog, "generateContent"), ["gemini-3.8-flash", "gemini-helium", "mystery-model"]);
        // A removed model is never a candidate.
        catalog.entries.get_mut("gemini-helium").unwrap().presence = Presence::Removed;
        assert_eq!(ids(&catalog, "generateContent"), ["gemini-3.8-flash", "mystery-model"]);
    }

    #[test]
    fn owner_choices_round_trip_through_json_and_tier_is_never_stored() {
        let mut catalog = ProjectCatalog::new("proj-a");
        catalog.merge(&Discovery {
            models: parse_list_models_page(&page(json!([model("gemini-helium", &["generateContent"])]), None)).0,
            pages: 1,
            ..Default::default()
        });
        assert!(catalog.set_enabled("gemini-helium", true));
        assert!(catalog.set_priority("gemini-helium", Some(2)));
        assert!(catalog.set_owner_allowed("gemini-helium", true));
        assert!(!catalog.set_enabled("missing", true));
        let json = catalog.to_json();
        assert!(!json.to_string().contains("tier") && !json.to_string().contains("free"));
        assert_eq!(ProjectCatalog::from_json(&json), catalog);
        assert!(ProjectCatalog::from_json(&json!({"version": 9, "models": [{"id": "x"}]})).entries.is_empty());
        assert!(ProjectCatalog::from_json(&json!("junk")).entries.is_empty());
    }

    #[test]
    fn key_labels_follow_keys_when_one_is_removed_and_reject_bad_labels() {
        let mut file = ModelCatalogFile::default();
        assert_eq!(file.project_for(1), DEFAULT_PROJECT);
        assert!(file.set_key_project(1, "Home"));
        assert!(file.set_key_project(2, "Work"));
        assert!(file.set_key_project(3, "Home"));
        assert!(!file.set_key_project(0, "x") && !file.set_key_project(4, "") && !file.set_key_project(4, "bad/label"));
        file.forget_key(2);
        assert_eq!((file.project_for(1), file.project_for(2)), ("Home", "Home"));
        assert_eq!(file.project_for(3), DEFAULT_PROJECT);
        let again = ModelCatalogFile::from_json(&file.to_json());
        assert_eq!(again.key_projects, file.key_projects);
    }

    #[test]
    fn fetch_pages_over_a_loopback_server_without_leaking_the_key_or_body() {
        use std::io::{Read, Write};
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://{}/v1beta/models", listener.local_addr().unwrap());
        let server = std::thread::spawn(move || {
            let mut seen = Vec::new();
            for body in [
                r#"{"models":[{"name":"models/a","supportedGenerationMethods":["generateContent"]}],"nextPageToken":"t 2"}"#,
                r#"{"models":[{"name":"models/b"}]}"#,
            ] {
                let (mut stream, _) = listener.accept().unwrap();
                let mut buf = [0u8; 2048];
                let n = stream.read(&mut buf).unwrap();
                seen.push(String::from_utf8_lossy(&buf[..n]).into_owned());
                let response = format!("HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len());
                stream.write_all(response.as_bytes()).unwrap();
            }
            seen
        });
        let found = discover_all(|token| fetch_models_page(&base, "test-key", token, Duration::from_secs(3), true, false));
        let seen = server.join().unwrap();
        assert_eq!(found.models.iter().map(|m| m.id.as_str()).collect::<Vec<_>>(), ["a", "b"]);
        assert!(found.error.is_none());
        assert!(seen[0].contains("pageSize=1000") && !seen[0].contains("pageToken"));
        assert!(seen[1].contains("pageToken=t+2") || seen[1].contains("pageToken=t%202"), "{}", seen[1]);
        assert!(seen[0].to_ascii_lowercase().contains("x-goog-api-key: test-key"));
        assert!(!seen[0].contains("key=test-key"), "the key must travel in a header, not the URL");
        // A refused destination is reported as a short code.
        let blocked = fetch_models_page("https://127.0.0.1/v1beta/models", "k", None, Duration::from_secs(1), false, true);
        assert_eq!(blocked, Err("unreachable".to_owned()));
    }

    #[test]
    fn specialised_model_capabilities_are_separate_from_list_models_and_chat_fallback() {
        let transcribe = capability_for("gemini-transcribe-live-1").unwrap();
        assert_eq!(transcribe.workload, "streaming_transcription");
        assert_eq!(transcribe.max_session_seconds, Some(600));
        assert_eq!(transcribe.session_resumption, Some(true));
        assert_eq!(transcribe.input_modalities, ["audio"]);
        assert_eq!(transcribe.output_modalities, ["text"]);

        let decision = capability_for("gemini-decision-2").unwrap();
        assert_eq!(decision.api_family, "Decisions API only");
        assert_eq!(decision.api_methods, ["decisions"]);
        assert_eq!(decision.availability, "Preview");

        let reported_old_id = capability_for("gemini-decision-1").unwrap();
        assert_eq!(reported_old_id.workload, "unverified");
        assert!(reported_old_id.api_methods.is_empty());
        assert_eq!(eligibility_for("gemini-decision-1").tier, Tier::Unknown);

        let tts = capability_for("gemini-3.8-flash-tts").unwrap();
        assert_eq!(tts.workload, "tts");
        assert_eq!(tts.api_methods, ["generateContent"]);
        assert_eq!(tts.output_modalities, ["audio"]);

        let lite_tts = capability_for("gemini-3.8-flash-lite-tts").unwrap();
        assert_eq!(lite_tts.workload, "tts");
        assert!(lite_tts.api_methods.contains(&"streamGenerateContent"));
        assert_eq!(lite_tts.output_modalities, ["audio"]);
        assert!(lite_tts.api_family.contains("Agent Platform"));

        let cache = capability_for("gemini-3.5-flash-lite").unwrap();
        assert_eq!(cache.free_tier_context_caching, Some(false));
        assert!(cache.context_caching_scope.contains("AI Studio Free"));
    }

    #[test]
    fn stable_key_project_identity_survives_position_changes_and_roundtrips() {
        let fingerprint = "ab".repeat(32);
        let mut file = ModelCatalogFile::default();
        assert!(file.set_key_project(2, "project-b"));
        assert!(file.set_key_fingerprint(&fingerprint, "project-b"));
        file.key_identity_version = 1;

        let encoded = file.to_json();
        let mut restored = ModelCatalogFile::from_json(&encoded);
        restored.forget_key(1);

        assert_eq!(restored.project_for_fingerprint(&fingerprint), Some("project-b"));
        assert_eq!(restored.key_identity_version, 1);
    }

    #[test]
    fn specialised_models_do_not_enter_chat_fallback_even_when_generate_content_is_present() {
        let mut catalog = ProjectCatalog::new("project");
        let found = Discovery {
            models: parse_list_models_page(&page(json!([
                model("gemini-3.8-flash", &["generateContent"]),
                model("gemini-3.8-flash-tts", &["generateContent"]),
                model("gemini-3.8-flash-lite-tts", &["generateContent", "streamGenerateContent"]),
                model("gemini-transcribe-1", &["generateContent"]),
            ]), None)).0,
            pages: 1,
            ..Default::default()
        };
        catalog.merge(&found);
        for id in ["gemini-3.8-flash", "gemini-3.8-flash-tts", "gemini-3.8-flash-lite-tts", "gemini-transcribe-1"] {
            let entry = catalog.entries.get_mut(id).unwrap();
            entry.enabled = true;
            // TTS/ASR models have Unknown tier until explicitly reviewed; this
            // focused routing test owner-allows them to exercise workload filtering.
            if id != "gemini-3.8-flash" {
                entry.owner_allowed = true;
            }
        }
        let ids = |workload: &str| catalog.fallback_candidates_for(workload, "generateContent")
            .iter().map(|entry| entry.model.id.as_str()).collect::<Vec<_>>();
        assert_eq!(ids("chat"), ["gemini-3.8-flash"]);
        assert_eq!(ids("tts"), ["gemini-3.8-flash-lite-tts", "gemini-3.8-flash-tts"]);
        assert_eq!(ids("recorded_transcription"), ["gemini-transcribe-1"]);
    }

}
