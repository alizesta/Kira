import { useState, type ChangeEvent } from "react";
import type { SettingsDomainClient } from "./domain-client";
import { connectionTestSucceeded, providerValidationMessage } from "./connection-test.js";
import "./keys.css";

type Filter = "all" | "healthy" | "issues" | "disabled";
type Check = { ok: boolean; validation: string; availability: string; message: string; time: string };

export function KeysPanel({ client, fa }: { client: SettingsDomainClient; fa: boolean }) {
  const [open, setOpen] = useState(true);
  const [adding, setAdding] = useState(false);
  const [draft, setDraft] = useState("");
  const [query, setQuery] = useState("");
  const [filter, setFilter] = useState<Filter>("all");
  const [busy, setBusy] = useState(false);
  const [check, setCheck] = useState<Check | null>(null);
  const [status, setStatus] = useState("");
  const say = (faText: string, enText: string) => (fa ? faText : enText);
  const failure = (error: unknown) => error instanceof Error ? error.message : say("درخواست ناموفق بود.", "Request failed.");

  const test = async () => {
    setBusy(true);
    const time = new Date().toLocaleTimeString(fa ? "fa-IR" : "en-US", { hour: "2-digit", minute: "2-digit" });
    try {
      const reply = (await client.call("providers.test_connection", { provider_id: "google" })) as Record<string, unknown>;
      const validation = String(reply.validation ?? "unknown");
      const http = Number.isInteger(reply.http_status) ? reply.http_status as number : undefined;
      setCheck({
        ok: connectionTestSucceeded(reply), validation, time,
        availability: String(reply.availability ?? "unknown"),
        message: providerValidationMessage(validation, "Google / Gemini", http, fa)
      });
    } catch (error) {
      setCheck({ ok: false, validation: "unknown", availability: "unknown", message: failure(error), time });
    } finally {
      setBusy(false);
    }
  };

  const save = async () => {
    const value = draft.trim();
    if (!value) return;
    setDraft("");
    setBusy(true);
    setStatus("");
    try {
      const reply = (await client.call("settings.set_secret", {
        secret_key: "provider_api_key", provider_id: "google", value
      })) as Record<string, unknown>;
      if (reply.success === false) throw new Error(say("هسته کلید را نپذیرفت.", "Core rejected the key."));
      setAdding(false);
      setStatus(say("کلید ذخیره شد.", "Key saved."));
      await test();
    } catch (error) {
      setStatus(failure(error));
    } finally {
      setBusy(false);
    }
  };

  const paused = check?.validation === "rate_limited";
  const issue = Boolean(check && !check.ok && !paused);
  const tone = paused ? "is-paused" : issue ? "is-issue" : check ? "is-healthy" : "";
  const summary = paused ? say("۱ متوقف", "1 paused") : issue ? say("۱ مشکل", "1 issue")
    : check ? say("۱ سالم", "1 healthy") : say("بررسی‌نشده", "not checked");
  const needle = query.trim().toLocaleLowerCase();
  const visible = (!needle || "google ai studio gemini گوگل".includes(needle)) &&
    (filter === "all" || (filter === "healthy" && Boolean(check?.ok) && !paused) || (filter === "issues" && issue));
  const filters: [Filter, string][] = [
    ["all", say("همه", "All")], ["healthy", say("سالم", "Healthy")],
    ["issues", say("مشکل‌دار", "Issues")], ["disabled", say("غیرفعال", "Disabled")]
  ];

  return <div className="kkeys">
    <header className="kkeys-head">
      <div>
        <h2>{say("کلیدها", "Keys")}</h2>
        <p>{say("اعتبارنامهٔ ارائه‌دهنده‌هایی که کیرا به آن‌ها وصل می‌شود.", "Provider credentials Kira connects with.")}</p>
      </div>
      <div className="kkeys-actions">
        <button type="button" disabled={busy} onClick={() => void test()}>
          {busy ? say("در حال بررسی…", "Checking…") : say("بررسی همه", "Check all")}
        </button>
        <button type="button" className="is-primary" onClick={() => { setOpen(true); setAdding(v => !v); }}>
          {say("+ افزودن کلید", "+ Add key")}
        </button>
      </div>
    </header>

    {paused && <div className="kkeys-banner" role="status">
      {say("کلید Google به خاطر محدودیت رایگان متوقف شده است.", "The Google key is paused by free limits.")}
    </div>}

    <div className="kkeys-meta">{say("۱ ارائه‌دهنده تنظیم‌پذیر", "1 provider available")}</div>

    <div className="kkeys-bar">
      <input type="search" value={query} placeholder={say("فیلتر ارائه‌دهنده یا کلید", "Filter providers or keys")}
        aria-label={say("فیلتر ارائه‌دهنده یا کلید", "Filter providers or keys")}
        onChange={(event: ChangeEvent<HTMLInputElement>) => setQuery(event.target.value)} />
      <div className="kkeys-tabs" role="group">
        {filters.map(([value, label]) => <button type="button" key={value} aria-pressed={filter === value}
          onClick={() => setFilter(value)}>{label}</button>)}
      </div>
    </div>

    <h3 className="kkeys-section">{say("مدل‌ها", "MODELS")}</h3>
    {!visible ? <p className="kkeys-meta">{say("موردی پیدا نشد.", "No providers match.")}</p> : <>
      <div className="kkeys-row">
        <span className="kkeys-switch" role="img" title={say("داخلی و همیشه روشن", "Built-in, always on")}
          aria-label={say("همیشه روشن", "Always on")} />
        <strong>Google AI Studio</strong>
        <span className="kkeys-badge">1</span>
        <span className={`kkeys-state ${tone}`}>{summary}</span>
        <button type="button" className="kkeys-icon kkeys-end" aria-label={say("تعویض کلید", "Replace key")}
          onClick={() => { setOpen(true); setAdding(true); }}>⋯</button>
        <button type="button" className="kkeys-icon" aria-expanded={open} aria-label={say("جزئیات", "Details")}
          onClick={() => setOpen(v => !v)}>{open ? "⌄" : fa ? "‹" : "›"}</button>
      </div>
      {open && <div className="kkeys-card">
        <div className="kkeys-row">
          <span className={`kkeys-state ${tone}`} />
          <code dir="ltr">{check?.availability === "not_configured" ? "—" : "••••••••"}</code>
          <span className="kkeys-meta">Google / Gemini</span>
          <span className="kkeys-meta kkeys-end">{check?.time ?? ""}</span>
          <button type="button" disabled={busy} onClick={() => void test()}>{say("تست", "Test")}</button>
        </div>
        {check && <p className={`kkeys-message ${tone}`}>{check.message}</p>}
        {adding && <div className="kkeys-row">
          <input type="password" autoComplete="new-password" dir="ltr" value={draft}
            aria-label={say("کلید API گوگل", "Google API key")} placeholder="Google / Gemini API key"
            onChange={(event: ChangeEvent<HTMLInputElement>) => setDraft(event.target.value)} />
          <button type="button" className="is-primary" disabled={busy || !draft.trim()} onClick={() => void save()}>
            {say("ذخیره امن", "Save")}
          </button>
        </div>}
      </div>}
    </>}
    {status && <p className="kkeys-meta" role="status">{status}</p>}
  </div>;
}
