// Layout follows the Keys page of FreeLLMAPI (MIT, (c) 2026 Tashfeen Ahmed).
import { useCallback, useEffect, useState, type ChangeEvent, type MouseEvent as ReactMouseEvent, type ReactNode } from "react";
import "@fontsource-variable/geist";
import type { SettingsDomainClient } from "./domain-client";
import { providerValidationMessage } from "./connection-test.js";
import { FreeModels } from "./FreeModels";
import "./keys.css";

type DialogMode = "add" | "edit";
type KeyEntry = { index: number; enabled?: boolean; state: string; validation: string; http_status?: number };
type UsageModel = { model: string; requests_day: number; requests_month: number; tokens_month: number;
  rpd: number | null; monthly_cap: number | null; avg_is_estimate: boolean };
type UsageSummary = { used: number; by_provider: Record<string, number>; by_key: Record<string, number>;
  monthly_cap: number | null; models: UsageModel[] };

type ModelCapabilityView = {
  model_id: string; workload: string; api_family: string;
  api_methods: string[]; input_modalities: string[]; output_modalities: string[];
  function_calling: boolean | null; thinking: boolean | null;
  free_tier_context_caching: boolean | null; context_caching_scope: string;
  max_session_seconds: number | null; session_resumption: boolean | null;
  availability: string; source: string; verified: string;
};
type CatalogModelView = {
  id: string; display_name: string; methods: string[];
  input_token_limit: number | null; output_token_limit: number | null;
  thinking: boolean | null; api_capability: ModelCapabilityView | null;
  present: boolean; tier: string; tier_source: string; tier_verified: string;
  enabled: boolean; priority: number | null; owner_allowed: boolean;
};
type CatalogProjectView = { project: string; keys: number[]; models: CatalogModelView[] };
type ModelCatalogView = {
  projects: CatalogProjectView[]; key_projects: Record<string, string>;
  capability_catalog: ModelCapabilityView[];
  refresh?: Array<{ project: string; keys_tried: number; models: number; ok: boolean; complete: boolean; partial: boolean; error?: string | null }>;
};

const USAGE_COLORS = ["#3b82f6", "#f97316", "#eab308", "#10b981", "#a855f7", "#ef4444"];
const fmt = (n: number) => n >= 1_000_000 ? `${(n / 1_000_000).toFixed(1)}M` : n >= 1_000 ? `${(n / 1_000).toFixed(1)}K` : String(n);

