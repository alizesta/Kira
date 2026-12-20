//! OPT-091: Gemini model discovery and the separate Free/Paid/Unknown eligibility catalogue.
//!
//! Two sources are kept apart on purpose. `DiscoveredModel` is what ListModels returned (id,
//! display name, supported methods, limits, thinking flag); it has no tier field, so discovery
//! cannot decide Free or Paid. `eligibility_for` is a curated, versioned table with its source and
//! last-verified date; anything not in it is `Unknown`. No function here makes a generation call.
use crate::usage::FREE_MODELS;
use serde_json::Value;
use std::collections::BTreeMap;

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

    /// Models fallback may use for `method` (`generateContent` or `bidiGenerateContent`): present,
    /// owner-enabled, compatible, and either curated Free or explicitly owner-allowed. Ordered by
    /// owner priority, then id. Unknown or Paid models never qualify on their own.
    pub fn fallback_candidates(&self, method: &str) -> Vec<&ModelEntry> {
        let mut out: Vec<&ModelEntry> = self
            .entries
            .values()
            .filter(|entry| {
                entry.presence == Presence::Present
                    && entry.enabled
                    && entry.model.supports_method(method)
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
    fn fallback_uses_only_enabled_compatible_free_or_owner_allowed_models() {
        let mut catalog = ProjectCatalog::new("proj-a");
        let found = Discovery {
            models: parse_list_models_page(&page(
                json!([
                    model("gemini-helium", &["generateContent"]),
                    model("gemini-3.8-flash", &["generateContent"]),
                    model("gemini-4-live", &["bidiGenerateContent"]),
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
        for id in ["gemini-helium", "gemini-3.8-flash", "gemini-4-live", "mystery-model"] {
            catalog.entries.get_mut(id).unwrap().enabled = true;
        }
        catalog.entries.get_mut("gemini-3.8-flash").unwrap().priority = Some(0);
        fn ids(catalog: &ProjectCatalog, method: &str) -> Vec<String> {
            catalog.fallback_candidates(method).iter().map(|e| e.model.id.clone()).collect()
        }
        // mystery-model is Unknown and not owner-allowed; Live model is not a generateContent model.
        assert_eq!(ids(&catalog, "generateContent"), ["gemini-3.8-flash", "gemini-helium"]);
        assert_eq!(ids(&catalog, "bidiGenerateContent"), ["gemini-4-live"]);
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
}
