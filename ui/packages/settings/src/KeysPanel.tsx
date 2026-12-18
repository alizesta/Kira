// Layout follows the Keys page of FreeLLMAPI (MIT, (c) 2026 Tashfeen Ahmed).
import { useCallback, useEffect, useState, type ChangeEvent, type MouseEvent as ReactMouseEvent, type ReactNode } from "react";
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
  pencil: "M17 3a2.8 2.8 0 0 1 4 4L7.5 20.5 2 22l1.5-5.5Z",
  key: "m21 2-9.6 9.6M15.5 7.5l3 3L22 7l-3-3M7.5 14a4.5 4.5 0 1 0 0 9 4.5 4.5 0 0 0 0-9Z",
  flask: "M10 2v7.5a2 2 0 0 1-.2.9L4.7 20.5a1 1 0 0 0 .9 1.5h12.8a1 1 0 0 0 .9-1.5L14.2 10.4a2 2 0 0 1-.2-.9V2M8.5 2h7M7 16h10",
  sparkles: "M9.9 15.5A2 2 0 0 0 8.5 14.1l-6.1-1.6a.5.5 0 0 1 0-1l6.1-1.6A2 2 0 0 0 9.9 8.5l1.6-6.1a.5.5 0 0 1 1 0l1.6 6.1a2 2 0 0 0 1.4 1.4l6.1 1.6a.5.5 0 0 1 0 1l-6.1 1.6a2 2 0 0 0-1.4 1.4l-1.6 6.1a.5.5 0 0 1-1 0Z",
  external: "M15 3h6v6M10 14 21 3M18 13v6a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2V8a2 2 0 0 1 2-2h6",
  layers: "m12 2 10 5-10 5L2 7l10-5ZM2 17l10 5 10-5M2 12l10 5 10-5",
  copy: "M9 9h11a1 1 0 0 1 1 1v10a1 1 0 0 1-1 1H10a1 1 0 0 1-1-1V9ZM5 15H4a1 1 0 0 1-1-1V4a1 1 0 0 1 1-1h10a1 1 0 0 1 1 1v1",
  link: "M10 13a5 5 0 0 0 7.5.5l3-3a5 5 0 0 0-7-7l-1.7 1.7M14 11a5 5 0 0 0-7.5-.5l-3 3a5 5 0 0 0 7 7l1.7-1.7",
  filter: "M3 6h18M7 12h10M10 18h4",
  refresh: "M3 12a9 9 0 0 1 9-9 9.8 9.8 0 0 1 6.7 2.7L21 8M21 3v5h-5M21 12a9 9 0 0 1-9 9 9.8 9.8 0 0 1-6.7-2.7L3 16M8 16H3v5",
  trash: "M3 6h18M19 6v14a2 2 0 0 1-2 2H7a2 2 0 0 1-2-2V6M8 6V4a2 2 0 0 1 2-2h4a2 2 0 0 1 2 2v2"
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
  const [menu, setMenu] = useState(false);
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

  useEffect(() => {
    if (!menu) return;
    const close = () => setMenu(false);
    const esc = (event: KeyboardEvent) => { if (event.key === "Escape") close(); };
    window.addEventListener("click", close);
    window.addEventListener("keydown", esc);
    return () => { window.removeEventListener("click", close); window.removeEventListener("keydown", esc); };
  }, [menu]);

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
    expanded: boolean, onExpand: () => void, onMore: (event: ReactMouseEvent) => void, menuNode?: ReactNode) =>
    <div className="kk-row" key={key}>
      {sw}
      <span className="kk-name" onClick={onExpand}><h3>{name}</h3>{badge}<span className="kk-badge">1</span>{state}</span>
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
            <span className={`kk-state is-${tone}`}>{summary}</span>, open, () => setOpen(v => !v), () => setMenu(v => !v),
            menu && <div className="kk-menu" role="menu" onClick={event => event.stopPropagation()}>
              <button type="button" role="menuitem" onClick={() => { setMenu(false); replace(); }}>
                Add another API key<Icon name="key" size={14} /></button>
              <button type="button" role="menuitem" onClick={() => { setMenu(false); void test(); }}>
                Test models<Icon name="flask" size={14} /></button>
              <button type="button" role="menuitem" aria-disabled="true" title="Not available yet">
                Add Custom Model<Icon name="sparkles" size={14} /></button>
              <a role="menuitem" href="https://aistudio.google.com/app/apikey" target="_blank" rel="noopener noreferrer"
                onClick={() => setMenu(false)}>Get API key<Icon name="external" size={14} /></a>
              <button type="button" role="menuitem" aria-disabled="true" title="Not available yet">Route via proxy</button>
            </div>)}
          {open && <div className="kk-card">
            <div className="kk-key">
              <Switch on small disabled label="Built-in, always on" />
              <span className={`kk-dot is-${tone}`} />
              <code>{hasKey ? "••••••••" : "no key"}</code>
              <button type="button" className="kk-edit" onClick={replace}>Edit key</button>
              {paused ? <span className="kk-pill is-paused">Paused by free limits</span>
                : <span className="kk-muted">{issue ? "invalid" : healthy ? "healthy" : ""}</span>}
              <span className="kk-time">{check?.time}</span>
              <div className="kk-tools">
                <button type="button" aria-label="Edit key" onClick={replace}><Icon name="pencil" size={12} /></button>
                {(["layers", "copy", "link", "filter"] as const).map(name =>
                  <button type="button" key={name} aria-disabled="true" title="Not available yet" aria-label={name}>
                    <Icon name={name} size={12} /></button>)}
                <button type="button" data-tip="Check now" aria-label="Check now" disabled={busy} onClick={() => void test()}>
                  <Icon name="refresh" size={12} /></button>
                <button type="button" aria-disabled="true" title="Not available yet" aria-label="Delete"><Icon name="trash" size={12} /></button>
              </div>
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