function UsageChart({ usage, fa }: { usage: UsageSummary | null; fa: boolean }) {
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
        <span>{fa ? "بودجه‌ی ماهانه" : "Monthly budget"}: <b>{cap === null ? unknown : fmt(cap)}</b></span>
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

type Weights = { reliability: number; speed: number; intelligence: number };
const FIXED_WEIGHTS: Record<string, Weights> = {
  balanced: { reliability: 50, speed: 25, intelligence: 25 },
  smartest: { reliability: 35, speed: 10, intelligence: 55 },
  fastest: { reliability: 35, speed: 55, intelligence: 10 },
  reliable: { reliability: 70, speed: 15, intelligence: 15 },
};

const MODEL_SCORES: Record<string, [number, number, number]> = {
  "gemini-helium": [0.7, 0.45, 1.0],
  "gemini-4-hydrogen": [0.8, 0.3, 1.0],
  "gemini-3.8-flash": [0.8, 0.6, 0.8],
  "gemini-flash-lite-latest": [0.8, 1.0, 0.5],
};
type RouteRow = { id: string; model: string };

function RoutingStrategy({ client, fa }: { client: SettingsDomainClient; fa: boolean }) {
  const [strategy, setStrategy] = useState("manual");
  const [custom, setCustom] = useState<Weights>({ reliability: 50, speed: 25, intelligence: 25 });
  const [adjust, setAdjust] = useState(false);
  const [status, setStatus] = useState("");
  const [routes, setRoutes] = useState<RouteRow[]>([]);
  const items: [string, string][] = [
    ["manual", fa ? "دستی" : "Manual"], ["balanced", fa ? "متعادل" : "Balanced"],
    ["smartest", fa ? "هوشمندترین" : "Smartest"], ["fastest", fa ? "سریع‌ترین" : "Fastest"],
    ["reliable", fa ? "قابل‌اعتمادترین" : "Most reliable"], ["custom", fa ? "سفارشی" : "Custom"],
    ["decision", fa ? "تصمیم" : "Decision"],
  ];

  useEffect(() => {
    void client.call("providers.get_routes", {}).then(reply => {
      const r = reply as Record<string, unknown>;
      if (Array.isArray(r.routes)) setRoutes((r.routes as Record<string, unknown>[]).map(x => ({ id: String(x.id ?? x.route_id ?? ""), model: String(x.model ?? "") })).filter(x => x.model));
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
  const ranked = shown && total > 0 ? routes.map(r => {
    const [rel, spd, intel] = MODEL_SCORES[r.model] ?? [0.5, 0.5, 0.5];
    return { ...r, score: (rel * shown.reliability + spd * shown.speed + intel * shown.intelligence) / total };
  }).sort((a, b) => b.score - a.score) : [];
  const desc: Record<string, [string, string]> = {
    manual: ["فقط مدلی که انتخاب کرده‌ای.", "Only the model you pinned."],
    balanced: ["تعادل بین اطمینان، سرعت و هوش.", "A balance of reliability, speed and intelligence."],
    smartest: ["اولویت با قوی‌ترین مدل؛ کندتر است.", "Strongest model first; slower."],
    fastest: ["اولویت با کم‌تأخیرترین مدل.", "Lowest-latency model first."],
    reliable: ["اولویت با مدلی که کمتر خطا می‌دهد.", "Model least likely to fail first."],
    custom: ["وزن‌ها را خودت با «تنظیم» تعیین می‌کنی.", "You set the weights with Adjust."],
  };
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
    {desc[strategy] && <p className="kk-routing-note">{fa ? desc[strategy][0] : desc[strategy][1]}</p>}
    {ranked.length > 0 && <ol className="kk-routing-rank" aria-label={fa ? "ترتیب مدل‌ها" : "Model order"}>
      {ranked.map((r, i) => <li key={r.id}><b>{i + 1}</b><span dir="ltr">{r.model}</span>
        <i style={{ width: `${Math.round(r.score * 100)}%` }} /><em>{Math.round(r.score * 100)}</em></li>)}
    </ol>}
    {adjust && strategy === "custom" && <div className="kk-adjust">
      {(["reliability", "speed", "intelligence"] as const).map(key => <label key={key}>
        <span>{key === "reliability" ? (fa ? "قابلیت اطمینان" : "Reliability") : key === "speed" ? (fa ? "سرعت" : "Speed") : (fa ? "هوش" : "Intelligence")} {custom[key]}</span>
        <input type="range" min={0} max={100} value={custom[key]}
          onChange={event => setCustom({ ...custom, [key]: Number(event.target.value) })} />
      </label>)}
      <button type="button" className="kk-btn is-primary" onClick={() => void applyCustom()}>{fa ? "اعمال" : "Apply"}</button>
    </div>}
    <p className="kk-routing-note">{note}</p>
    {status && <p className="kk-error" role="status">{status}</p>}
  </section>;
}


function ModelCatalogPanel({ catalog, fa, busy, onPreference }: {
  catalog: ModelCatalogView;
  fa: boolean;
  busy: boolean;
  onPreference: (project: string, model: string, patch: Record<string, unknown>) => void;
}) {
  const unknown = fa ? "نامشخص" : "Unknown";
  const yesNo = (value: boolean | null | undefined) => value === true ? (fa ? "بله" : "Yes")
    : value === false ? (fa ? "خیر" : "No") : unknown;
  const token = (value: number | null) => value === null ? unknown : fmt(value);
  const cell = { padding: "7px 8px", whiteSpace: "nowrap" as const, verticalAlign: "top" as const };
  const head = { ...cell, textAlign: "left" as const, opacity: 0.7, fontWeight: 500 };
  return <section className="kk-usage" aria-label={fa ? "کاتالوگ مدل‌ها" : "Model catalogue"}>
    <header className="kk-usage-head">
      <h2>{fa ? "کاتالوگ مدل‌ها به تفکیک پروژه" : "Discovered models by project"}</h2>
      <span className="kk-usage-note">{fa
        ? "فقط Check All فهرست رسمی را تازه می‌کند؛ مدل‌های تازه به‌صورت پیش‌فرض خاموش‌اند."
        : "Only Check All refreshes ListModels; newly discovered models start disabled."}</span>
    </header>
    {catalog.projects.length === 0 ? <p className="kk-muted">{fa
      ? "هنوز کشفی انجام نشده؛ Check All را اجرا کن."
      : "No project catalogue yet. Run Check All to discover models."}</p> : catalog.projects.map(project =>
      <div key={project.project} style={{ marginBottom: 18 }}>
        <h3>{project.project} <span className="kk-muted">· {fa ? "کلیدها" : "keys"} #{project.keys.join(", #") || "—"}</span></h3>
        <div style={{ overflowX: "auto" }}>
          <table style={{ width: "100%", borderCollapse: "collapse", fontSize: 12 }}>
            <thead><tr>
              <th style={head}>{fa ? "مدل" : "Model"}</th>
              <th style={head}>{fa ? "روش‌های کشف‌شده" : "ListModels methods"}</th>
              <th style={head}>{fa ? "خانواده API" : "API family"}</th>
              <th style={head}>{fa ? "پلن و منبع" : "Tier & evidence"}</th>
              <th style={head}>{fa ? "توکن‌ها" : "Tokens"}</th>
              <th style={head}>{fa ? "فعال" : "Enabled"}</th>
              <th style={head}>{fa ? "اولویت" : "Priority"}</th>
              <th style={head}>{fa ? "اجازه مالک" : "Owner allow"}</th>
            </tr></thead>
            <tbody>{project.models.map(model => {
              const capability = model.api_capability;
              return <tr key={model.id} style={{ borderTop: "1px solid oklch(1 0 0 / 8%)" }}>
                <td style={{ ...cell, whiteSpace: "normal", minWidth: 170 }}>
                  <div>{model.display_name || model.id}</div><code className="kk-muted">{model.id}</code>
                  {!model.present && <span className="kk-pill is-paused">{fa ? "حذف‌شده" : "Removed"}</span>}
                </td>
                <td style={{ ...cell, whiteSpace: "normal", minWidth: 130 }}>{model.methods?.join(", ") || unknown}</td>
                <td style={{ ...cell, whiteSpace: "normal", minWidth: 190 }}>
                  {capability?.api_family ?? unknown}
                  {capability && <small className="kk-muted" style={{ display: "block" }}>
                    {(capability.input_modalities ?? []).join("/") || unknown} → {(capability.output_modalities ?? []).join("/") || unknown}
                  </small>}
                </td>
                <td style={{ ...cell, whiteSpace: "normal", minWidth: 180 }}>
                  <b>{model.tier === "free" ? "Free" : model.tier === "paid" ? "Paid" : unknown}</b>
                  <small className="kk-muted" style={{ display: "block" }}>
                    {model.tier_source || unknown}{model.tier_verified ? " · " + model.tier_verified : ""}
                  </small>
                </td>
                <td style={cell}>
                  {token(model.input_token_limit)} / {token(model.output_token_limit)}
                  <small className="kk-muted" style={{ display: "block" }}>Thinking: {yesNo(model.thinking)}</small>
                </td>
                <td style={cell}><input aria-label={model.id + " enabled"} type="checkbox" checked={model.enabled}
                  disabled={busy || !model.present} onChange={event => onPreference(project.project, model.id, { enabled: event.target.checked })} /></td>
                <td style={cell}><input aria-label={model.id + " priority"} type="number" min="0" step="1"
                  defaultValue={model.priority ?? ""} disabled={busy || !model.present} style={{ width: 64 }}
                  onBlur={event => {
                    const value = event.currentTarget.value.trim();
                    const priority = value === "" ? null : Number(value);
                    if (priority === null || (Number.isSafeInteger(priority) && priority >= 0)) {
                      onPreference(project.project, model.id, { priority });
                    }
                  }} /></td>
                <td style={cell}><input aria-label={model.id + " owner allowed"} type="checkbox"
                  checked={model.owner_allowed} disabled={busy || !model.present}
                  onChange={event => onPreference(project.project, model.id, { owner_allowed: event.target.checked })} /></td>
              </tr>;
            })}</tbody>
          </table>
        </div>
      </div>
    )}
    <details style={{ marginTop: 12 }}>
      <summary style={{ cursor: "pointer" }}>{fa ? "اطلاعات مستند APIهای تخصصی و مدل‌های گزارش‌شده" : "Documented API capabilities and reported model IDs"}</summary>
      <p className="kk-usage-note">{fa
        ? "این فراداده از مستند رسمی یا یادداشت صریح مالک می‌آید؛ ListModels به‌تنهایی modality، function calling یا API family را گزارش نمی‌کند. مدل gemini-decision-1 تا زمان تأیید شناسه، قابل انتخاب نیست."
        : "This metadata comes from official documentation or explicit owner evidence; ListModels alone does not report modalities, function calling or API family. gemini-decision-1 remains unverified and must not be selected."}</p>
      <div style={{ overflowX: "auto" }}>
        <table style={{ width: "100%", borderCollapse: "collapse", fontSize: 12 }}>
          <thead><tr>
            <th style={head}>Model</th><th style={head}>Workload</th><th style={head}>API family</th>
            <th style={head}>Input → output</th><th style={head}>Constraints</th><th style={head}>Availability / verified</th><th style={head}>Source</th>
          </tr></thead>
          <tbody>{catalog.capability_catalog.map(capability => <tr key={capability.model_id} style={{ borderTop: "1px solid oklch(1 0 0 / 8%)" }}>
            <td style={{ ...cell, whiteSpace: "normal" }}><code>{capability.model_id}</code></td>
            <td style={cell}>{capability.workload}</td>
            <td style={{ ...cell, whiteSpace: "normal", minWidth: 180 }}>{capability.api_family}</td>
            <td style={{ ...cell, whiteSpace: "normal" }}>{capability.input_modalities.join("/") || unknown} → {capability.output_modalities.join("/") || unknown}</td>
            <td style={{ ...cell, whiteSpace: "normal" }}>
              {capability.max_session_seconds === null ? "" : capability.max_session_seconds + "s"}
              {capability.session_resumption ? " · resumable" : ""}
              {capability.free_tier_context_caching === false ? " · " + capability.context_caching_scope + ": cache off" : ""}
              {capability.function_calling === null ? "" : " · function calling " + yesNo(capability.function_calling)}
              {capability.thinking === null ? "" : " · thinking " + yesNo(capability.thinking)}
              {!capability.max_session_seconds && capability.free_tier_context_caching !== false && capability.function_calling === null && capability.thinking === null ? unknown : ""}
            </td>
            <td style={{ ...cell, whiteSpace: "normal" }}>{capability.availability}{capability.verified ? " · " + capability.verified : ""}</td>
            <td style={{ ...cell, whiteSpace: "normal", maxWidth: 270, overflowWrap: "anywhere" }}>{capability.source || unknown}</td>
          </tr>)}</tbody>
        </table>
      </div>
    </details>
  </section>;
}

type KeyView = KeyEntry & { tone: "healthy" | "paused" | "issue" | "unknown" | "disabled"; message: string };

const GOOGLE_KEYS_URL = "https://aistudio.google.com/app/apikey";

const paths = {
  plus: "M5 12h14M12 5v14",
  more: "M12 12h.01M19 12h.01M5 12h.01",
  down: "m6 9 6 6 6-6",
  right: "m9 18 6-6-6-6",
  alert: "M12 22a10 10 0 1 0 0-20 10 10 0 0 0 0 20ZM12 8v4M12 16h.01",
  pencil: "M17 3a2.8 2.8 0 0 1 4 4L7.5 20.5 2 22l1.5-5.5Z",
  key: "m21 2-9.6 9.6M15.5 7.5l3 3L22 7l-3-3M7.5 14a4.5 4.5 0 1 0 0 9 4.5 4.5 0 0 0 0-9Z",
  flask: "M10 2v7.5a2 2 0 0 1-.2.9L4.7 20.5a1 1 0 0 0 .9 1.5h12.8a1 1 0 0 0 .9-1.5L14.2 10.4a2 2 0 0 1-.2-.9V2M8.5 2h7M7 16h10",
  sparkles: "M9.9 15.5A2 2 0 0 0 8.5 14.1l-6.1-1.6a.5.5 0 0 1 0-1l6.1-1.6A2 2 0 0 0 9.9 8.5l1.6-6.1a.5.5 0 0 1 1 0l1.6 6.1a2 2 0 0 0 1.4 1.4l6.1 1.6a.5.5 0 0 1 0 1l-6.1 1.6a2 2 0 0 0-1.4 1.4l-1.6 6.1a.5.5 0 0 1-1 0Z",
  external: "M15 3h6v6M10 14 21 3M18 13v6a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2V8a2 2 0 0 1 2-2h6",
  link: "M10 13a5 5 0 0 0 7.5.5l3-3a5 5 0 0 0-7-7l-1.7 1.7M14 11a5 5 0 0 0-7.5-.5l-3 3a5 5 0 0 0 7 7l1.7-1.7",
  refresh: "M3 12a9 9 0 0 1 9-9 9.8 9.8 0 0 1 6.7 2.7L21 8M21 3v5h-5M21 12a9 9 0 0 1-9 9 9.8 9.8 0 0 1-6.7-2.7L3 16M8 16H3v5",
  trash: "M3 6h18M19 6v14a2 2 0 0 1-2 2H7a2 2 0 0 1-2-2V6M8 6V4a2 2 0 0 1 2-2h4a2 2 0 0 1 2 2v2",
  check: "M20 6 9 17l-5-5"
};
const Icon = ({ name, size = 14 }: { name: keyof typeof paths; size?: number }) =>
  <svg width={size} height={size} viewBox="0 0 24 24" fill="none" stroke="currentColor"
    strokeWidth={name === "more" ? 3 : 2} strokeLinecap="round" strokeLinejoin="round" aria-hidden="true">
    <path d={paths[name]} /></svg>;

function Switch({ on, small, disabled, label, onClick }: {
  on: boolean; small?: boolean; disabled?: boolean; label: string; onClick?: () => void;
}) {
  return <button type="button" role="switch" aria-checked={on} aria-label={label} title={label}
    className={small ? "kk-switch is-small" : "kk-switch"} disabled={disabled} onClick={onClick} />;
}

/** One key per non-empty line, surrounding spaces removed. Order is kept: it is the try order. */
export function keysFromDraft(draft: string): string {
  return draft
    .split(/\r?\n/)
    .map(line => line.trim())
    .filter(line => line.length > 0)
    .join("\n");
}

/** Maps one key's state to the row tone shown in the panel. */
function toneFor(entry: KeyEntry): KeyView["tone"] {
  if (entry.enabled === false) return "disabled";
  if (entry.validation === "accepted") return "healthy";
  if (entry.validation === "rate_limited") return "paused";
  if (entry.validation === "rejected_by_provider" || entry.validation === "unreachable") return "issue";
  return "unknown";
}

export function KeysPanel({ client, fa }: { client: SettingsDomainClient; fa: boolean }) {
  const [open, setOpen] = useState(false);
  const [adding, setAdding] = useState<DialogMode | null>(null);
  const [several, setSeveral] = useState(false);
  const [menu, setMenu] = useState(false);
  const [draft, setDraft] = useState("");
  const [busy, setBusy] = useState(false);
  const [keys, setKeys] = useState<KeyView[]>([]);
  const [total, setTotal] = useState(0);
  const [time, setTime] = useState("");
  const [status, setStatus] = useState("");
  const [usage, setUsage] = useState<UsageSummary | null>(null);
  const [modelCatalog, setModelCatalog] = useState<ModelCatalogView>({ projects: [], key_projects: {}, capability_catalog: [] });
  const [projectLabels, setProjectLabels] = useState<Record<number, string>>({});

  const loadModelCatalog = useCallback(async () => {
    const reply = (await client.call("providers.list_models", {})) as ModelCatalogView;
    const normalized: ModelCatalogView = {
      projects: Array.isArray(reply.projects) ? reply.projects : [],
      key_projects: reply.key_projects ?? {},
      capability_catalog: Array.isArray(reply.capability_catalog) ? reply.capability_catalog : [],
      refresh: reply.refresh
    };
    setModelCatalog(normalized);
    setProjectLabels(current => {
      const next = { ...current };
      for (const [index, project] of Object.entries(normalized.key_projects)) {
        const parsed = Number(index);
        if (Number.isSafeInteger(parsed) && parsed > 0) next[parsed] = project;
      }
      return next;
    });
    return normalized;
  }, [client]);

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
  const failure = (error: unknown) => error instanceof Error ? error.message : "Request failed.";

  const toView = (entry: KeyEntry): KeyView => {
    const tone = toneFor(entry);
    const message = tone === "disabled" ? "" : providerValidationMessage(entry.validation, "Google / Gemini", entry.http_status, fa);
    return { ...entry, tone, message };
  };

  // Lists every stored key; the Core probes only the first eight enabled keys per refresh.
  const refresh = useCallback(async () => {
    setBusy(true);
    setStatus("");
    setTime(new Date().toLocaleTimeString("en-US", { hour: "numeric", minute: "2-digit" }));
    try {
      const reply = (await client.call("providers.list_google_keys", {})) as {
        keys?: KeyEntry[]; total?: number;
      };
      setKeys((reply.keys ?? []).map(toView));
      setTotal(Number(reply.total ?? 0));
      await loadModelCatalog();
    } catch (error) {
      setStatus(failure(error));
    } finally {
      setBusy(false);
    }
  }, [client, fa, loadModelCatalog]);

  useEffect(() => {
    void refresh();
  }, [refresh]);

  useEffect(() => {
    if (!menu) return;
    const close = () => setMenu(false);
    const esc = (event: KeyboardEvent) => { if (event.key === "Escape") close(); };
    window.addEventListener("click", close);
    window.addEventListener("keydown", esc);
    return () => { window.removeEventListener("click", close); window.removeEventListener("keydown", esc); };
  }, [menu]);

  const save = async () => {
    const value = keysFromDraft(draft);
    if (!value || !adding) return;
    setDraft("");
    setBusy(true);
    setStatus("");
    try {
      if (adding === "add") {
        // Appends to the keys already stored; the Core keeps existing keys and skips duplicates.
        await client.call("providers.add_google_keys", { value });
      } else {
        // Edit key: replaces every stored key with exactly what is in the box.
        await client.call("providers.replace_google_keys", { value });
      }
      setAdding(null);
      await refresh();
    } catch (error) {
      setStatus(failure(error));
    } finally {
      setBusy(false);
    }
  };

  const checkAll = async () => {
    setBusy(true);
    setStatus("");
    try {
      const discovered = (await client.call("providers.refresh_models", {})) as ModelCatalogView;
      const normalized: ModelCatalogView = {
        projects: Array.isArray(discovered.projects) ? discovered.projects : [],
        key_projects: discovered.key_projects ?? {},
        capability_catalog: Array.isArray(discovered.capability_catalog) ? discovered.capability_catalog : [],
        refresh: discovered.refresh
      };
      setModelCatalog(normalized);
      setProjectLabels(current => {
        const next = { ...current };
        for (const [index, project] of Object.entries(normalized.key_projects)) {
          const parsed = Number(index);
          if (Number.isSafeInteger(parsed) && parsed > 0) next[parsed] = project;
        }
        return next;
      });
      const keysReply = (await client.call("providers.list_google_keys", {})) as { keys?: KeyEntry[]; total?: number };
      setKeys((keysReply.keys ?? []).map(toView));
      setTotal(Number(keysReply.total ?? 0));
      setTime(new Date().toLocaleTimeString("en-US", { hour: "numeric", minute: "2-digit" }));
      const results = normalized.refresh ?? [];
      if (results.length === 0) {
        setStatus(fa ? "هیچ کلید فعال گوگلی برای کشف مدل پیدا نشد." : "No enabled Google keys were available for model discovery.");
      } else {
        const complete = results.filter(result => result.complete).length;
        const partial = results.filter(result => result.partial).length;
        const failed = results.length - complete - partial;
        setStatus(fa
          ? "کشف مدل: " + complete + " پروژه کامل، " + partial + " ناقص، " + failed + " ناموفق."
          : "Model discovery: " + complete + " complete, " + partial + " partial, " + failed + " failed project(s).");
      }
    } catch (error) {
      setStatus(failure(error));
    } finally {
      setBusy(false);
    }
  };

  const saveProjectLabel = async (index: number) => {
    const project = (projectLabels[index] ?? "default").trim();
    setBusy(true);
    setStatus("");
    try {
      const reply = (await client.call("providers.set_key_project", { index, project })) as ModelCatalogView;
      setModelCatalog({
        projects: Array.isArray(reply.projects) ? reply.projects : [],
        key_projects: reply.key_projects ?? {},
        capability_catalog: Array.isArray(reply.capability_catalog) ? reply.capability_catalog : [],
        refresh: reply.refresh
      });
      setProjectLabels(current => ({ ...current, [index]: project }));
      setStatus(fa ? "کلید #" + index + " به پروژه «" + project + "» متصل شد." : "Key #" + index + " assigned to project \"" + project + "\".");
    } catch (error) {
      setStatus(failure(error));
    } finally {
      setBusy(false);
    }
  };

  const updateModelPreference = async (project: string, model: string, patch: Record<string, unknown>) => {
    setBusy(true);
    setStatus("");
    try {
      const reply = (await client.call("providers.set_model_pref", { project, model, ...patch })) as ModelCatalogView;
      setModelCatalog({
        projects: Array.isArray(reply.projects) ? reply.projects : [],
        key_projects: reply.key_projects ?? {},
        capability_catalog: Array.isArray(reply.capability_catalog) ? reply.capability_catalog : [],
        refresh: reply.refresh
      });
    } catch (error) {
      setStatus(failure(error));
    } finally {
      setBusy(false);
    }
  };

  // Removes exactly one stored key by the position the Core listed it under.
  const removeKey = async (index: number) => {
    setBusy(true);
    setStatus("");
    try {
      await client.call("providers.remove_google_key", { index });
      await refresh();
    } catch (error) {
      setStatus(failure(error));
    } finally {
      setBusy(false);
    }
  };

  // Switches one key on or off. A switched-off key is kept but never tried.
  const toggleKey = async (index: number, enabled: boolean) => {
    setBusy(true);
    setStatus("");
    try {
      await client.call("providers.set_google_key_enabled", { index, enabled });
      await refresh();
    } catch (error) {
      setStatus(failure(error));
    } finally {
      setBusy(false);
    }
  };

  const healthyCount = keys.filter(k => k.tone === "healthy").length;
  const pausedCount = keys.filter(k => k.tone === "paused").length;
  const issueCount = keys.filter(k => k.tone === "issue").length;
  const groupTone = issueCount > 0 ? "issue" : pausedCount > 0 ? "paused" : healthyCount > 0 ? "healthy" : "unknown";
  const summary = total === 0 ? "no key"
    : issueCount > 0 ? `${issueCount} issue`
    : pausedCount > 0 ? `${pausedCount} paused`
    : `${healthyCount} healthy`;
  const enteredCount = keysFromDraft(draft) ? keysFromDraft(draft).split("\n").length : 0;
  const saveLabel = adding === "edit" ? "Save"
    : several ? (enteredCount > 1 ? `Add ${enteredCount} keys` : "Add keys")
    : "Add key";
  const addKeys = () => { setStatus(""); setDraft(""); setSeveral(false); setAdding("add"); };
  const editKeys = () => { setStatus(""); setDraft(""); setSeveral(false); setAdding("edit"); };
  const toggleSeveral = () => {
    // Going back to one key keeps only the first line typed so far.
    if (several) setDraft(draft.split(/\r?\n/)[0] ?? "");
    setSeveral(v => !v);
  };
  const openKeysPage = () => window.open(GOOGLE_KEYS_URL, "_blank", "noopener,noreferrer");

  const row = (key: string, sw: ReactNode, name: string, badge: ReactNode, state: ReactNode,
    expanded: boolean, onExpand: () => void, onMore: (event: ReactMouseEvent) => void, menuNode?: ReactNode) =>
    <div className="kk-row" key={key}>
      {sw}
      <span className="kk-name" onClick={onExpand}><h3>{name}</h3>{badge}<span className="kk-badge">{total}</span>{state}</span>
      <span className="kk-menu-wrap">
        <button type="button" className="kk-icon" aria-label={`${name} options`} aria-haspopup="menu"
          onClick={event => { event.stopPropagation(); onMore(event); }}><Icon name="more" /></button>
        {menuNode}
      </span>
      <button type="button" className="kk-icon kk-muted" aria-expanded={expanded} aria-label={`${name} details`}
        onClick={onExpand}><Icon name={expanded ? "down" : "right"} size={16} /></button>
    </div>;

  return <div className="kkeys" dir="ltr" lang="en">
    <div className="kk-page">
      <UsageChart usage={usage} fa={fa} />
      <FreeModels client={client} fa={fa} />
      <ModelCatalogPanel catalog={modelCatalog} fa={fa} busy={busy} onPreference={updateModelPreference} />
      <RoutingStrategy client={client} fa={fa} />
      <header className="kk-head">
        <div className="kk-title">
          <h1>Keys</h1>
          <p>Provider credentials.</p>
        </div>
        <div className="kk-actions">
          <button type="button" className="kk-btn" disabled={busy} onClick={() => void checkAll()}>
            {busy ? "Checking…" : "Check all"}
          </button>
          <button type="button" className="kk-btn is-primary" onClick={addKeys}><Icon name="plus" />Add key</button>
        </div>
      </header>

      <div>
        <section className="kk-group">
          <h2>MODELS</h2>
          {row("google", <Switch on disabled label="Built-in, always on" />, "Google AI Studio", null,
            <span className={`kk-state is-${groupTone}`}>{summary}</span>, open, () => setOpen(v => !v), () => setMenu(v => !v),
            menu && <div className="kk-menu" role="menu" onClick={event => event.stopPropagation()}>
              <button type="button" role="menuitem" onClick={() => { setMenu(false); addKeys(); }}>
                Add another API key<Icon name="key" size={14} /></button>
              <button type="button" role="menuitem" disabled={busy} onClick={() => { setMenu(false); void checkAll(); }}>
                Test models<Icon name="flask" size={14} /></button>
              <button type="button" role="menuitem" disabled title="Not available in Kira yet">
                Add Custom Model<Icon name="sparkles" size={14} /></button>
              <button type="button" role="menuitem" onClick={() => { setMenu(false); openKeysPage(); }}>
                Get API key<Icon name="external" size={14} /></button>
              <button type="button" role="menuitem" disabled title="Not available in Kira yet">
                Route via proxy<Icon name="check" size={14} /></button>
            </div>)}
          {open && keys.length === 0 && <div className="kk-card">
            <p className="kk-muted">No Google key is saved yet.</p>
          </div>}
          {open && keys.map(key => <div className="kk-card" key={key.index}>
            <div className="kk-key">
              <Switch small={true} disabled={busy} label={`Key ${key.index} on or off`}
                on={key.enabled !== false} onClick={() => void toggleKey(key.index, key.enabled === false)} />
              <span className={`kk-dot is-${key.tone}`} />
              <code>{`#${key.index}`}</code>
              <button type="button" className="kk-edit" onClick={editKeys}>Edit key</button>
              {key.tone === "paused" ? <span className="kk-pill is-paused">Paused by free limits</span>
                : <span className="kk-muted">{key.tone === "disabled" ? "off" : key.tone === "issue" ? "invalid" : key.tone === "healthy" ? "healthy" : ""}</span>}
              <span className="kk-time">{time}</span>
              <div className="kk-tools">
                <button type="button" aria-label="Edit key" onClick={editKeys}><Icon name="pencil" size={12} /></button>
                <button type="button" aria-label="Open Google AI Studio" onClick={openKeysPage}><Icon name="link" size={12} /></button>
                <button type="button" data-tip="Check now" aria-label="Check now" disabled={busy} onClick={() => void refresh()}>
                  <Icon name="refresh" size={12} /></button>
                <button type="button" aria-label={`Remove key ${key.index}`} disabled={busy}
                  onClick={() => void removeKey(key.index)}><Icon name="trash" size={12} /></button>
              </div>
            </div>
            <div style={{ display: "flex", gap: 8, alignItems: "center", flexWrap: "wrap", padding: "4px 8px 8px" }}>
              <label htmlFor={"google-project-" + key.index} className="kk-muted">Project label</label>
              <input id={"google-project-" + key.index} value={projectLabels[key.index] ?? modelCatalog.key_projects[String(key.index)] ?? "default"}
                disabled={busy} maxLength={40} autoComplete="off" spellCheck={false}
                onChange={event => setProjectLabels(current => ({ ...current, [key.index]: event.target.value }))}
                style={{ width: 150, minWidth: 110 }} />
              <button type="button" className="kk-link" disabled={busy}
                onClick={() => void saveProjectLabel(key.index)}>Save project</button>
              <small className="kk-muted">{fa
                ? "شناسه پروژه از ListModels قابل کشف نیست؛ کلیدهای هم‌نام یک سهمیه مشترک دارند."
                : "ListModels cannot reveal project identity; keys sharing a label share one quota pool."}</small>
            </div>
            {(key.tone === "issue" || key.tone === "paused") && <p className="kk-error" role="alert">
              <Icon name="alert" />{key.message}</p>}
          </div>)}
          {open && total > keys.length && <p className="kk-muted">Showing the first {keys.length} of {total} keys.</p>}
        </section>
        {status && <p className="kk-error" role="status"><Icon name="alert" />{status}</p>}
      </div>
    </div>

    {adding && <div className="kk-overlay">
      <div className="kk-dialog" role="dialog" aria-modal="true"
        aria-label={adding === "add" ? "Add keys" : "Edit keys"}>
        <div className="kk-dialog-head">
          <h3>{adding === "add" ? "Add Google AI Studio key" : "Edit Google AI Studio keys"}</h3>
          {adding === "add" && <button type="button" className="kk-link" onClick={toggleSeveral}>
            {several ? "Paste one" : "Paste several"}</button>}
        </div>
        <p className="kk-muted">
          {adding === "add"
            ? several
              ? "One key per line. New keys are added to the keys already saved; keys you already have are ignored."
              : "The key is added to the keys already saved."
            : "One key per line. This replaces every key already saved."}
        </p>
        {several || adding === "edit"
          ? <textarea rows={4} data-secret="true" value={draft} autoFocus aria-label="Google API keys" autoComplete="off" spellCheck={false}
              placeholder={"Paste API keys, one per line…"}
              onChange={(event: ChangeEvent<HTMLTextAreaElement>) => setDraft(event.target.value)} />
          : <input type="text" data-secret="true" value={draft} autoFocus aria-label="Google API key" autoComplete="off" spellCheck={false}
              placeholder="Paste API key…"
              onChange={(event: ChangeEvent<HTMLInputElement>) => setDraft(event.target.value)} />}
        <div>
          <button type="button" className="kk-btn" onClick={() => { setDraft(""); setAdding(null); }}>Cancel</button>
          <button type="button" className="kk-btn is-primary" disabled={busy || !keysFromDraft(draft)}
            onClick={() => void save()}>{saveLabel}</button>
        </div>
      </div>
    </div>}
  </div>;
}
