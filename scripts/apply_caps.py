from pathlib import Path

def rd(p):
    return Path(p).read_text(encoding="utf-8")

def wr(p, s):
    Path(p).write_text(s, encoding="utf-8", newline="\n")

def rep(p, a, b):
    s = rd(p)
    assert s.count(a) == 1, (p, s.count(a), a[:80])
    wr(p, s.replace(a, b))

wr("rust/kira_providers/src/usage.rs", '''//! Token ledger: what each Gemini call reported, per key, model and time.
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
            let monthly_cap = limits.map(|l| {
                let daily = l.rpd.saturating_mul(avg).min(l.tpm.saturating_mul(1440));
                daily.saturating_mul(MONTH_DAYS)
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
        // avg 100 tokens: daily = min(500 * 100, 250_000 * 1440) = 50_000; x30 days
        assert_eq!(lite.monthly_cap, Some(1_500_000));
        let flash = s.models.iter().find(|m| m.model == "gemini-3.8-flash").unwrap();
        // avg 100 tokens: daily = min(20 * 100, ...) = 2_000; x30 days
        assert_eq!(flash.monthly_cap, Some(60_000));
        assert_eq!(s.monthly_cap, Some(1_560_000));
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
''')

H = "rust/kira_host/src/provider_test.rs"
rep(H, '''            let s = kira_providers::usage::shared().summary();
            Ok(json!({"used": s.used, "by_provider": s.by_provider, "by_key": s.by_key}))''',
'''            let s = kira_providers::usage::shared().summary();
            let models: Vec<Value> = s
                .models
                .iter()
                .map(|m| {
                    json!({
                        "model": m.model,
                        "requests_day": m.requests_day,
                        "requests_month": m.requests_month,
                        "tokens_month": m.tokens_month,
                        "rpd": m.rpd,
                        "monthly_cap": m.monthly_cap,
                        "avg_is_estimate": m.avg_is_estimate,
                    })
                })
                .collect();
            Ok(json!({
                "used": s.used,
                "by_provider": s.by_provider,
                "by_key": s.by_key,
                "monthly_cap": s.monthly_cap,
                "models": models,
            }))''')

K = "ui/packages/settings/src/KeysPanel.tsx"
rep(K, "type UsageSummary = { used: number; by_provider: Record<string, number>; by_key: Record<string, number> };",
'''type UsageModel = { model: string; requests_day: number; requests_month: number; tokens_month: number;
  rpd: number | null; monthly_cap: number | null; avg_is_estimate: boolean };
type UsageSummary = { used: number; by_provider: Record<string, number>; by_key: Record<string, number>;
  monthly_cap: number | null; models: UsageModel[] };''')
s = rd(K)
a = s.index("function UsageChart(")
b = s.index("type KeyView = ")
new_chart = '''function UsageChart({ usage, fa }: { usage: UsageSummary | null; fa: boolean }) {
  const used = usage?.used ?? 0;
  const cap = usage?.monthly_cap ?? null;
  const remaining = cap === null ? null : Math.max(cap - used, 0);
  const keys = Object.entries(usage?.by_key ?? {}).sort((x, y) => y[1] - x[1]);
  const providers = Object.entries(usage?.by_provider ?? {}).sort((x, y) => y[1] - x[1]);
  const models = usage?.models ?? [];
  const unknown = fa ? "نامشخص" : "unknown";
  const empty = fa ? "هنوز مصرفی ثبت نشده." : "No usage recorded yet.";
  const estimated = models.some(m => m.avg_is_estimate);
  return <section className="kk-usage" aria-label={fa ? "مصرف توکن ماهانه" : "Monthly token usage"}>
    <header className="kk-usage-head">
      <h2>{fa ? "مصرف توکن ماهانه" : "Monthly token usage"}</h2>
      <span className="kk-usage-stats">
        <span>{fa ? "سقف ماهانه (تخمینی)" : "Monthly cap (est.)"}: <b>{cap === null ? unknown : fmt(cap)}</b></span>
        <span>{fa ? "مصرف‌شده (۳۰ روز)" : "Used (30 days)"}: <b>{fmt(used)}</b></span>
        <span>{fa ? "باقیمانده" : "Remaining"}: <b>{remaining === null ? unknown : fmt(remaining)}</b></span>
      </span>
    </header>
    <div className="kk-usage-bar" role="img" aria-label={fa ? "نمودار مصرف به تفکیک کلید" : "Usage by key"}>
      {used === 0 ? <i style={{ flex: 1, background: "oklch(1 0 0 / 10%)" }} /> :
        keys.map(([label, tokens], i) => <i key={label} title={`${label}: ${fmt(tokens)}`}
          style={{ flex: tokens, background: USAGE_COLORS[i % USAGE_COLORS.length] }} />)}
    </div>
    <div className="kk-usage-cols">
      <div>
        <h3>{fa ? "هر کلید" : "Per key"}</h3>
        {keys.length === 0 ? <p>{empty}</p> : keys.map(([label, tokens], i) =>
          <p key={label}><i style={{ background: USAGE_COLORS[i % USAGE_COLORS.length] }} />{label}<span>{fmt(tokens)}</span></p>)}
      </div>
      <div>
        <h3>{fa ? "هر ارائه‌دهنده" : "Per provider"}</h3>
        {providers.length === 0 ? <p>{empty}</p> : providers.map(([name, tokens], i) =>
          <p key={name}><i style={{ background: USAGE_COLORS[i % USAGE_COLORS.length] }} />{name}<span>{fmt(tokens)}</span></p>)}
      </div>
      <div>
        <h3>{fa ? "هر مدل (درخواست امروز / سقف روزانه)" : "Per model (requests today / daily cap)"}</h3>
        {models.length === 0 ? <p>{empty}</p> : models.map(m =>
          <p key={m.model}><i style={{ background: "oklch(0.7 0.17 162)" }} />{m.model}
            <span>{m.requests_day} / {m.rpd ?? unknown}</span></p>)}
        {estimated && <p className="kk-usage-note">{fa ? "میانگین هر درخواست هنوز اندازه‌گیری نشده؛ ۵ هزار توکن فرض شده." : "Average per request not measured yet; 5,000 tokens assumed."}</p>}
      </div>
    </div>
  </section>;
}

'''
s = s[:a] + new_chart + s[b:]
wr(K, s)
wr("ui/packages/settings/src/keys.css", rd("ui/packages/settings/src/keys.css") + '''
.kk-usage-cols { grid-template-columns: repeat(3, minmax(0, 1fr)); }
.kkeys .kk-usage-note { color: var(--kk-muted); font-size: .7rem; margin-top: .4rem; }
@media (max-width: 900px) { .kk-usage-cols { grid-template-columns: 1fr; } }
''')
print("APPLIED")
