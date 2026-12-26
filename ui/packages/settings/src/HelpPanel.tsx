import { useCallback, useEffect, useState } from "react";
import { GlassButton, GlassField } from "@aone/glass";
import type { SettingsDomainClient } from "./domain-client";

type Dict = Record<string, unknown>;
const record = (value: unknown): Dict => value && typeof value === "object" ? value as Dict : {};
const message = (error: unknown) => error instanceof Error ? error.message : String(error);

const VERSION = "0.1.0";
/* Newest first. Add a line here when a change reaches the owner. */
const UPDATES: Array<{ date: string; fa: string[]; en: string[] }> = [
  {
    date: "2026-12-22",
    fa: ["ظاهر تازه‌ی تنظیمات با تم بنفش و فونت وزیرمتن", "خلوت‌شدن تب‌ها و مرتب‌شدن بخش کلیدها",
      "صفحه‌ی جدید لاگ خطاها و به‌روزرسانی‌ها", "حذف بخش خبرها"],
    en: ["New violet settings look with the Vazirmatn font", "Leaner tabs and a reordered Keys tab",
      "New error log and updates page", "News section removed"]
  }
];

const LEVELS = [
  { value: "all", fa: "همه", en: "All" },
  { value: "error", fa: "خطا", en: "Errors" },
  { value: "warning", fa: "هشدار", en: "Warnings" }
];

interface Row { time: string; level: string; text: string }

function toRows(snapshot: Dict): Row[] {
  const source = Array.isArray(snapshot.entries) ? snapshot.entries
    : Array.isArray(snapshot.lines) ? snapshot.lines : [];
  return source.map(entry => {
    if (typeof entry === "string") {
      const level = /\b(fatal|critical|error|warning|warn|info|debug)\b/i.exec(entry)?.[1] || "";
      return { time: "", level: level.toLowerCase(), text: entry };
    }
    const row = record(entry);
    return {
      time: row.ts_ms ? new Date(Number(row.ts_ms)).toLocaleString() : String(row.timestamp ?? ""),
      level: String(row.level ?? "").toLowerCase(),
      text: String(row.message || row.text || row.event || JSON.stringify(entry))
    };
  }).reverse();
}

