from pathlib import Path

def rep(path, old, new):
    p = Path(path)
    s = p.read_text(encoding="utf-8")
    assert s.count(old) == 1, (path, s.count(old), old[:90])
    p.write_text(s.replace(old, new), encoding="utf-8", newline="\n")

H = "rust/kira_host/src/"

# 1) get_routes returns the strategy and weights
rep(H + "providers.rs",
    '"manual_route_id": manual, "failover_enabled": failover, "registry_valid"',
    '"manual_route_id": manual, "failover_enabled": failover, '
    '"routing_strategy": g("routing_strategy").and_then(|v| v.as_str().map(String::from)).unwrap_or_else(|| "manual".into()), '
    '"routing_weights": g("routing_weights").unwrap_or_else(|| json!({"reliability": 50, "speed": 25, "intelligence": 25})), '
    '"registry_valid"')

# 2) setters (each with its own clone of the settings handle)
rep(H + "providers.rs",
    '    d.register(\n        "providers.set_failover",',
    '''    {
        let h = h.clone();
        d.register(
            "providers.set_routing_strategy",
            Box::new(move |r| {
                let id = r.payload.get("strategy").and_then(Value::as_str).unwrap_or_default();
                if !["manual", "balanced", "smartest", "fastest", "reliable", "custom"].contains(&id) {
                    return Err(bad("unknown routing strategy"));
                }
                h.set("routing_strategy", json!(id), None).map_err(|_| {
                    IpcError::new("internal_error", "could not save routing strategy", true)
                })?;
                Ok(json!({"strategy": id}))
            }),
        )?;
    }
    {
        let h = h.clone();
        d.register(
            "providers.set_routing_weights",
            Box::new(move |r| {
                let read = |k: &str| {
                    r.payload
                        .get(k)
                        .and_then(Value::as_f64)
                        .filter(|v| v.is_finite() && *v >= 0.0 && *v <= 100.0)
                };
                let (Some(reliability), Some(speed), Some(intelligence)) =
                    (read("reliability"), read("speed"), read("intelligence"))
                else {
                    return Err(bad("weights must be numbers from 0 to 100"));
                };
                let value = json!({"reliability": reliability, "speed": speed, "intelligence": intelligence});
                h.set("routing_weights", value.clone(), None).map_err(|_| {
                    IpcError::new("internal_error", "could not save routing weights", true)
                })?;
                Ok(value)
            }),
        )?;
    }
    d.register(
        "providers.set_failover",''')

# 3) planner: a manual pin wins; otherwise order by the chosen strategy
rep(H + "bootstrap.rs",
    '            let failover = sh.get("failover_enabled", None)',
    '            let manual_pinned = !manual.is_empty();\n            let failover = sh.get("failover_enabled", None)')
rep(H + "bootstrap.rs",
    '''            select(
                &routes,
                &settings,
                Query {
                    role: "surface",
                    preferred_route_id: &preferred,
                    ..Default::default()
                },
            )
            .0
        });''',
    '''            let (routed, _) = select(
                &routes,
                &settings,
                Query {
                    role: "surface",
                    preferred_route_id: &preferred,
                    ..Default::default()
                },
            );
            if manual_pinned {
                routed
            } else {
                let saved = sh.get("routing_weights", None).ok();
                let weight = |key: &str, fallback: f64| {
                    saved.as_ref().and_then(|v| v[key].as_f64()).unwrap_or(fallback)
                };
                let custom = kira_chat::strategy::Weights {
                    reliability: weight("reliability", 50.0),
                    speed: weight("speed", 25.0),
                    intelligence: weight("intelligence", 25.0),
                };
                kira_chat::strategy::order(routed, &pick("routing_strategy"), custom)
            }
        });''')

# 4) bridge schema + generated contracts
rep("kira/ui_bridge/ui-bridge-v1.schema.json",
    '    "providers.set_failover": {',
    '''    "providers.set_routing_strategy": {
      "type": "object",
      "properties": {
        "strategy": {
          "type": "string"
        }
      },
      "required": [
        "strategy"
      ],
      "additionalProperties": false
    },
    "providers.set_routing_weights": {
      "type": "object",
      "properties": {
        "reliability": {"type": "number", "minimum": 0, "maximum": 100},
        "speed": {"type": "number", "minimum": 0, "maximum": 100},
        "intelligence": {"type": "number", "minimum": 0, "maximum": 100}
      },
      "required": ["reliability", "speed", "intelligence"],
      "additionalProperties": false
    },
    "providers.set_failover": {''')

rep("ui/packages/settings/src/domain-client.ts",
    '  | "providers.set_failover"',
    '  | "providers.set_routing_strategy" | "providers.set_routing_weights" | "providers.set_failover"')

