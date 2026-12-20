//! Token ledger: what each Gemini call reported, per key, model and time.
//! Counts come only from provider usage metadata. Caps come from published free-tier limits.
//! The ledger also keeps the last failure of each model so the Keys page can say why it stopped.
use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{SystemTime, UNIX_EPOCH};

const DAY: u64 = 24 * 3600;
const MONTH_DAYS: u64 = 30;
/// Used only when a model has no measured request yet.
const DEFAULT_AVG_TOKENS: u64 = 5_000;
/// Provider failures are shown to the owner; keep them short and never store a raw body.
const MAX_ERROR_MESSAGE_CHARS: usize = 240;

/// The one ledger shared by the Gemini driver and the usage command.
pub fn shared() -> Arc<UsageLedger> {
    static LEDGER: OnceLock<Arc<UsageLedger>> = OnceLock::new();
    LEDGER.get_or_init(|| Arc::new(UsageLedger::default())).clone()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FreeLimits {
    pub rpd: u64,
    pub tpm: u64,
}

/// Free-tier limits for the Gemini models Kira calls. Public figures from third-party reports
/// (Google's page points to AI Studio for exact per-project values). Unknown models get no cap.
pub fn free_limits(model: &str) -> Option<FreeLimits> {
    match model {
        "gemini-flash-lite-latest" => Some(FreeLimits { rpd: 500, tpm: 250_000 }),
        "gemini-3.8-flash" => Some(FreeLimits { rpd: 20, tpm: 250_000 }),
        _ => None,
    }
}

/// Free-tier requests per minute, only where a source reported it. Unknown stays `None`.
pub fn free_rpm(model: &str) -> Option<u64> {
    match model {
        // AI Studio rate-limit view of a new free project (Google AI forum report).
        "gemini-3.8-flash" => Some(5),
        _ => None,
    }
}

/// Monthly token budgets as published by FreeLLMAPI for the same models. These are its own
/// configured budgets, not Google's quota. Kira maps each model it calls to the closest entry.
pub fn freellmapi_budget(model: &str) -> Option<u64> {
    match model {
        // "Gemini Flash Lite (latest alias)" 9.0M
        "gemini-flash-lite-latest" => Some(9_000_000),
        // nearest FreeLLMAPI entry to gemini-3.8-flash: "Gemini 3.6 Flash" 9.0M
        "gemini-3.8-flash" => Some(9_000_000),
        _ => None,
    }
}

/// Requests-per-minute limit of a free model: a number, or no limit at all.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RpmLimit {
    PerMinute(u64),
    Unlimited,
}

/// One Gemini API model that has a free tier.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CatalogModel {
    pub id: &'static str,
    pub label: &'static str,
    /// text, live or embedding
    pub kind: &'static str,
    /// Read from the owner's own AI Studio rate-limit page (Default Gemini Project, free tier,
    /// 2026-12-20). `None` means no source reported it.
    pub rpm: Option<RpmLimit>,
    pub tpm: Option<u64>,
}

const fn model(id: &'static str, label: &'static str, kind: &'static str) -> CatalogModel {
    CatalogModel { id, label, kind, rpm: None, tpm: None }
}

const fn measured(
    id: &'static str,
    label: &'static str,
    kind: &'static str,
    rpm: RpmLimit,
    tpm: u64,
) -> CatalogModel {
    CatalogModel { id, label, kind, rpm: Some(rpm), tpm: Some(tpm) }
}

/// Gemini API models with a confirmed free tier as of 2026-12-20. Limits come from the owner's
/// AI Studio rate-limit page where the model was listed there (`measured`), otherwise they stay
/// unknown. Retired models are left out (gemini-2.5-flash and gemini-2.5-pro since 2026-12-01,
/// gemini-3.1-flash-live-preview since 2026-03-11, the preview TTS models); models that are not
/// free for this project (Lyria 4 shows 0/0) are left out too. Models with an announced shutdown
/// carry it in the label. Google no longer publishes per-model limits: they are per project and
/// only visible in AI Studio. Kira's own TTS uses the separate Cloud Text-to-Speech models listed
/// in `voice_tts.rs`, not this catalog.
pub const FREE_MODELS: &[CatalogModel] = &[
    measured("gemini-helium", "Gemini Helium", "text", RpmLimit::PerMinute(5), 250_000),
    model("gemini-4-hydrogen", "Gemini 4 Hydrogen", "text"),
    model("gemini-3.8-flash", "Gemini 3.8 Flash", "text"),
    model("gemini-3.6-flash", "Gemini 3.6 Flash", "text"),
    model("gemini-3.5-flash-lite", "Gemini 3.5 Flash-Lite", "text"),
    model("gemini-flash-lite-latest", "Gemini Flash-Lite (latest alias)", "text"),
    model("gemini-3.1-flash-lite", "Gemini 3.1 Flash-Lite (shuts down 2027-05-07)", "text"),
    model("gemini-3-flash-preview", "Gemini 3 Flash Preview", "text"),
    model("gemini-2.5-flash-lite", "Gemini 2.5 Flash-Lite", "text"),
    measured("gemini-4-live", "Gemini 4 Live", "live", RpmLimit::Unlimited, 65_000),
    measured("gemini-3.8-live", "Gemini 3.8 Live", "live", RpmLimit::Unlimited, 65_000),
    measured("gemini-live-1", "Gemini Live 1", "live", RpmLimit::PerMinute(5), 65_000),
    model("gemini-embedding-2", "Gemini Embedding 2", "embedding"),
    model("gemini-embedding-001", "Gemini Embedding", "embedding"),
];

