from pathlib import Path
import re

def rd(p):
    return Path(p).read_text(encoding="utf-8")

def wr(p, s):
    Path(p).write_text(s, encoding="utf-8", newline="\n")

def rep(p, a, b, count=1):
    s = rd(p)
    assert s.count(a) == count, (p, s.count(a), a[:70])
    wr(p, s.replace(a, b))

P = "rust/kira_providers/src/"

wr(P + "usage.rs", '''//! Token ledger: records what each provider call reported and sums it per provider, key and model.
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
''')

# lib.rs
rep(P + "lib.rs", "pub mod ollama;\n", "pub mod ollama;\npub mod usage;\n")

# gemini.rs
g = P + "gemini.rs"
rep(g, "pub struct GeminiProvider {\n    base_url: String,\n    keys: Arc<dyn KeySource>,\n}",
    "pub struct GeminiProvider {\n    base_url: String,\n    keys: Arc<dyn KeySource>,\n    usage: Arc<crate::usage::UsageLedger>,\n}")
rep(g, "            keys,\n        }\n    }\n}",
    "            keys,\n            usage: crate::usage::shared(),\n        }\n    }\n\n    /// Token counts the provider reported, per key label and model. Nothing is estimated.\n    pub fn usage(&self) -> Arc<crate::usage::UsageLedger> {\n        self.usage.clone()\n    }\n}")
rep(g, "    cancel: &AtomicBool,\n    emit: &mut dyn FnMut(&str),\n) -> Result<TurnOutput, ProviderError> {\n    let mut full = String::new();",
    "    cancel: &AtomicBool,\n    emit: &mut dyn FnMut(&str),\n    on_usage: &mut dyn FnMut(u64, u64),\n) -> Result<TurnOutput, ProviderError> {\n    let mut full = String::new();\n    let mut usage: Option<(u64, u64)> = None;")
rep(g, "        if let Some(reason) = v[\"promptFeedback\"][\"blockReason\"].as_str() {",
    "        if let Some(reported) = crate::usage::gemini_usage(&v) {\n            usage = Some(reported);\n        }\n        if let Some(reason) = v[\"promptFeedback\"][\"blockReason\"].as_str() {")
rep(g, "    if cancel.load(std::sync::atomic::Ordering::SeqCst) {\n        calls.clear();\n    }\n    Ok(TurnOutput { text: full, calls })",
    "    if let Some((input, output)) = usage {\n        on_usage(input, output);\n    }\n    if cancel.load(std::sync::atomic::Ordering::SeqCst) {\n        calls.clear();\n    }\n    Ok(TurnOutput { text: full, calls })")
rep(g, "        for (index, key) in keys.iter().enumerate() {\n",
    "        for (index, key) in keys.iter().enumerate() {\n            let label = format!(\"google-key-{}\", index + 1);\n")
rep(g, "                Ok(resp) => return read_stream(resp, cancel, emit),",
    "                Ok(resp) => {\n                    let mut record = |input: u64, output: u64| {\n                        self.usage.record(\"google\", &label, &route.model, input, output);\n                    };\n                    return read_stream(resp, cancel, emit, &mut record);\n                }")

# tests/providers.rs: minimal_thinking fields
t = "rust/kira_providers/tests/providers.rs"
s = rd(t)
s = s.replace("        vision_enabled: false,\n    }\n}\n\nfn req()", "        vision_enabled: false,\n        minimal_thinking: false,\n    }\n}\n\nfn req()", 1)
s = s.replace("        replay_policy: kira_chat::retry::ReplayPolicy::Never,\n        timeout: Duration::from_secs(5),\n    }",
              "        replay_policy: kira_chat::retry::ReplayPolicy::Never,\n        timeout: Duration::from_secs(5),\n        minimal_thinking: false,\n    }")
wr(t, s)

# host IPC
rep("rust/kira_host/src/provider_test.rs",
    '    d.register(\n        "providers.test_connection",',
    '''    d.register(
        "usage.summary",
        Box::new(move |_r| {
            let s = kira_providers::usage::shared().summary();
            Ok(json!({"used": s.used, "by_provider": s.by_provider, "by_key": s.by_key}))
        }),
    )?;
    d.register(
        "providers.test_connection",''')

# schema
rep("kira/ui_bridge/ui-bridge-v1.schema.json", '    "emotion.current": {',
    '    "usage.summary": {\n      "type": "object",\n      "properties": {},\n      "additionalProperties": false\n    },\n    "emotion.current": {')

# UI: domain commands
rep("ui/packages/settings/src/domain-client.ts", "export type DomainCommand =\n",
    'export type DomainCommand =\n  | "usage.summary"\n  | "providers.list_google_keys" | "providers.add_google_keys" | "providers.remove_google_key" | "providers.set_google_key_enabled"\n')