# 5) Keys UI: routing section becomes live
K = "ui/packages/settings/src/KeysPanel.tsx"
src = Path(K).read_text(encoding="utf-8")
start = src.index("function RoutingStrategy(")
end = src.index("type KeyView = ")
NEW = '''type Weights = { reliability: number; speed: number; intelligence: number };
const FIXED_WEIGHTS: Record<string, Weights> = {
  balanced: { reliability: 50, speed: 25, intelligence: 25 },
  smartest: { reliability: 35, speed: 10, intelligence: 55 },
  fastest: { reliability: 35, speed: 55, intelligence: 10 },
  reliable: { reliability: 70, speed: 15, intelligence: 15 },
};

function RoutingStrategy({ client, fa }: { client: SettingsDomainClient; fa: boolean }) {
  const [strategy, setStrategy] = useState("manual");
  const [custom, setCustom] = useState<Weights>({ reliability: 50, speed: 25, intelligence: 25 });
  const [adjust, setAdjust] = useState(false);
  const [status, setStatus] = useState("");
  const items: [string, string][] = [
    ["manual", fa ? "دستی" : "Manual"], ["balanced", fa ? "متعادل" : "Balanced"],
    ["smartest", fa ? "هوشمندترین" : "Smartest"], ["fastest", fa ? "سریع‌ترین" : "Fastest"],
    ["reliable", fa ? "قابل‌اعتمادترین" : "Most reliable"], ["custom", fa ? "سفارشی" : "Custom"],
    ["decision", fa ? "تصمیم" : "Decision"],
  ];

  useEffect(() => {
    void client.call("providers.get_routes", {}).then(reply => {
      const r = reply as Record<string, unknown>;
      if (typeof r.routing_strategy === "string") setStrategy(r.routing_strategy);
      const w = r.routing_weights as Partial<Weights> | undefined;
      if (w) setCustom({ reliability: Number(w.reliability ?? 50), speed: Number(w.speed ?? 25), intelligence: Number(w.intelligence ?? 25) });
    }).catch(() => undefined);
  }, [client]);

  const failure = (error: unknown) => error instanceof Error ? error.message : (fa ? "درخواست ناموفق بود." : "Request failed.");
  const choose = async (id: string) => {
    setStatus("");
    try {
      await client.call("providers.set_routing_strategy", { strategy: id });
      setStrategy(id);
    } catch (error) { setStatus(failure(error)); }
  };
  const applyCustom = async () => {
    setStatus("");
    try {
      await client.call("providers.set_routing_weights", { ...custom });
      await client.call("providers.set_routing_strategy", { strategy: "custom" });
      setStrategy("custom");
      setAdjust(false);
    } catch (error) { setStatus(failure(error)); }
  };

  const shown = strategy === "custom" ? custom : FIXED_WEIGHTS[strategy];
  const total = shown ? shown.reliability + shown.speed + shown.intelligence : 0;
  const pct = (v: number) => (total > 0 ? Math.round((v / total) * 100) : 0);
  const summary = shown
    ? `${fa ? "قابلیت اطمینان" : "reliability"} ${pct(shown.reliability)}% · ${fa ? "سرعت" : "speed"} ${pct(shown.speed)}% · ${fa ? "هوش" : "intelligence"} ${pct(shown.intelligence)}%`
    : "";
  const note = strategy === "manual"
    ? (fa ? "درخواست‌ها به مدلی می‌روند که خودت انتخاب کرده‌ای." : "Requests go to the model you choose yourself.")
    : (fa ? "امتیازها تخمینی هستند، نه اندازه‌گیری زنده." : "Scores are estimates per model, not live measurements.");

  return <section className="kk-routing" aria-label={fa ? "استراتژی مسیریابی" : "Routing strategy"}>
    <header className="kk-routing-head">
      <h2>{fa ? "استراتژی مسیریابی" : "Routing strategy"}</h2>
      <span className="kk-routing-note">{summary}</span>
    </header>
    <div className="kk-segments kk-routing-tabs" role="group">
      {items.map(([id, label]) => <button type="button" key={id} aria-selected={strategy === id}
        disabled={id === "decision"} title={id === "decision" ? (fa ? "نیاز به کلید Cloudflare یا OpenRouter" : "Needs a Cloudflare or OpenRouter key") : undefined}
        onClick={() => void choose(id)}>{label}</button>)}
      {strategy === "custom" && <button type="button" onClick={() => setAdjust(v => !v)}>{fa ? "تنظیم" : "Adjust"}</button>}
    </div>
    {adjust && strategy === "custom" && <div className="kk-adjust">
      {(["reliability", "speed", "intelligence"] as const).map(key => <label key={key}>
        <span>{key === "reliability" ? (fa ? "قابلیت اطمینان" : "Reliability") : key === "speed" ? (fa ? "سرعت" : "Speed") : (fa ? "هوش" : "Intelligence")} {custom[key]}</span>
        <input type="range" min={0} max={100} value={custom[key]}
          onChange={event => setCustom({ ...custom, [key]: Number(event.target.value) })} />
      </label>)}
      <button type="button" className="kk-btn is-primary" onClick={() => void applyCustom()}>{fa ? "اعمال" : "Applied"}</button>
    </div>}
    <p className="kk-routing-note">{note}</p>
    {status && <p className="kk-error" role="status">{status}</p>}
  </section>;
}

'''
src = src[:start] + NEW + src[end:]
src = src.replace("<RoutingStrategy fa={fa} />", "<RoutingStrategy client={client} fa={fa} />", 1)
Path(K).write_text(src, encoding="utf-8", newline="\n")

Path("ui/packages/settings/src/keys.css").write_text(
    Path("ui/packages/settings/src/keys.css").read_text(encoding="utf-8") + '''
.kk-adjust { display: grid; gap: .6rem; margin-top: .6rem; padding: .75rem 1rem; border: 1px solid var(--kk-line); border-radius: .75rem; }
.kkeys .kk-adjust label { display: grid; gap: .25rem; font-size: .8rem; }
.kkeys .kk-adjust input[type="range"] { width: 100%; }
''', encoding="utf-8")
print("APPLIED")