/// The catalog as the Keys page reads it. A limit is `null` when no source reported it, and the
/// string "unlimited" for a requests-per-minute limit that does not exist.
pub fn catalog_json() -> serde_json::Value {
    serde_json::Value::Array(
        FREE_MODELS
            .iter()
            .map(|m| {
                let limits = free_limits(m.id);
                let rpm = match m.rpm {
                    Some(RpmLimit::PerMinute(value)) => serde_json::json!(value),
                    Some(RpmLimit::Unlimited) => serde_json::json!("unlimited"),
                    None => serde_json::json!(free_rpm(m.id)),
                };
                serde_json::json!({
                    "id": m.id,
                    "label": m.label,
                    "kind": m.kind,
                    "rpm": rpm,
                    "tpm": m.tpm.or(limits.map(|l| l.tpm)),
                    "rpd": limits.map(|l| l.rpd),
                })
            })
            .collect(),
    )
}

#[derive(Clone, Debug)]
struct Event {
    at: u64,
    provider: String,
    key: String,
    model: String,
    tokens: u64,
}

/// The last failed call of one model. A later successful call clears it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ModelError {
    pub at: u64,
    pub kind: String,
    pub message: String,
}

impl ModelError {
    pub fn to_json(&self) -> serde_json::Value {
        serde_json::json!({"at": self.at, "kind": self.kind, "message": self.message})
    }
}

#[derive(Debug, Default)]
pub struct UsageLedger {
    events: Mutex<Vec<Event>>,
    errors: Mutex<BTreeMap<String, ModelError>>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ModelRow {
    pub model: String,
    pub requests_day: u64,
    pub requests_month: u64,
    pub tokens_month: u64,
    pub rpd: Option<u64>,
    pub monthly_cap: Option<u64>,
    pub avg_is_estimate: bool,
    pub last_error: Option<ModelError>,
}

#[derive(Debug, Default, PartialEq, Eq)]
pub struct Summary {
    pub used: u64,
    pub by_provider: BTreeMap<String, u64>,
    pub by_key: BTreeMap<String, u64>,
    pub models: Vec<ModelRow>,
    pub monthly_cap: Option<u64>,
}

fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

fn short(message: &str) -> String {
    message.chars().filter(|c| !c.is_control()).take(MAX_ERROR_MESSAGE_CHARS).collect()
}

impl UsageLedger {
    pub fn record(&self, provider: &str, key_id: &str, model: &str, input: u64, output: u64) {
        self.record_at(now(), provider, key_id, model, input, output);
    }

    fn record_at(&self, at: u64, provider: &str, key_id: &str, model: &str, input: u64, output: u64) {
        let mut events = self.events.lock().unwrap_or_else(|poison| poison.into_inner());
        let horizon = at.saturating_sub(MONTH_DAYS * DAY);
        events.retain(|e| e.at >= horizon);
        events.push(Event {
            at,
            provider: provider.to_owned(),
            key: key_id.to_owned(),
            model: model.to_owned(),
            tokens: input.saturating_add(output),
        });
    }

    /// Remembers why the latest call of `model` failed. Only Kira's own short error text is kept.
    pub fn record_error(&self, model: &str, kind: &str, message: &str) {
        self.record_error_at(now(), model, kind, message);
    }

    fn record_error_at(&self, at: u64, model: &str, kind: &str, message: &str) {
        let mut errors = self.errors.lock().unwrap_or_else(|poison| poison.into_inner());
        errors.insert(
            model.to_owned(),
            ModelError { at, kind: short(kind), message: short(message) },
        );
    }

