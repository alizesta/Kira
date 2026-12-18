// Layout follows the Keys page of FreeLLMAPI (MIT, (c) 2026 Tashfeen Ahmed).
import { useCallback, useEffect, useState, type ChangeEvent, type ReactNode } from "react";
import "@fontsource-variable/geist";
import type { SettingsDomainClient } from "./domain-client";
import { connectionTestSucceeded, providerValidationMessage } from "./connection-test.js";
import { normalizeSettingsSnapshot } from "./settings-snapshot.js";
import "./keys.css";

type Filter = "all" | "healthy" | "issues" | "disabled";
type Check = { ok: boolean; validation: string; availability: string; message: string; time: string };
const SEARCH = [["web_search", "Web search"], ["image_search", "Image search"]] as const;

const paths = {
  download: "M21 15v4a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2v-4M7 10l5 5 5-5M12 15V3",
  plus: "M5 12h14M12 5v14",
  search: "M11 19a8 8 0 1 0 0-16 8 8 0 0 0 0 16ZM21 21l-4.3-4.3",
  more: "M12 12h.01M19 12h.01M5 12h.01",
  down: "m6 9 6 6 6-6",
  right: "m9 18 6-6-6-6",
  clock: "M12 22a10 10 0 1 0 0-20 10 10 0 0 0 0 20ZM12 6v6l4 2",
  alert: "M12 22a10 10 0 1 0 0-20 10 10 0 0 0 0 20ZM12 8v4M12 16h.01",
  pencil: "M17 3a2.8 2.8 0 0 1 4 4L7.5 20.5 2 22l1.5-5.5Z"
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

export function KeysPanel({ client, fa }: { client: SettingsDomainClient; fa: boolean }) {
  const [open, setOpen] = useState(false);
  const [adding, setAdding] = useState(false);
  const [draft, setDraft] = useState("");
  const [query, setQuery] = useState("");
  const [filter, setFilter] = useState<Filter>("all");
  const [busy, setBusy] = useState(false);
  const [check, setCheck] = useState<Check | null>(null);
  const [flags, setFlags] = useState<Record<string, boolean>>({});
  const [status, setStatus] = useState("");
  const failure = (error: unknown) => error instanceof Error ? error.message : "Request failed.";

  const test = useCallback(async () => {
    setBusy(true);
    const time = new Date().toLocaleTimeString("en-US", { hour: "numeric", minute: "2-digit" });
    try {
      const reply = (await client.call("providers.test_connection", { provider_id: "google" })) as Record<string, unknown>;
      const validation = String(reply.validation ?? "unknown");
      const http = Number.isInteger(reply.http_status) ? reply.http_status as number : undefined;
      const ok = connectionTestSucceeded(reply);
      setCheck({
        ok, validation, time, availability: String(reply.availability ?? "unknown"),
        message: providerValidationMessage(validation, "Google / Gemini", http, fa)
      });
      if (!ok) setOpen(true);
    } catch (error) {
      setCheck({ ok: false, validation: "unknown", availability: "unknown", message: failure(error), time });
    } finally {
      setBusy(false);
    }
  }, [client, fa]);

  useEffect(() => {
    void test();
    void client.call("settings.get", { keys: SEARCH.map(([key]) => key) })
      .then(reply => {
        const { values } = normalizeSettingsSnapshot(reply);
        setFlags({ web_search: Boolean(values.web_search), image_search: Boolean(values.image_search) });
      })
      .catch(error => setStatus(failure(error)));
  }, [client, test]);

  const toggle = async (key: string) => {
    const value = !flags[key];
    try {
      await client.call("settings.set", { key, value });
      setFlags(current => ({ ...current, [key]: value }));
    } catch (error) {
      setStatus(failure(error));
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
      if (reply.success === false) throw new Error("Core rejected the key.");
      setAdding(false);
      await test();
    } catch (error) {
      setStatus(failure(error));
    } finally {
      setBusy(false);
    }
  };

  const paused = check?.validation === "rate_limited";
  const issue = Boolean(check && !check.ok && !paused);
  const healthy = Boolean(check?.ok) && !paused;
  const tone = paused ? "paused" : issue ? "issue" : healthy ? "healthy" : "unknown";
  const summary = paused ? "1 paused" : issue ? "1 issue" : healthy ? "1 healthy" : "checking";
  const hasKey = check?.availability !== "not_configured";
  const needle = query.trim().toLowerCase();
  const match = (name: string) => !needle || name.toLowerCase().includes(needle);
  const searchRows = SEARCH.filter(([key, name]) => match(name) && (
    filter === "all" || (filter === "healthy" && flags[key]) || (filter === "disabled" && !flags[key])));
  const googleVisible = match("Google AI Studio Gemini") &&
    (filter === "all" || (filter === "healthy" && healthy) || (filter === "issues" && issue));
  const replace = () => { setStatus(""); setAdding(true); };

  const row = (key: string, sw: ReactNode, name: string, badge: ReactNode, state: ReactNode,
    expanded: boolean, onExpand: () => void, onMore: () => void) =>
    <div className="kk-row" key={key}>
      {sw}
      <span className="kk-name" onClick={onExpand}><h3>{name}</h3>{badge}<span className="kk-badge">1</span>{state}</span>
      <button type="button" className="kk-icon" aria-label={`${name} options`} onClick={onMore}><Icon name="more" /></button>
      <button type="button" className="kk-icon kk-muted" aria-expanded={expanded} aria-label={`${name} details`}
        onClick={onExpand}><Icon name={expanded ? "down" : "right"} size={16} /></button>
    </div>;

  return <div className="kkeys" dir="ltr" lang="en">
    <div className="kk-page">
      <header className="kk-head">
        <div className="kk-title">
          <h1>Keys</h1>
          <p>Provider credentials and the unified API key your apps connect with.</p>
        </div>
        <div className="kk-actions">
          <button type="button" className="kk-btn" disabled={busy} onClick={() => void test()}>
            {busy ? "Checking…" : "Check all"}
          </button>
          <button type="button" className="kk-btn" aria-disabled="true" title="Not available yet">
            <Icon name="download" />Export
          </button>
          <button type="button" className="kk-btn is-primary" onClick={replace}><Icon name="plus" />Add key</button>
          <div className="kk-segments">
            {["Providers", "Quota signals", "Unified API key", "Anthropic", "Agents"].map((name, i) =>
              <button type="button" key={name} aria-selected={i === 0} aria-disabled={i !== 0}
                title={i ? "Not available yet" : undefined}>{name}</button>)}
          </div>
        </div>
      </header>

      {paused && <section className="kk-banner" role="status">
        <span><Icon name="clock" size={16} /></span>
        <p>1 key is paused by free limits.</p>
        <button type="button" className="kk-btn is-primary" aria-disabled="true" title="Not available yet">
          <Icon name="plus" />Add more providers
        </button>
      </section>}

      <p className="kk-configured">1 of 1 providers configured <Icon name="right" /></p>

      <div>
        <div className="kk-bar">
          <label className="kk-search">
            <Icon name="search" />
            <input value={query} placeholder="Filter providers or keys" aria-label="Filter providers or keys"
              onChange={(event: ChangeEvent<HTMLInputElement>) => setQuery(event.target.value)} />
          </label>
          <div className="kk-segments">
            {(["all", "healthy", "issues", "disabled"] as Filter[]).map(value =>
              <button type="button" key={value} aria-selected={filter === value} onClick={() => setFilter(value)}>
                {value[0].toUpperCase() + value.slice(1)}
              </button>)}
          </div>
          <span className="kk-total">{searchRows.length + Number(googleVisible)} providers · {hasKey ? "1 key" : "0 keys"}</span>
        </div>

        {searchRows.length > 0 && <section className="kk-group">
          <h2>SEARCH</h2>
          <p className="kk-hint">Kira web search switches. Used for search, never for chat.</p>
          {searchRows.map(([key, name]) => row(key,
            <Switch on={Boolean(flags[key])} label={name} onClick={() => void toggle(key)} />, name,
            <span className="kk-badge is-search">Search</span>,
            <span className={`kk-state is-${flags[key] ? "healthy" : "unknown"}`}>{flags[key] ? "1 healthy" : "off"}</span>,
            false, () => void toggle(key), () => void toggle(key)))}
        </section>}

        {googleVisible && <section className="kk-group">
          <h2>MODELS</h2>
          {row("google", <Switch on disabled label="Built-in, always on" />, "Google AI Studio", null,
            <span className={`kk-state is-${tone}`}>{summary}</span>, open, () => setOpen(v => !v), replace)}
          {open && <div className="kk-card">
            <div className="kk-key">
              <Switch on small disabled label="Built-in, always on" />
              <span className={`kk-dot is-${tone}`} />
              <code>{hasKey ? "••••••••" : "no key"}</code>
              <span className="kk-muted">Google / Gemini</span>
              <span className="kk-muted">{issue ? "invalid" : paused ? "paused" : healthy ? "healthy" : ""}</span>
              <span className="kk-time">{check?.time}</span>
              <button type="button" className="kk-icon kk-hover" aria-label="Replace key" onClick={replace}>
                <Icon name="pencil" size={12} />
              </button>
            </div>
            {issue && check && <p className="kk-error"><Icon name="alert" />{check.message}</p>}
          </div>}
        </section>}
        {status && <p className="kk-error" role="status"><Icon name="alert" />{status}</p>}
      </div>
    </div>

    {adding && <div className="kk-overlay">
      <div className="kk-dialog" role="dialog" aria-modal="true" aria-label="Add key">
        <h3>Add Google AI Studio key</h3>
        <input type="password" autoComplete="new-password" value={draft} autoFocus aria-label="Google API key"
          placeholder="API key" onChange={(event: ChangeEvent<HTMLInputElement>) => setDraft(event.target.value)} />
        <div>
          <button type="button" className="kk-btn" onClick={() => { setDraft(""); setAdding(false); }}>Cancel</button>
          <button type="button" className="kk-btn is-primary" disabled={busy || !draft.trim()}
            onClick={() => void save()}>Save</button>
        </div>
      </div>
    </div>}
  </div>;
}
