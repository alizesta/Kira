//! Token ledger: records what each provider call reported and sums it per provider, key and model.
//! Counts come only from provider usage metadata; nothing is estimated here.
use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, OnceLock};

/// The one ledger shared by the Gemini driver and the usage command.
pub fn shared() -> Arc<UsageLedger> {
    static LEDGER: OnceLock<Arc<UsageLedger>> = OnceLock::new();
    LEDGER.get_or_init(|| Arc::new(UsageLedger::default())).clone()
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Tokens {
    pub input: u64,
    pub output: u64,
}

impl Tokens {
    pub fn total(&self) -> u64 {
        self.input.saturating_add(self.output)
    }
}

#[derive(Debug, Default)]
pub struct UsageLedger {
    // (provider, key label, model) -> tokens. Key labels are opaque, never secrets.
    rows: Mutex<BTreeMap<(String, String, String), Tokens>>,
}

#[derive(Debug, Default, PartialEq, Eq)]
pub struct Summary {
    pub used: u64,
    pub by_provider: BTreeMap<String, u64>,
    pub by_key: BTreeMap<String, u64>,
}

impl UsageLedger {
    pub fn record(&self, provider: &str, key_id: &str, model: &str, input: u64, output: u64) {
        let mut rows = self.rows.lock().unwrap_or_else(|poison| poison.into_inner());
        let row = rows
            .entry((provider.to_owned(), key_id.to_owned(), model.to_owned()))
            .or_default();
        row.input = row.input.saturating_add(input);
        row.output = row.output.saturating_add(output);
    }

    pub fn summary(&self) -> Summary {
        let rows = self.rows.lock().unwrap_or_else(|poison| poison.into_inner());
        let mut out = Summary::default();
        for ((provider, key, _model), tokens) in rows.iter() {
            let total = tokens.total();
            out.used = out.used.saturating_add(total);
            *out.by_provider.entry(provider.clone()).or_default() += total;
            *out.by_key.entry(key.clone()).or_default() += total;
        }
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
    fn sums_per_provider_key_and_model_and_skips_unreported() {
        let ledger = UsageLedger::default();
        ledger.record("google", "k1", "gemini-flash", 100, 50);
        ledger.record("google", "k1", "gemini-flash", 10, 5);
        ledger.record("google", "k2", "gemini-pro", 7, 3);
        let s = ledger.summary();
        assert_eq!(s.used, 175);
        assert_eq!(s.by_provider["google"], 175);
        assert_eq!(s.by_key["k1"], 165);
        assert_eq!(s.by_key["k2"], 10);
        let none = serde_json::json!({"candidates": []});
        assert_eq!(gemini_usage(&none), None);
        let some = serde_json::json!({"usageMetadata": {"promptTokenCount": 12, "candidatesTokenCount": 4}});
        assert_eq!(gemini_usage(&some), Some((12, 4)));
    }
}