export function HelpPanel({ client, fa }: { client: SettingsDomainClient; fa: boolean }) {
  const [view, setView] = useState<"log" | "updates">("log");
  const [level, setLevel] = useState("all");
  const [query, setQuery] = useState("");
  const [rows, setRows] = useState<Row[]>([]);
  const [details, setDetails] = useState<Dict | null>(null);
  const [busy, setBusy] = useState(false);
  const [status, setStatus] = useState("");

  const run = async (action: () => Promise<void>) => {
    setBusy(true);
    setStatus("");
    try { await action(); } catch (error) { setStatus(message(error)); } finally { setBusy(false); }
  };

  const load = useCallback(async (nextLevel: string, nextQuery: string) => {
    const snapshot = record(await client.call("console.snapshot", { limit: 500, query: nextQuery, level: nextLevel }));
    setRows(toRows(snapshot));
  }, [client]);

  useEffect(() => { void load("all", "").catch(error => setStatus(message(error))); }, [load]);

  const clear = () => run(async () => {
    const result = record(await client.call("console.clear"));
    if (result.cleared !== true) throw new Error(fa ? "پاک‌سازی تأیید نشد." : "Clearing was not confirmed.");
    setRows([]);
  });

  const loadDetails = () => run(async () => {
    const [diagnostics, telemetry, mcp] = await Promise.all([
      client.call("diagnostics.snapshot"), client.call("telemetry.status"), client.call("mcp.list")
    ]);
    setDetails({ diagnostics: record(diagnostics).snapshot ?? diagnostics, telemetry, mcp });
  });

  const exportReport = () => run(async () => {
    const tauri = (window as unknown as { __TAURI__?: { dialog?: { save?: (o: Dict) => Promise<string | null> }; fs?: { writeTextFile?: (p: string, c: string) => Promise<void> } } }).__TAURI__;
    const save = tauri?.dialog?.save;
    const write = tauri?.fs?.writeTextFile;
    if (!save || !write) throw new Error(fa ? "خروجی فایل در این میزبان در دسترس نیست." : "File export is unavailable in this Host.");
    const [diagnostics, telemetry] = await Promise.all([client.call("diagnostics.snapshot"), client.call("telemetry.status")]);
    const path = await save({ defaultPath: "aone-diagnostics.json", filters: [{ name: "JSON", extensions: ["json"] }] });
    if (!path) return;
    await write(path, JSON.stringify({
      format: "aone-redacted-diagnostics-v1",
      exported_at: new Date().toISOString(),
      diagnostics: record(diagnostics).snapshot ?? diagnostics,
      telemetry
    }, null, 2));
    setStatus(fa ? "گزارش ذخیره شد." : "Report saved.");
  });

  return <div className="aone-help">
    <div className="aone-help__switch" role="tablist">
      {([["log", fa ? "لاگ خطاها" : "Error log"], ["updates", fa ? "به‌روزرسانی‌ها" : "Updates"]] as const).map(([id, label]) =>
        <button key={id} type="button" role="tab" aria-selected={view === id} onClick={() => setView(id)}>{label}</button>)}
    </div>

    {view === "log" ? <>
      <form className="aone-help__bar" onSubmit={event => { event.preventDefault(); void run(() => load(level, query)); }}>
        <div className="aone-help__levels">
          {LEVELS.map(item => <button key={item.value} type="button" aria-pressed={level === item.value}
            onClick={() => { setLevel(item.value); void run(() => load(item.value, query)); }}>{fa ? item.fa : item.en}</button>)}
        </div>
        <GlassField value={query} dir="auto" placeholder={fa ? "جست‌وجو…" : "Search…"} onChange={event => setQuery(event.target.value)} />
        <GlassButton type="submit" disabled={busy}>{fa ? "بازخوانی" : "Refresh"}</GlassButton>
        <GlassButton type="button" disabled={busy || rows.length === 0} onClick={() => void clear()}>{fa ? "پاک‌کردن" : "Clear"}</GlassButton>
      </form>
      {rows.length === 0
        ? <p className="aone-help__empty">{fa ? "موردی برای نمایش نیست." : "Nothing to show."}</p>
        : <ul className="aone-help__log">
          {rows.map((row, index) => <li key={index} data-level={row.level}>
            <span className="aone-help__dot" />
            <code dir="auto">{row.text}</code>
            {row.time && <time dir="ltr">{row.time}</time>}
          </li>)}
        </ul>}
      <details className="aone-help__details" onToggle={event => { if (event.currentTarget.open && !details) void loadDetails(); }}>
        <summary>{fa ? "جزئیات فنی" : "Technical details"}</summary>
        {details && <pre dir="ltr">{JSON.stringify(details, null, 2)}</pre>}
        <div className="aone-help__levels">
          <GlassButton type="button" disabled={busy} onClick={() => void exportReport()}>{fa ? "خروجی گزارش" : "Export report"}</GlassButton>
          <GlassButton type="button" disabled={busy} onClick={() => void run(async () => { await client.call("telemetry.flush"); await loadDetails(); })}>
            {fa ? "تخلیه صف تله‌متری" : "Flush telemetry"}
          </GlassButton>
        </div>
      </details>
    </> : <>
      <p className="aone-help__version">{fa ? "نسخه‌ی ای‌وان" : "AOne version"} <bdi>{VERSION}</bdi></p>
      {UPDATES.map(update => <section key={update.date} className="aone-help__update">
        <h3><bdi>{update.date}</bdi></h3>
        <ul>{(fa ? update.fa : update.en).map(line => <li key={line}>{line}</li>)}</ul>
      </section>)}
    </>}
    {status && <p className="aone-domain-status" role="status">{status}</p>}
  </div>;
}
