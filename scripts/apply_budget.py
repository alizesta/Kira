from pathlib import Path

def rep(p, a, b):
    p = Path(p)
    s = p.read_text(encoding="utf-8")
    assert s.count(a) == 1, (str(p), s.count(a), a[:80])
    p.write_text(s.replace(a, b), encoding="utf-8", newline="\n")

U = "rust/kira_providers/src/usage.rs"

rep(U, "#[derive(Clone, Debug)]\nstruct Event {",
'''/// Monthly token budgets as published by FreeLLMAPI for the same models. These are its own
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
struct Event {''')

rep(U, '''            let monthly_cap = limits.map(|l| {
                let daily = l.rpd.saturating_mul(avg).min(l.tpm.saturating_mul(1440));
                daily.saturating_mul(MONTH_DAYS)
            });''',
'''            // A FreeLLMAPI budget wins; otherwise fall back to the free-tier estimate.
            let monthly_cap = freellmapi_budget(&model).or_else(|| {
                limits.map(|l| {
                    let daily = l.rpd.saturating_mul(avg).min(l.tpm.saturating_mul(1440));
                    daily.saturating_mul(MONTH_DAYS)
                })
            });''')

rep(U, '''        // avg 100 tokens: daily = min(500 * 100, 250_000 * 1440) = 50_000; x30 days
        assert_eq!(lite.monthly_cap, Some(1_500_000));''',
'''        // FreeLLMAPI budget for the lite model
        assert_eq!(lite.monthly_cap, Some(9_000_000));''')
rep(U, '''        // avg 100 tokens: daily = min(20 * 100, ...) = 2_000; x30 days
        assert_eq!(flash.monthly_cap, Some(60_000));
        assert_eq!(s.monthly_cap, Some(1_560_000));''',
'''        assert_eq!(flash.monthly_cap, Some(9_000_000));
        assert_eq!(s.monthly_cap, Some(18_000_000));''')

K = "ui/packages/settings/src/KeysPanel.tsx"
rep(K, '<span>{fa ? "سقف ماهانه (تخمینی)" : "Monthly cap (est.)"}: <b>',
       '<span>{fa ? "بودجه‌ی ماهانه" : "Monthly budget"}: <b>')
rep(K, '<h2>{fa ? "مصرف توکن ماهانه" : "Monthly token usage"}</h2>',
       '<h2>{fa ? "مصرف توکن ماهانه" : "Monthly token usage"}</h2>')
rep(K, '<h3>{fa ? "هر مدل (درخواست امروز / سقف روزانه)" : "Per model (requests today / daily cap)"}</h3>',
       '<h3>{fa ? "هر مدل (درخواست امروز / سقف روزانه)" : "Per model (requests today / daily cap)"}</h3>')
print("APPLIED")
