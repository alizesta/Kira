//! Token ledger: what each Gemini call reported, per key, model and time.
//! Counts come only from provider usage metadata. Caps come from published free-tier limits.
use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{SystemTime, UNIX_EPOCH};

const DAY: u64 = 24 * 3600;
const MONTH_DAYS: u64 = 30;
/// Used only when a model has no measured request yet.
const DEFAULT_AVG_TOKENS: u64 = 5_000;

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

#[derive(Clone, Debug)]
struct Event {
    at: u64,
    provider: String,
    key: String,
    model: String,
    tokens: u64,
}

#[derive(Debug, Default)]
pub struct UsageLedger {
    events: Mutex<Vec<Event>>,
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

    pub fn summary(&self) -> Summary {
        self.summary_at(now())
    }

    fn summary_at(&self, at: u64) -> Summary {
        let events = self.events.lock().unwrap_or_else(|poison| poison.into_inner());
        let horizon = at.saturating_sub(MONTH_DAYS * DAY);
        let day_start = at.saturating_sub(DAY);
        let mut out = Summary::default();
        // model -> (requests today, requests this month, tokens this month)
        let mut per_model: BTreeMap<String, (u64, u64, u64)> = BTreeMap::new();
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
            out.models.push(ModelRow {
                model,
                requests_day,
                requests_month,
                tokens_month,
                rpd: limits.map(|l| l.rpd),
                monthly_cap,
                avg_is_estimate,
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
}
