from pathlib import Path

def rep(p, a, b):
    p = Path(p)
    s = p.read_text(encoding="utf-8")
    assert s.count(a) == 1, (str(p), s.count(a), a[:80])
    p.write_text(s.replace(a, b), encoding="utf-8", newline="\n")

K = "ui/packages/settings/src/KeysPanel.tsx"
component = '''function RoutingStrategy({ fa }: { fa: boolean }) {
  const items: [string, string][] = [
    ["manual", fa ? "دستی" : "Manual"],
    ["balanced", fa ? "متعادل" : "Balanced"],
    ["smartest", fa ? "هوشمندترین" : "Smartest"],
    ["fastest", fa ? "سریع‌ترین" : "Fastest"],
    ["reliable", fa ? "قابل‌اعتمادترین" : "Most reliable"],
    ["custom", fa ? "سفارشی" : "Custom"],
    ["decision", fa ? "تصمیم" : "Decision"],
  ];
  const soon = fa ? "هنوز پشتیبانی نمی‌شود" : "Not available yet";
  return <section className="kk-routing" aria-label={fa ? "استراتژی مسیریابی" : "Routing strategy"}>
    <header className="kk-routing-head">
      <h2>{fa ? "استراتژی مسیریابی" : "Routing strategy"}</h2>
      <span className="kk-routing-note">{fa ? "فعلاً فقط حالت دستی فعال است." : "Only Manual routing is active for now."}</span>
    </header>
    <div className="kk-segments kk-routing-tabs" role="group">
      {items.map(([id, label]) => <button type="button" key={id} aria-selected={id === "manual"}
        disabled={id !== "manual"} title={id === "manual" ? undefined : soon}>{label}</button>)}
    </div>
    <p className="kk-routing-note">{fa ? "درخواست‌ها به مدلی می‌روند که خودت انتخاب کرده‌ای." : "Requests go to the model you choose yourself."}</p>
  </section>;
}

'''
rep(K, "type KeyView = ", component + "type KeyView = ")
rep(K, "      <UsageChart usage={usage} fa={fa} />\n",
       "      <UsageChart usage={usage} fa={fa} />\n      <RoutingStrategy fa={fa} />\n")
css = Path("ui/packages/settings/src/keys.css")
css.write_text(css.read_text(encoding="utf-8") + '''
.kk-routing { margin-bottom: 2rem; padding: 1rem 1.25rem; border: 1px solid var(--kk-line); border-radius: 1rem; background: var(--kk-card); }
.kk-routing-head { display: flex; flex-wrap: wrap; justify-content: space-between; gap: .5rem 1rem; align-items: baseline; margin-bottom: .75rem; }
.kkeys .kk-routing h2 { font-size: .95rem; font-weight: 600; }
.kkeys .kk-routing-note { font-size: .75rem; color: var(--kk-muted); }
.kkeys .kk-routing-tabs { display: flex; flex-wrap: wrap; width: max-content; max-width: 100%; }
.kkeys .kk-routing-tabs button:disabled { opacity: .6; }
.kkeys .kk-routing p { margin-top: .6rem; }
''', encoding="utf-8")
print("APPLIED")
