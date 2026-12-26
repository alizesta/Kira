import { useCallback, useEffect, useState } from "react";
import type { SettingsDomainClient } from "./domain-client";

type CatalogEntry = { id: string; label: string; kind: string; rpm: number | null; tpm: number | null; rpd: number | null };
type ModelError = { at: number; kind: string; message: string };
type UsageRow = { model: string; requests_day: number; rpd: number | null; last_error?: ModelError | null };
type Reply = { catalog?: CatalogEntry[]; models?: UsageRow[] };

const RATE_LIMIT_URL = "https://aistudio.google.com/rate-limit";
const fmt = (n: number) => n >= 1_000_000 ? `${(n / 1_000_000).toFixed(1)}M` : n >= 1_000 ? `${(n / 1_000).toFixed(0)}K` : String(n);

/** One short plain-language hint for the failure kinds the Gemini driver reports. */
function hint(kind: string, fa: boolean): string {
  switch (kind) {
    case "quota":
      return fa ? "سهمیه‌ی رایگان تمام شده؛ سهمیه‌ی روزانه نیمه‌شب به وقت Pacific ریست می‌شود." : "Free quota used up; the daily quota resets at midnight Pacific time.";
    case "blocked":
      return fa ? "گوگل پاسخ را به دلایل ایمنی متوقف کرد." : "Google stopped the answer for a safety or policy reason.";
    case "response_truncated":
      return fa ? "پاسخ به سقف توکن خروجی رسید و ناقص ماند." : "The answer hit the output token limit and was cut short.";
    case "stream_incomplete":
    case "response_incomplete":
      return fa ? "اتصال پیش از پایان پاسخ قطع شد." : "The connection ended before the answer was finished.";
    case "timeout":
      return fa ? "گوگل به موقع جواب نداد." : "Google did not answer in time.";
    default:
      return "";
  }
}

export function FreeModels({ client, fa }: { client: SettingsDomainClient; fa: boolean }) {
  const [catalog, setCatalog] = useState<CatalogEntry[]>([]);
  const [usage, setUsage] = useState<UsageRow[]>([]);
  const [loaded, setLoaded] = useState(false);

  const load = useCallback(async () => {
    try {
      const reply = (await client.call("usage.summary", {})) as Reply;
      setCatalog(reply.catalog ?? []);
      setUsage(reply.models ?? []);
    } catch {
      // The usage chart above shows its own empty state; keep the last good table.
    } finally {
      setLoaded(true);
    }
  }, [client]);

  useEffect(() => {
    void load();
    const timer = window.setInterval(() => void load(), 20000);
    return () => window.clearInterval(timer);
  }, [load]);

  const byModel = new Map(usage.map(row => [row.model, row]));
  const known = new Set(catalog.map(entry => entry.id));
  // A model AOne actually called that is not in the catalog still gets a row.
  const extra: CatalogEntry[] = usage
    .filter(row => !known.has(row.model))
    .map(row => ({ id: row.model, label: row.model, kind: "text", rpm: null, tpm: null, rpd: row.rpd }));
  const rows = [...catalog, ...extra];
  const none = fa ? "نامشخص" : "—";
  const cell = { padding: "6px 8px", whiteSpace: "nowrap" as const };
  const head = { ...cell, textAlign: "left" as const, opacity: 0.7, fontWeight: 500 };

  return <section className="kk-usage" aria-label={fa ? "مدل‌های رایگان گوگل" : "Free Google models"}>
    <header className="kk-usage-head">
      <h2>{fa ? "مدل‌های رایگان گوگل" : "Free Google models"}</h2>
      <span className="kk-usage-stats">
        <button type="button" className="kk-link" onClick={() => window.open(RATE_LIMIT_URL, "_blank", "noopener,noreferrer")}>
          {fa ? "سقف دقیق پروژه‌ی من در AI Studio" : "My exact limits in AI Studio"}
        </button>
      </span>
    </header>
    <div style={{ overflowX: "auto" }}>
      <table style={{ width: "100%", borderCollapse: "collapse", fontSize: 13 }}>
        <thead>
          <tr>
            <th style={head}>{fa ? "مدل" : "Model"}</th>
            <th style={head}>RPM</th>
            <th style={head}>TPM</th>
            <th style={head}>RPD</th>
            <th style={head}>{fa ? "امروز" : "Today"}</th>
            <th style={head}>{fa ? "وضعیت" : "Status"}</th>
          </tr>
        </thead>
        <tbody>
          {rows.map(entry => {
            const row = byModel.get(entry.id);
            const error = row?.last_error ?? null;
            const tone = error ? "issue" : row && row.requests_day > 0 ? "healthy" : "unknown";
            const help = error ? hint(error.kind, fa) : "";
            return <tr key={entry.id} style={{ borderTop: "1px solid oklch(1 0 0 / 8%)", verticalAlign: "top" }}>
              <td style={cell}>
                <div>{entry.label}</div>
                <code className="kk-muted">{entry.id}</code>
              </td>
              <td style={cell}>{entry.rpm === null ? none : entry.rpm}</td>
              <td style={cell}>{entry.tpm === null ? none : fmt(entry.tpm)}</td>
              <td style={cell}>{entry.rpd === null ? none : entry.rpd}</td>
              <td style={cell}>{row ? `${row.requests_day}${entry.rpd === null ? "" : ` / ${entry.rpd}`}` : "0"}</td>
              <td style={{ ...cell, whiteSpace: "normal", minWidth: 220 }}>
                <span className={`kk-state is-${tone}`}>
                  {error ? (fa ? "خطا" : "error") : tone === "healthy" ? (fa ? "سالم" : "working") : (fa ? "هنوز استفاده نشده" : "not used yet")}
                </span>
                {error && <p className="kk-error" role="status" style={{ margin: "4px 0 0" }}>
                  <b>{error.kind}</b>: {error.message}
                  {help && <><br />{help}</>}
                  <br /><span className="kk-muted">{new Date(error.at * 1000).toLocaleString()}</span>
                </p>}
              </td>
            </tr>;
          })}
        </tbody>
      </table>
    </div>
    {loaded && rows.length === 0 && <p className="kk-muted">{fa ? "فهرستی در دسترس نیست." : "No model list available."}</p>}
    <p className="kk-usage-note">
      {fa
        ? "گوگل سقف RPM/TPM/RPD را برای هر پروژه جدا تعیین می‌کند و فقط در AI Studio نشان می‌دهد؛ جای خالی یعنی منبع معتبری برای آن عدد نیست. خطای هر مدل با اولین درخواست موفق بعدی پاک می‌شود."
        : "Google sets RPM/TPM/RPD per project and only shows them in AI Studio; a blank means no reliable source for that number. A model's error clears on its next successful request."}
    </p>
  </section>;
}