K = "ui/packages/settings/src/KeysPanel.tsx"
rep(K, '  const [status, setStatus] = useState("");\n', '''  const [status, setStatus] = useState("");
  const [usage, setUsage] = useState<UsageSummary | null>(null);

  const loadUsage = useCallback(async () => {
    try {
      const reply = (await client.call("usage.summary", {})) as UsageSummary;
      setUsage(reply);
    } catch {
      setUsage(null);
    }
  }, [client]);

  useEffect(() => {
    void loadUsage();
    const timer = window.setInterval(() => void loadUsage(), 20000);
    return () => window.clearInterval(timer);
  }, [loadUsage]);
''')
rep(K, "type KeyView = ", '''type UsageSummary = { used: number; by_provider: Record<string, number>; by_key: Record<string, number> };
const USAGE_COLORS = ["#3b82f6", "#f97316", "#eab308", "#10b981", "#a855f7", "#ef4444"];
const fmt = (n: number) => n >= 1_000_000 ? `${(n / 1_000_000).toFixed(1)}M` : n >= 1_000 ? `${(n / 1_000).toFixed(1)}K` : String(n);

function UsageChart({ usage, fa }: { usage: UsageSummary | null; fa: boolean }) {
  const used = usage?.used ?? 0;
  const keys = Object.entries(usage?.by_key ?? {}).sort((a, b) => b[1] - a[1]);
  const providers = Object.entries(usage?.by_provider ?? {}).sort((a, b) => b[1] - a[1]);
  const none = fa ? "بدون بودجه" : "No budget set";
  const empty = fa ? "هنوز مصرفی ثبت نشده." : "No usage recorded yet.";
  return <section className="kk-usage" aria-label={fa ? "مصرف توکن" : "Token usage"}>
    <header className="kk-usage-head">
      <h2>{fa ? "مصرف توکن" : "Token usage"}</h2>
      <span className="kk-usage-stats">
        <span>{fa ? "کل توکن‌ها" : "Total"}: <b>{none}</b></span>
        <span>{fa ? "مصرف‌شده" : "Used"}: <b>{fmt(used)}</b></span>
        <span>{fa ? "باقیمانده" : "Remaining"}: <b>{none}</b></span>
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
    </div>
  </section>;
}

type KeyView = ''')
rep(K, '    <div className="kk-page">\n      <header className="kk-head">',
    '    <div className="kk-page">\n      <UsageChart usage={usage} fa={fa} />\n      <header className="kk-head">')
rep(K, '<Switch on small={true} disabled={busy} label={`Key', '<Switch small={true} disabled={busy} label={`Key')
rep(K, '<textarea rows={4} value={draft}', '<textarea rows={4} data-secret="true" value={draft}')

wr("ui/packages/settings/src/keys.css", rd("ui/packages/settings/src/keys.css") + '''
.kkeys textarea[data-secret="true"] { -webkit-text-security: disc; }
.kk-usage { margin-bottom: 2rem; padding: 1rem 1.25rem; border: 1px solid var(--kk-line); border-radius: 1rem; background: var(--kk-card); }
.kk-usage-head { display: flex; flex-wrap: wrap; justify-content: space-between; gap: .5rem 1rem; align-items: baseline; margin-bottom: .75rem; }
.kkeys .kk-usage h2 { font-size: .95rem; font-weight: 600; }
.kk-usage-stats { display: flex; flex-wrap: wrap; gap: 1rem; font-size: .8rem; color: var(--kk-muted); }
.kk-usage-stats b { color: var(--kk-fg); font-weight: 500; font-variant-numeric: tabular-nums; }
.kk-usage-bar { display: flex; gap: 2px; height: .6rem; border-radius: 99px; overflow: hidden; background: oklch(1 0 0 / 8%); }
.kk-usage-bar i { display: block; min-width: 4px; }
.kk-usage-cols { display: grid; grid-template-columns: 1fr 1fr; gap: 1.5rem; margin-top: .9rem; }
.kkeys .kk-usage h3 { font-size: .7rem; font-weight: 500; letter-spacing: .03em; color: var(--kk-muted); margin-bottom: .4rem; }
.kkeys .kk-usage p { display: flex; align-items: center; gap: .5rem; font-size: .8rem; padding: .15rem 0; }
.kkeys .kk-usage p span { margin-inline-start: auto; font-variant-numeric: tabular-nums; color: var(--kk-muted); }
.kkeys .kk-usage p i { width: .5rem; height: .5rem; border-radius: 50%; flex: none; }
@media (max-width: 640px) { .kk-usage-cols { grid-template-columns: 1fr; } }
''')

T = "ui/packages/settings/src/secret-isolation.test.js"
rep(T, '  assert.match(keys, /type="password"/);',
    '  assert.match(keys, /data-secret="true"/);\n  assert.match(await read("./keys.css"), /-webkit-text-security: disc/);')
print("APPLIED")