    /// A successful call means the model works again.
    pub fn clear_error(&self, model: &str) {
        let mut errors = self.errors.lock().unwrap_or_else(|poison| poison.into_inner());
        errors.remove(model);
    }

    pub fn summary(&self) -> Summary {
        self.summary_at(now())
    }

    fn summary_at(&self, at: u64) -> Summary {
        let events = self.events.lock().unwrap_or_else(|poison| poison.into_inner());
        let errors = self.errors.lock().unwrap_or_else(|poison| poison.into_inner());
        let horizon = at.saturating_sub(MONTH_DAYS * DAY);
        let day_start = at.saturating_sub(DAY);
        let mut out = Summary::default();
        // model -> (requests today, requests this month, tokens this month)
        let mut per_model: BTreeMap<String, (u64, u64, u64)> = BTreeMap::new();
        // A model that only ever failed still gets a row, so its error is visible.
        for model in errors.keys() {
            per_model.entry(model.clone()).or_default();
        }
        for e in events.iter().filter(|e| e.at >= horizon) {
            out.used = out.used.saturating_add(e.tokens);
            *out.by_provider.entry(e.provider.clone()).or_default() += e.tokens;
            *out.by_key.entry(e.key.clone()).or_default() += e.tokens;
            let row = per_model.entry(e.model.clone()).or_default();
            row.1 += 1;
            row.2 = row.2.saturating_add(e.tokens);
            if e.at >= day_start {
                row.0 += 1;
            }
        }
        let mut cap_total: Option<u64> = None;
        for (model, (requests_day, requests_month, tokens_month)) in per_model {
            let avg_is_estimate = requests_month == 0;
            let avg = if avg_is_estimate { DEFAULT_AVG_TOKENS } else { tokens_month / requests_month };
            let limits = free_limits(&model);
            // A FreeLLMAPI budget wins; otherwise fall back to the free-tier estimate.
            let monthly_cap = freellmapi_budget(&model).or_else(|| {
                limits.map(|l| {
                    let daily = l.rpd.saturating_mul(avg).min(l.tpm.saturating_mul(1440));
                    daily.saturating_mul(MONTH_DAYS)
                })
            });
            if let Some(cap) = monthly_cap {
                cap_total = Some(cap_total.unwrap_or(0).saturating_add(cap));
            }
            let last_error = errors.get(&model).cloned();
            out.models.push(ModelRow {
                model,
                requests_day,
                requests_month,
                tokens_month,
                rpd: limits.map(|l| l.rpd),
                monthly_cap,
                avg_is_estimate,
                last_error,
            });
        }
        out.monthly_cap = cap_total;
        out
    }
}

/// Reads Gemini's `usageMetadata`; a missing block means "not reported", never zero tokens.
pub fn gemini_usage(body: &serde_json::Value) -> Option<(u64, u64)> {
    let meta = body.get("usageMetadata")?;
    let input = meta.get("promptTokenCount")?.as_u64()?;
    let output = meta.get("candidatesTokenCount").and_then(|v| v.as_u64()).unwrap_or(0);
    Some((input, output))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sums_and_caps_per_model_within_the_month_window() {
        let ledger = UsageLedger::default();
        let t = 1_000_000_000;
        ledger.record_at(t, "google", "google-key-1", "gemini-flash-lite-latest", 100, 0);
        ledger.record_at(t, "google", "google-key-1", "gemini-flash-lite-latest", 100, 0);
        ledger.record_at(t, "google", "google-key-2", "gemini-3.8-flash", 50, 50);
        let s = ledger.summary_at(t);
        assert_eq!(s.used, 300);
        assert_eq!(s.by_key["google-key-1"], 200);
        assert_eq!(s.by_provider["google"], 300);
        let lite = s.models.iter().find(|m| m.model == "gemini-flash-lite-latest").unwrap();
        assert_eq!(lite.requests_day, 2);
        assert!(!lite.avg_is_estimate);
        // FreeLLMAPI budget for the lite model
        assert_eq!(lite.monthly_cap, Some(9_000_000));
        let flash = s.models.iter().find(|m| m.model == "gemini-3.8-flash").unwrap();
        assert_eq!(flash.monthly_cap, Some(9_000_000));
        assert_eq!(s.monthly_cap, Some(18_000_000));
        // 31 days later the records fall out of the window
        assert_eq!(ledger.summary_at(t + 31 * DAY).used, 0);
    }

    #[test]
    fn unreported_usage_is_not_zero_tokens() {
        let none = serde_json::json!({"candidates": []});
        assert_eq!(gemini_usage(&none), None);
        let some = serde_json::json!({"usageMetadata": {"promptTokenCount": 12, "candidatesTokenCount": 4}});
        assert_eq!(gemini_usage(&some), Some((12, 4)));
    }

    #[test]
    fn a_failed_model_shows_its_error_until_a_call_succeeds() {
        let ledger = UsageLedger::default();
        let t = 1_000_000_000;
        ledger.record_error_at(t, "gemini-3.8-flash", "quota", "daily quota reached");
        let s = ledger.summary_at(t);
        let row = s.models.iter().find(|m| m.model == "gemini-3.8-flash").unwrap();
        assert_eq!(row.requests_day, 0);
        let error = row.last_error.as_ref().expect("error is kept");
        assert_eq!(error.kind, "quota");
        assert_eq!(error.message, "daily quota reached");
        assert_eq!(error.at, t);
        ledger.clear_error("gemini-3.8-flash");
        let s = ledger.summary_at(t);
        assert!(s.models.iter().all(|m| m.last_error.is_none()));
    }

    #[test]
    fn an_error_is_per_model_and_bounded() {
        let ledger = UsageLedger::default();
        ledger.record_at(5, "google", "google-key-1", "gemini-flash-lite-latest", 1, 1);
        ledger.record_error_at(5, "gemini-3.8-flash", "bad_request", &"x\n".repeat(500));
        let s = ledger.summary_at(5);
        let lite = s.models.iter().find(|m| m.model == "gemini-flash-lite-latest").unwrap();
        assert!(lite.last_error.is_none());
        let flash = s.models.iter().find(|m| m.model == "gemini-3.8-flash").unwrap();
        let message = &flash.last_error.as_ref().unwrap().message;
        assert!(message.chars().count() <= MAX_ERROR_MESSAGE_CHARS);
        assert!(!message.contains('\n'));
    }

    #[test]
    fn catalog_reports_a_limit_only_where_one_is_known() {
        let catalog = catalog_json();
        let rows = catalog.as_array().unwrap();
        assert_eq!(rows.len(), FREE_MODELS.len());
        let flash = rows.iter().find(|r| r["id"] == "gemini-3.8-flash").unwrap();
        assert_eq!(flash["rpm"], 5);
        assert_eq!(flash["rpd"], 20);
        let other = rows.iter().find(|r| r["id"] == "gemini-2.5-flash-lite").unwrap();
        assert!(other["rpm"].is_null() && other["tpm"].is_null() && other["rpd"].is_null());
    }

    #[test]
    fn measured_limits_from_the_ai_studio_page_are_reported_as_read() {
        let catalog = catalog_json();
        let rows = catalog.as_array().unwrap();
        let find = |id: &str| rows.iter().find(|r| r["id"] == id).unwrap().clone();
        let helium = find("gemini-helium");
        assert_eq!((helium["rpm"].clone(), helium["tpm"].clone()), (serde_json::json!(5), serde_json::json!(250_000)));
        // Live models: no requests-per-minute limit, 65K tokens per minute.
        for id in ["gemini-4-live", "gemini-3.8-live"] {
            let row = find(id);
            assert_eq!(row["rpm"], "unlimited", "{id}");
            assert_eq!(row["tpm"], 65_000, "{id}");
            assert_eq!(row["kind"], "live", "{id}");
        }
        // Gemini Live 1 is capped at 5 requests per minute, unlike the other Live models.
        let live1 = find("gemini-live-1");
        assert_eq!((live1["rpm"].clone(), live1["tpm"].clone()), (serde_json::json!(5), serde_json::json!(65_000)));
    }

    #[test]
    fn catalog_has_no_retired_model_and_every_id_is_unique() {
        for retired in [
            "gemini-2.5-flash",
            "gemini-2.5-pro",
            "gemini-2.5-flash-preview-tts",
            "gemini-3.1-flash-tts-preview",
            "gemini-3.1-flash-live-preview",
        ] {
            assert!(FREE_MODELS.iter().all(|m| m.id != retired), "{retired} is retired");
        }
        let mut ids: Vec<&str> = FREE_MODELS.iter().map(|m| m.id).collect();
        ids.sort_unstable();
        ids.dedup();
        assert_eq!(ids.len(), FREE_MODELS.len());
        assert!(FREE_MODELS.iter().any(|m| m.id == "gemini-4-hydrogen"));
        assert!(FREE_MODELS.iter().any(|m| m.id == "gemini-helium"));
        assert!(FREE_MODELS.iter().any(|m| m.id == "gemini-live-1" && m.kind == "live"));
    }
}
