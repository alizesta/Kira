import { useCallback, useEffect, useMemo, useRef, useState, type ChangeEvent } from "react";
import {
  GlassButton, GlassField, GlassPanel, GlassSelect, GlassSwitch
} from "@kira/glass";
import type { SettingGroup } from "./index";
import type { SettingsDomainClient } from "./domain-client";
import { normalizeVisionState } from "./vision-state.js";
import { mcpRuntimeDescription } from "./mcp-state.js";
import { connectionTestSucceeded, credentialAvailabilityMessage, providerValidationMessage } from "./connection-test.js";
import { activateCharacter } from "./activate-character.js";
import { createLatestLoad } from "./latest-load.js";

type Dict = Record<string, unknown>;

interface DomainPanelProps {
  group: SettingGroup | "help";
  client: SettingsDomainClient;
  characterId?: string;
  values: Dict;
  fa: boolean;
  onCharacterChange?: (characterId: string) => void;
}

interface CharacterProfile {
  id: string;
  name: string;
  description?: string;
  prompt?: string;
  [key: string]: unknown;
}

const text = (value: unknown, fallback = ""): string =>
  typeof value === "string" ? value : fallback;

const asRecord = (value: unknown): Dict =>
  value !== null && typeof value === "object" && !Array.isArray(value)
    ? value as Dict : {};

function errorMessage(error: unknown, fa: boolean): string {
  return error instanceof Error ? error.message : fa ? "درخواست ناموفق بود." : "Request failed.";
}

function TextArea({
  value, label, disabled, rows = 3, onChange
}: {
  value: string; label: string; disabled?: boolean; rows?: number;
  onChange: (value: string) => void;
}) {
  return <label className="kira-domain-field">
    <span>{label}</span>
    <textarea rows={rows} value={value} disabled={disabled}
      onChange={(event: ChangeEvent<HTMLTextAreaElement>) => onChange(event.target.value)} />
  </label>;
}

function CharacterProfilesPanel({
  client, characterId, fa, onCharacterChange
}: Omit<DomainPanelProps, "group" | "values">) {
  const [profiles, setProfiles] = useState<CharacterProfile[]>([]);
  const [selectedId, setSelectedId] = useState(characterId || "kira");
  const [draft, setDraft] = useState({ name: "", description: "", prompt: "" });
  const [createDraft, setCreateDraft] = useState({ name: "", description: "", prompt: "" });
  const [creating, setCreating] = useState(false);
  const [deletePending, setDeletePending] = useState(false);
  const [traitDraft, setTraitDraft] = useState<Record<string, string>>({});
  const [busy, setBusy] = useState(false);
  const [status, setStatus] = useState("");
  const current = profiles.find(profile => profile.id === selectedId);
  const locked = selectedId === "kira";

  useEffect(() => setSelectedId(characterId || "kira"), [characterId]);

  const load = useCallback(async () => {
    const payload = await client.call("character.list");
    const snapshot = asRecord(payload);
    const source = Array.isArray(payload)
      ? payload
      : Array.isArray(snapshot.characters)
        ? snapshot.characters
        : Object.entries(snapshot).map(([id, value]) => ({ id, ...asRecord(value) }));
    const normalized = source.flatMap(item => {
      const row = asRecord(item);
      const id = text(row.id);
      if (!id) return [];
      return [{
        ...row,
        id,
        name: text(row.name, id),
        description: text(row.description),
        prompt: text(row.prompt, text(row.system_prompt))
      } as CharacterProfile];
    });
    setProfiles(normalized);
  }, [client]);

  useEffect(() => {
    let active = true;
    void load().catch(error => { if (active) setStatus(errorMessage(error, fa)); });
    return () => { active = false; };
  }, [load, fa]);

  useEffect(() => {
    if (!current) return;
    setDraft({
      name: current.name,
      description: text(current.description),
      prompt: text(current.prompt)
    });
    setDeletePending(false);
    const traits = asRecord(current.traits);
    setTraitDraft(Object.fromEntries(Object.entries(traits)
      .filter(([, value]) => typeof value === "number" && Number.isFinite(value))
      .map(([key, value]) => [key, String(value)])));
  }, [current]);

  const saveTraits = async () => {
    if (!current) return;
    const traits: Record<string, number> = {};
    for (const [key, raw] of Object.entries(traitDraft)) {
      const value = Number(raw);
      if (raw.trim() === "" || !Number.isFinite(value) || value < 0 || value > 1) {
        setStatus(fa ? "مقدار هر ویژگی باید عددی بین ۰ و ۱ باشد." : "Each trait must be a number between 0 and 1.");
        return;
      }
      traits[key] = value;
    }
    setBusy(true);
    setStatus("");
    try {
      await client.call("emotion.set_traits", { character_id: current.id, traits });
      await load();
      setStatus(fa ? "ویژگی‌های شخصیت ذخیره شد." : "Character traits saved.");
    } catch (error) {
      setStatus(errorMessage(error, fa));
    } finally {
      setBusy(false);
    }
  };

  const save = async () => {
    if (!draft.name.trim() || !current) return;
    setBusy(true);
    setStatus("");
    try {
      const result = await client.call("character.update", {
        character_id: selectedId,
        name: draft.name.trim(),
        description: draft.description,
        prompt: draft.prompt
      });
      if (result === false || asRecord(result).success === false) throw new Error(fa ? "Core ذخیره پروفایل را نپذیرفت." : "Core rejected the profile update.");
      await load();
      setStatus(fa ? "پروفایل ذخیره شد." : "Profile saved.");
    } catch (error) {
      setStatus(errorMessage(error, fa));
    } finally {
      setBusy(false);
    }
  };

  const activate = async () => {
    setBusy(true);
    setStatus("");
    try {
      const { secondaryError } = await activateCharacter(
        (command, payload) => client.call(command, payload), selectedId,
        fa ? "تغییر شخصیت فعال تأیید نشد." : "Core did not confirm the active character change.");
      onCharacterChange?.(selectedId);
      setStatus(secondaryError
        ? `${fa ? "شخصیت فعال تغییر کرد، اما آماده‌سازی احساسات ناموفق بود: " : "Active character changed, but emotion setup failed: "}${errorMessage(secondaryError, fa)}`
        : (fa ? "شخصیت فعال تغییر کرد." : "Active character changed."));
    } catch (error) {
      setStatus(errorMessage(error, fa));
    } finally {
      setBusy(false);
    }
  };

  const create = async () => {
    if (!createDraft.name.trim()) return;
    setBusy(true);
    setStatus("");
    try {
      const created = asRecord(await client.call("character.create", {
        name: createDraft.name.trim(),
        description: createDraft.description,
        prompt: createDraft.prompt
      }));
      await load();
      const id = text(created.id, text(created.character_id));
      if (id) {
        setSelectedId(id);
        onCharacterChange?.(id);
      }
      setCreateDraft({ name: "", description: "", prompt: "" });
      setCreating(false);
      setStatus(fa ? "شخصیت ساخته شد." : "Character created.");
    } catch (error) {
      setStatus(errorMessage(error, fa));
    } finally {
      setBusy(false);
    }
  };

  const remove = async () => {
    setBusy(true);
    setStatus("");
    try {
      const deleted = await client.call("character.delete", { character_id: selectedId });
      if (deleted === false || asRecord(deleted).deleted === false || asRecord(deleted).success === false) {
        throw new Error(fa ? "حذف شخصیت از هسته تأیید نشد." : "Core did not confirm character deletion.");
      }
      await load();
      setSelectedId("kira");
      onCharacterChange?.("kira");
      setDeletePending(false);
      setStatus(fa ? "شخصیت حذف شد." : "Character deleted.");
    } catch (error) {
      setStatus(errorMessage(error, fa));
    } finally {
      setBusy(false);
    }
  };

  const options = useMemo(
    () => profiles.map(profile => ({ value: profile.id, label: profile.name + " · " + profile.id })),
    [profiles]
  );

  return <GlassPanel className="kira-domain-panel">
    <div className="kira-domain-heading">
      <div>
        <h3>{fa ? "مدیریت پروفایل شخصیت‌ها" : "Character profiles"}</h3>
        <p>{fa ? "پروفایل هر شخصیت جدا نگه داشته می‌شود؛ تنظیمات وابسته به شخصیت با انتخاب فعال همگام می‌شوند." : "Each profile stays independent; character-scoped settings follow the active selection."}</p>
      </div>
      <GlassButton disabled={busy} onClick={() => setCreating(value => !value)}>
        {creating ? (fa ? "لغو ساخت" : "Cancel") : (fa ? "شخصیت جدید" : "New character")}
      </GlassButton>
    </div>
    {profiles.length > 0 && <GlassSelect
      label={fa ? "انتخاب پروفایل" : "Select profile"}
      value={selectedId} options={options} disabled={busy}
      onChange={next => { setSelectedId(next); setDeletePending(false); }}
    />}
    {current && <>
      <div className="kira-domain-form">
        <GlassField aria-label={fa ? "نام شخصیت" : "Character name"} value={draft.name}
          disabled={busy || locked}
          onChange={(event: ChangeEvent<HTMLInputElement>) => setDraft(value => ({ ...value, name: event.target.value }))} />
        <TextArea label={fa ? "توضیحات" : "Description"} value={draft.description} disabled={busy || locked}
          onChange={value => setDraft(currentDraft => ({ ...currentDraft, description: value }))} />
        <TextArea label={fa ? "دستورالعمل شخصیت" : "Character prompt"} value={draft.prompt}
          rows={5} disabled={busy || locked}
          onChange={value => setDraft(currentDraft => ({ ...currentDraft, prompt: value }))} />
      </div>
      {Object.keys(traitDraft).length > 0 && <div className="kira-domain-form">
        <h4>{fa ? "ویژگی‌های احساسی (۰ تا ۱)" : "Emotional traits (0 to 1)"}</h4>
        <div className="kira-domain-two-col">
          {Object.entries(traitDraft).map(([key, value]) => <label className="kira-domain-field" key={key}>
            <span dir="ltr">{key}</span>
            <GlassField type="number" min="0" max="1" step="0.05" value={value} disabled={busy}
              onChange={(event: ChangeEvent<HTMLInputElement>) => setTraitDraft(draft => ({ ...draft, [key]: event.target.value }))} />
          </label>)}
        </div>
        <div className="kira-domain-actions">
          <GlassButton disabled={busy} onClick={() => void saveTraits()}>{fa ? "ذخیره ویژگی‌ها" : "Save traits"}</GlassButton>
        </div>
      </div>}
      {locked && <p className="kira-domain-hint">{fa ? "هویت اصلی کیرا توسط هسته محافظت می‌شود." : "Kira's core identity is protected by the Core."}</p>}
      <div className="kira-domain-actions">
        <GlassButton disabled={busy || locked || !draft.name.trim()} onClick={() => void save()}>
          {fa ? "ذخیره پروفایل" : "Save profile"}
        </GlassButton>
        <GlassButton disabled={busy} onClick={() => void activate()}>
          {fa ? "فعال‌کردن شخصیت" : "Set active"}
        </GlassButton>
        {!locked && (deletePending
          ? <><GlassButton disabled={busy} onClick={() => void remove()}>{fa ? "تأیید حذف" : "Confirm delete"}</GlassButton>
              <GlassButton disabled={busy} onClick={() => setDeletePending(false)}>{fa ? "انصراف" : "Keep"}</GlassButton></>
          : <GlassButton disabled={busy} onClick={() => setDeletePending(true)}>{fa ? "حذف..." : "Delete…"}</GlassButton>)}
      </div>
    </>}
    {creating && <div className="kira-domain-create">
      <h4>{fa ? "پروفایل تازه" : "New profile"}</h4>
      <GlassField aria-label={fa ? "نام شخصیت جدید" : "New character name"}
        value={createDraft.name} disabled={busy}
        onChange={(event: ChangeEvent<HTMLInputElement>) => setCreateDraft(value => ({ ...value, name: event.target.value }))} />
      <TextArea label={fa ? "توضیحات" : "Description"} value={createDraft.description} disabled={busy}
        onChange={value => setCreateDraft(currentDraft => ({ ...currentDraft, description: value }))} />
      <TextArea label={fa ? "دستورالعمل" : "Prompt"} value={createDraft.prompt} disabled={busy} rows={5}
        onChange={value => setCreateDraft(currentDraft => ({ ...currentDraft, prompt: value }))} />
      <GlassButton disabled={busy || !createDraft.name.trim()} onClick={() => void create()}>
        {fa ? "ساخت شخصیت" : "Create character"}
      </GlassButton>
    </div>}
    {status && <p className="kira-domain-status" role="status">{status}</p>}
  </GlassPanel>;
}

function ConnectionsPanel({
  client, fa
}: Pick<DomainPanelProps, "client" | "fa">) {
  const [expanded, setExpanded] = useState(true);
  const [addingKey, setAddingKey] = useState(false);
  const [keyDraft, setKeyDraft] = useState("");
  const [query, setQuery] = useState("");
  const [filter, setFilter] = useState<"all" | "healthy" | "issues">("all");
  const [checking, setChecking] = useState(false);
  const [saving, setSaving] = useState(false);
  const [result, setResult] = useState<{
    availability: string;
    validation: string;
    ok: boolean;
    credentialMessage: string;
    validationMessage: string;
  } | null>(null);
  const [status, setStatus] = useState("");

  const checkGoogle = async () => {
    setChecking(true);
    setStatus("");
    try {
      const reply = asRecord(await client.call("providers.test_connection", {
        provider_id: "google"
      }));
      const availability = text(reply.availability, "unknown");
      const validation = text(reply.validation, "unknown");
      const httpStatus = Number.isInteger(reply.http_status)
        ? reply.http_status as number : undefined;
      setResult({
        availability,
        validation,
        ok: connectionTestSucceeded(reply),
        credentialMessage: credentialAvailabilityMessage(availability, "Google / Gemini", fa),
        validationMessage: providerValidationMessage(validation, "Google / Gemini", httpStatus, fa)
      });
    } catch (error) {
      setResult({
        availability: "unknown",
        validation: "unknown",
        ok: false,
        credentialMessage: credentialAvailabilityMessage("unknown", "Google / Gemini", fa),
        validationMessage: errorMessage(error, fa)
      });
    } finally {
      setChecking(false);
    }
  };

  const saveGoogleKey = async () => {
    let secret = keyDraft.trim();
    if (!secret) return;
    setKeyDraft("");
    setSaving(true);
    setStatus("");
    try {
      const reply = asRecord(await client.call("settings.set_secret", {
        secret_key: "provider_api_key",
        provider_id: "google",
        value: secret
      }));
      if (reply.success === false) {
        throw new Error(fa ? "هسته ذخیره امن کلید Google را نپذیرفت." : "Core rejected the secure Google key update.");
      }
      setAddingKey(false);
      setStatus(fa ? "کلید Google به‌صورت امن ذخیره شد." : "Google key saved securely.");
      await checkGoogle();
    } catch (error) {
      setStatus(errorMessage(error, fa));
    } finally {
      secret = "";
      setSaving(false);
    }
  };

  const normalizedQuery = query.trim().toLocaleLowerCase();
  const matchesSearch = !normalizedQuery || [
    "google", "google ai studio", "gemini", "google api key", "کلید گوگل", "جمینای"
  ].join(" ").toLocaleLowerCase().includes(normalizedQuery);
  const matchesFilter = filter === "all" ||
    (filter === "healthy" && Boolean(result?.ok)) ||
    (filter === "issues" && Boolean(result && !result.ok));
  const visible = matchesSearch && matchesFilter;
  const configured = result?.availability === "available";
  const statusLabel = !result
    ? (fa ? "بررسی‌نشده" : "Not checked")
    : result.ok
      ? (result.validation === "rate_limited"
        ? (fa ? "محدودیت نرخ" : "Rate limited")
        : (fa ? "سالم" : "Healthy"))
      : result.availability === "not_configured"
        ? (fa ? "بدون کلید" : "No key")
        : (fa ? "دارای مشکل" : "Issue");
  const keyCount = configured ? 1 : result ? 0 : null;

  return <GlassPanel className="kira-domain-panel kira-keys-panel">
    <div className="kira-keys-heading">
      <div>
        <h3>{fa ? "کلیدها" : "Keys"}</h3>
        <p>{fa
          ? "اعتبارنامهٔ Google / Gemini که برنامه برای اتصال به مدل‌ها استفاده می‌کند."
          : "Google / Gemini credentials used by Kira to connect to its model provider."}</p>
      </div>
      <div className="kira-keys-actions">
        <GlassButton disabled={checking || saving} onClick={() => void checkGoogle()}>
          {checking ? (fa ? "در حال بررسی..." : "Checking...") : (fa ? "بررسی همه" : "Check all")}
        </GlassButton>
        <GlassButton disabled={saving} onClick={() => {
          setExpanded(true);
          setAddingKey(value => !value);
        }}>
          {addingKey ? (fa ? "بستن" : "Close") : (fa ? "+ افزودن کلید" : "+ Add key")}
        </GlassButton>
      </div>
    </div>

    <div className="kira-keys-provider-count" aria-live="polite">
      {fa
        ? `۱ Provider · ${keyCount === null ? "وضعیت کلید نامشخص" : `${keyCount} کلید تنظیم‌شده`}`
        : `1 provider · ${keyCount === null ? "key status unknown" : `${keyCount} configured key(s)`}`}
    </div>

    <div className="kira-keys-filterbar">
      <GlassField value={query}
        aria-label={fa ? "فیلتر Provider یا کلید" : "Filter providers or keys"}
        placeholder={fa ? "فیلتر Provider یا کلید" : "Filter providers or keys"}
        onChange={(event: ChangeEvent<HTMLInputElement>) => setQuery(event.target.value)} />
      <div className="kira-keys-filter" role="group" aria-label={fa ? "فیلتر وضعیت" : "Status filter"}>
        {([
          ["all", fa ? "همه" : "All"],
          ["healthy", fa ? "سالم" : "Healthy"],
          ["issues", fa ? "مشکل‌دار" : "Issues"]
        ] as const).map(([value, label]) => (
          <button type="button" key={value} aria-pressed={filter === value}
            className={filter === value ? "is-active" : ""}
            onClick={() => setFilter(value)}>{label}</button>
        ))}
      </div>
      <span className="kira-keys-count">{visible ? (fa ? "۱ Provider" : "1 provider") : "0"}</span>
    </div>

    <div className="kira-keys-group">
      <span className="kira-keys-group__label">{fa ? "مدل‌ها" : "MODELS"}</span>
      {visible ? <article className="kira-keys-provider">
        <button type="button" className="kira-keys-provider__head"
          aria-expanded={expanded} onClick={() => setExpanded(value => !value)}>
          <span className={result?.ok ? "kira-keys-dot is-healthy" : result ? "kira-keys-dot is-issue" : "kira-keys-dot"} />
          <span className="kira-keys-provider__identity">
            <strong>Google AI Studio</strong>
            <small>Google · Gemini · {fa ? "داخلی" : "Built-in"}</small>
          </span>
          <span className={result?.ok ? "kira-keys-state is-healthy" : result ? "kira-keys-state is-issue" : "kira-keys-state"}>
            {statusLabel}
          </span>
          <span className="kira-keys-chevron" aria-hidden="true">{expanded ? "⌄" : "›"}</span>
        </button>

        {expanded && <div className="kira-keys-provider__body">
          {result && <div className="kira-keys-result" data-ok={result.ok}>
            <p>{result.credentialMessage}</p>
            <p>{result.validationMessage}</p>
          </div>}
          {addingKey && <div className="kira-keys-add">
            <GlassField type="password" autoComplete="new-password" dir="ltr"
              aria-label={fa ? "کلید API گوگل" : "Google API key"}
              placeholder={fa ? "کلید API گوگل / Gemini" : "Google / Gemini API key"}
              value={keyDraft} disabled={saving}
              onChange={(event: ChangeEvent<HTMLInputElement>) => setKeyDraft(event.target.value)} />
            <GlassButton disabled={saving || !keyDraft.trim()} onClick={() => void saveGoogleKey()}>
              {saving ? (fa ? "در حال ذخیره..." : "Saving...") : (fa ? "ذخیره امن" : "Save securely")}
            </GlassButton>
            <GlassButton disabled={saving} onClick={() => setKeyDraft("")}>
              {fa ? "پاک‌کردن ورودی" : "Clear input"}
            </GlassButton>
          </div>}
          <div className="kira-keys-provider__footer">
            <span>{fa
              ? "کلید ذخیره‌شده فقط در Windows Credential Manager نگه‌داری می‌شود و هرگز نمایش داده نمی‌شود."
              : "The saved key stays in Windows Credential Manager and is never displayed."}</span>
            <GlassButton disabled={checking || saving} onClick={() => void checkGoogle()}>
              {fa ? "تست اتصال" : "Test connection"}
            </GlassButton>
          </div>
        </div>}
      </article> : <p className="kira-domain-empty">{fa ? "موردی مطابق فیلتر پیدا نشد." : "No providers match this filter."}</p>}
    </div>
    {status && <p className="kira-domain-status" role="status">{status}</p>}
  </GlassPanel>;
}
function SkillsPanel({
  client, characterId, fa
}: Pick<DomainPanelProps, "client" | "characterId" | "fa">) {
  const [skills, setSkills] = useState<Dict[]>([]);
  const [enabled, setEnabled] = useState<Record<string, boolean>>({});
  const [busy, setBusy] = useState(false);
  const [pendingRemoval, setPendingRemoval] = useState("");
  const [status, setStatus] = useState("");
  const currentCharacter = characterId || "kira";

  const loadGate = useRef(createLatestLoad()).current;
  const load = useCallback(async () => {
    const isCurrent = loadGate.begin();
    const payload = await client.call("skills.list");
    const snapshot = asRecord(payload);
    const source = Array.isArray(payload) ? payload : Array.isArray(snapshot.skills) ? snapshot.skills : [];
    const normalized = source.map(asRecord).filter(item => Boolean(text(item.skill_id) || text(item.id)));
    const flags = await Promise.all(normalized.map(async item => {
      const id = text(item.skill_id, text(item.id));
      const result = await client.call("skills.is_enabled", { skill_id: id, character_id: currentCharacter });
      return [id, result === true || asRecord(result).enabled === true] as const;
    }));
    if (!isCurrent()) return;
    setSkills(normalized);
    setEnabled(Object.fromEntries(flags));
  }, [client, currentCharacter, loadGate]);

  useEffect(() => {
    let active = true;
    void load().catch(error => { if (active) setStatus(errorMessage(error, fa)); });
    return () => { active = false; loadGate.cancel(); };
  }, [load, fa]);

  const toggle = async (skillId: string, value: boolean) => {
    setBusy(true);
    setStatus("");
    try {
      const result = await client.call("skills.set_enabled", {
        skill_id: skillId, enabled: value, character_id: currentCharacter
      });
      if (!(result === true || asRecord(result).enabled === value)) throw new Error(fa ? "Core تغییر وضعیت مهارت را تأیید نکرد." : "Core did not confirm the skill state change.");
      setEnabled(current => ({ ...current, [skillId]: value }));
    } catch (error) { setStatus(errorMessage(error, fa)); }
    finally { setBusy(false); }
  };

  const uninstall = async (skillId: string) => {
    setBusy(true);
    setStatus("");
    try {
      const result = await client.call("skills.uninstall", { skill_id: skillId });
      if (!(result === true || asRecord(result).removed === true)) throw new Error(fa ? "Core حذف مهارت را تأیید نکرد." : "Core did not confirm skill removal.");
      setPendingRemoval("");
      await load();
      setStatus(fa ? "مهارت حذف شد." : "Skill uninstalled.");
    } catch (error) { setStatus(errorMessage(error, fa)); }
    finally { setBusy(false); }
  };

  return <GlassPanel className="kira-domain-panel">
    <div className="kira-domain-heading">
      <div>
        <h3>{fa ? "کتابخانه مهارت‌ها" : "Skills library"}</h3>
        <p>{fa ? "فعال‌سازی هر مهارت برای شخصیت انتخاب‌شده مستقل است. حذف، مهارت را از کتابخانه مشترک پاک می‌کند." : "Enablement is per character. Uninstall removes the skill from the shared library."}</p>
      </div>
      <GlassButton disabled={busy} onClick={() => void load()}>{fa ? "بازخوانی" : "Refresh"}</GlassButton>
    </div>
    {skills.map(item => {
      const id = text(item.skill_id, text(item.id));
      const name = text(item.name, id);
      return <article className="kira-domain-skill" key={id}>
        <div><strong>{name}</strong><small>{id}{text(item.version) ? " · v" + text(item.version) : ""}</small>
          {text(item.description) && <p>{text(item.description)}</p>}</div>
        <div className="kira-domain-skill__actions">
          <GlassSwitch checked={Boolean(enabled[id])} disabled={busy}
            label={fa ? "فعال برای این شخصیت" : "Enabled for this character"}
            onChange={value => void toggle(id, value)} />
          {pendingRemoval === id
            ? <><GlassButton disabled={busy} onClick={() => void uninstall(id)}>{fa ? "تأیید حذف" : "Confirm uninstall"}</GlassButton>
                <GlassButton disabled={busy} onClick={() => setPendingRemoval("")}>{fa ? "انصراف" : "Cancel"}</GlassButton></>
            : <GlassButton disabled={busy} onClick={() => setPendingRemoval(id)}>{fa ? "حذف..." : "Uninstall…"}</GlassButton>}
        </div>
      </article>;
    })}
    {skills.length === 0 && <p>{fa ? "مهارتی در کتابخانه پیدا نشد." : "No installed skills were found."}</p>}
    {status && <p className="kira-domain-status" role="status">{status}</p>}
  </GlassPanel>;
}

function NewsPanel({
  client, characterId, fa
}: Pick<DomainPanelProps, "client" | "characterId" | "fa">) {
  const [posts, setPosts] = useState<Dict[]>([]);
  const [busy, setBusy] = useState(false);
  const [status, setStatus] = useState("");
  const currentCharacter = characterId || "kira";
  const loadGate = useRef(createLatestLoad()).current;

  const load = useCallback(async () => {
    const isCurrent = loadGate.begin();
    if (!["kira", "ren", "mika"].includes(currentCharacter)) {
      setPosts([]);
      setStatus(fa
        ? "فید خبر فعلاً فقط برای کیرا، رن و میکا فعال است."
        : "News feeds are currently available only for Kira, Ren and Mika.");
      return;
    }
    const payload = await client.call("news.list", { character_id: currentCharacter, limit: 30 });
    if (!isCurrent()) return;
    const source = Array.isArray(payload) ? payload
      : Array.isArray(asRecord(payload).posts) ? asRecord(payload).posts as unknown[]
      : Array.isArray(asRecord(payload).items) ? asRecord(payload).items as unknown[] : [];
    setPosts(source.map(asRecord));
  }, [client, currentCharacter, loadGate]);

  useEffect(() => {
    let active = true;
    void load().catch(error => { if (active) setStatus(errorMessage(error, fa)); });
    return () => { active = false; loadGate.cancel(); };
  }, [load, fa]);

  const refresh = async () => {
    if (!["kira", "ren", "mika"].includes(currentCharacter)) {
      setStatus(fa
        ? "برای این پروفایل، فید خبری تعریف نشده است."
        : "No news feed is configured for this profile.");
      return;
    }
    setBusy(true);
    setStatus("");
    try {
      const result = await client.call("news.refresh", { character_id: currentCharacter });
      if (result === false || asRecord(result).success === false) throw new Error(fa ? "درخواست به‌روزرسانی خبرها رد شد." : "Core rejected the news refresh request.");
      await load();
      setStatus(fa ? "درخواست به‌روزرسانی خبرها ارسال شد." : "News refresh was requested.");
    } catch (error) { setStatus(errorMessage(error, fa)); }
    finally { setBusy(false); }
  };

  return <GlassPanel className="kira-domain-panel">
    <div className="kira-domain-heading">
      <div>
        <h3>{fa ? "فید خبری شخصیت" : "Character news feed"}</h3>
        <p>{fa ? "نمایش خبرهای ذخیره‌شده و به‌روزرسانی فقط با درخواست صریح انجام می‌شود." : "Displays saved feed items. Refresh is always an explicit user action."}</p>
      </div>
      <GlassButton disabled={busy} onClick={() => void refresh()}>{fa ? "به‌روزرسانی خبرها" : "Refresh news"}</GlassButton>
    </div>
    <div className="kira-domain-news-list">
      {posts.map((post, index) => {
        const title = text(post.title, text(post.headline, text(post.name, fa ? "بدون عنوان" : "Untitled")));
        const summary = text(post.summary, text(post.caption, text(post.description, text(post.content))));
        const source = text(post.source, text(post.publisher));
        const date = text(post.published_at, text(post.created_at));
        return <article className="kira-domain-news" key={text(post.id, title + "-" + index)}>
          <strong>{title}</strong>
          {summary && <p>{summary}</p>}
          <small>{[source, date].filter(Boolean).join(" · ")}</small>
        </article>;
      })}
      {posts.length === 0 && <p>{fa ? "هنوز خبری برای این شخصیت ثبت نشده است." : "No saved news items for this character."}</p>}
    </div>
    {status && <p className="kira-domain-status" role="status">{status}</p>}
  </GlassPanel>;
}

function VisionPanel({ client, fa }: Pick<DomainPanelProps, "client" | "fa">) {
  const [state, setState] = useState<Dict | null>(null);
  const [busy, setBusy] = useState(false);
  const [status, setStatus] = useState("");
  const [intervalDraft, setIntervalDraft] = useState("5");
  const [framesDraft, setFramesDraft] = useState("6");
  const [allowKind, setAllowKind] = useState("exe");
  const [allowValue, setAllowValue] = useState("");
  const [consent, setConsent] = useState(false);
  const [liveConsent, setLiveConsent] = useState(false);
  const [audio, setAudio] = useState<Dict>({ running: false, peak: 0 });
  const audioPollInFlight = useRef(false);
  const livePollInFlight = useRef(false);

  // Poll only while loopback runs. A slow IPC response must never overlap
  // the next tick, and a response after deactivation must not mutate view state.
  useEffect(() => {
    if (audio.running !== true) return;
    let active = true;
    const timer = window.setInterval(() => {
      if (audioPollInFlight.current) return;
      audioPollInFlight.current = true;
      void Promise.resolve()
        .then(() => client.call("game_audio.level"))
        .then(level => { if (active) setAudio(asRecord(level)); })
        .catch(() => { if (active) setAudio({ running: false, peak: 0 }); })
        .finally(() => { audioPollInFlight.current = false; });
    }, 250);
    return () => {
      active = false;
      window.clearInterval(timer);
    };
  }, [client, audio.running]);

  const run = async (action: () => Promise<void>) => {
    setBusy(true);
    setStatus("");
    try { await action(); } catch (error) { setStatus(errorMessage(error, fa)); } finally { setBusy(false); }
  };
  const startAudio = () => run(async () => {
    await client.call("game_audio.start", { user_confirmed: true });
    setAudio({ running: true, peak: 0 });
    setStatus(fa ? "اندازه‌گیری صدای بازی شروع شد." : "Game audio metering started.");
  });
  const stopAudio = () => run(async () => {
    await client.call("game_audio.stop");
    setAudio({ running: false, peak: 0 });
    setStatus(fa ? "اندازه‌گیری صدای بازی متوقف شد." : "Game audio metering stopped.");
  });
  const refresh = useCallback(async () => {
    setStatus("");
    const snapshot = asRecord(await client.call("vision.get_state"));
    const next = normalizeVisionState(snapshot);
    const liveStatus = asRecord(await client.call("vision.live_status"));
    const gameMode = asRecord(await client.call("game_mode.permissions", {
      profile: String(next.profile || "competitive_safe")
    }));
    const permissions = {
      ...asRecord(next.permissions),
      ...gameMode,
      vision_capture: next.capture_available === true && next.eye_mode_enabled === true
    };
    const resolved: Dict = {
      ...next,
      permissions,
      live_streaming: liveStatus.running === true,
      live_error: typeof liveStatus.last_error === "string" ? liveStatus.last_error : "",
      game_mode_available: gameMode.allowed === true
    };
    setState(resolved);
    setIntervalDraft(String(resolved.interval_seconds ?? 5));
    setFramesDraft(String(resolved.frames_per_minute ?? 6));
  }, [client]);

  useEffect(() => { void refresh().catch(error => setStatus(errorMessage(error, fa))); }, [refresh]);

  useEffect(() => {
    if (state?.live_streaming !== true) return;
    let active = true;
    const timer = window.setInterval(() => {
      if (livePollInFlight.current) return;
      livePollInFlight.current = true;
      void Promise.resolve()
        .then(() => client.call("vision.live_status"))
        .then(value => {
          if (!active) return;
          const live = asRecord(value);
          setState(current => ({
            ...(current || {}),
            live_streaming: live.running === true,
            live_error: typeof live.last_error === "string" ? live.last_error : ""
          }));
          if (live.running !== true) setLiveConsent(false);
        })
        .catch(error => { if (active) setStatus(errorMessage(error, fa)); })
        .finally(() => { livePollInFlight.current = false; });
    }, 750);
    return () => {
      active = false;
      window.clearInterval(timer);
    };
  }, [client, state?.live_streaming, fa]);

  const apply = async (command: Parameters<SettingsDomainClient["call"]>[0], payload: Dict, success: string) => {
    setBusy(true);
    setStatus("");
    try {
      const result = asRecord(await client.call(command, payload));
      setState(current => {
        const update: Dict = { ...result };
        if (command === "vision.set_eye_enabled" && typeof result.enabled === "boolean") {
          update.eye_mode_enabled = result.enabled;
          update.permissions = {
            ...asRecord(current?.permissions),
            vision_capture: result.enabled && current?.capture_available === true
          };
        }
        if (command === "vision.set_mode" && typeof result.mode === "string") {
          update.vision_mode = result.mode;
        }
        if (command === "vision.start_live") update.live_streaming = result.running === true;
        if (command === "vision.stop_live") update.live_streaming = result.running === true;
        if (command === "vision.set_eye_enabled" && result.enabled === false && current?.live_streaming === true) {
          update.live_streaming = false;
        }
        return { ...(current || {}), ...update };
      });
      if (command === "vision.set_eye_enabled" && result.enabled === false) {
        const stopped = asRecord(await client.call("vision.stop_live"));
        setState(current => ({ ...(current || {}), live_streaming: stopped.running === true }));
        setLiveConsent(false);
      }
      if (command === "vision.stop_live") setLiveConsent(false);
      setStatus(success);
    } catch (error) { setStatus(errorMessage(error, fa)); }
    finally { setBusy(false); }
  };

  const monitors = Array.isArray(state?.monitors) ? state.monitors.map(asRecord) : [];
  const permissions = asRecord(state?.permissions);
  const monitorOptions = [
    { value: "", label: fa ? "انتخاب خودکار" : "Automatic" },
    ...monitors.map(monitor => ({
      value: String(monitor.id || ""),
      label: String(monitor.name || monitor.id || "Monitor") + (monitor.primary === true ? (fa ? " · اصلی" : " · Primary") : "")
    })).filter(option => option.value)
  ];
  const profileOptions = [
    { value: "competitive_safe", label: fa ? "ایمن رقابتی" : "Competitive safe" },
    { value: "story", label: fa ? "داستانی" : "Story" }
  ];
  const modeOptions = [
    { value: "economic", label: fa ? "اقتصادی · بار پردازشی کمتر" : "Economic · lower processing load" },
    { value: "smart", label: fa ? "هوشمند · متعادل" : "Smart · balanced" },
    { value: "fast", label: fa ? "سریع · کمترین تأخیر" : "Fast · lowest latency" }
  ];

  const saveBudget = () => {
    const interval = Number(intervalDraft);
    const frames = Number(framesDraft);
    if (!Number.isFinite(interval) || interval < 1 || interval > 60 ||
        !Number.isInteger(frames) || frames < 1 || frames > 60) {
      setStatus(fa ? "مقادیر Frame Budget معتبر نیستند." : "Frame budget values are invalid.");
      return;
    }
    void apply("vision.set_budget", { interval_seconds: interval, frames_per_minute: frames },
      fa ? "محدودیت پردازش Vision ذخیره شد." : "Vision frame budget saved.");
  };

  const addAllowRule = () => {
    if (!allowValue.trim()) return;
    void apply("vision.allow_window", { kind: allowKind, value: allowValue.trim() },
      fa ? "قانون مجازسازی ذخیره شد." : "Privacy allow rule saved.");
    setAllowValue("");
  };
  const startLiveVision = () => {
    if (!liveConsent) {
      setStatus(fa ? "برای ارسال تصویر به Gemini Live ابتدا رضایت صریح بده." : "Explicit consent is required before sending screen frames to Gemini Live.");
      return;
    }
    void apply("vision.start_live", { user_confirmed: true },
      fa ? "اشتراک امن تصویر با Gemini Live شروع شد." : "Consented screen sharing to Gemini Live started.");
  };
  const stopLiveVision = () => {
    void apply("vision.stop_live", {},
      fa ? "اشتراک تصویر متوقف شد." : "Screen sharing stopped.");
  };

  if (!state) return <GlassPanel className="kira-domain-panel">
    <div className="kira-domain-heading">
      <h3>{fa ? "کنترل‌های Eye و Vision" : "Eye & Vision controls"}</h3>
      <GlassButton disabled={busy} onClick={() => void refresh()}>{fa ? "بارگذاری" : "Load"}</GlassButton>
    </div>
    {status && <p className="kira-domain-status" role="status">{status}</p>}
  </GlassPanel>;

  return <GlassPanel className="kira-domain-panel">
    <div className="kira-domain-heading">
      <div><h3>{fa ? "کنترل‌های Eye و Vision" : "Eye & Vision controls"}</h3>
        <p>{fa ? "این بخش تنظیمات Eye Mode و حریم خصوصی را ذخیره می‌کند. تصویربرداری تک‌فریم فقط با فعال‌بودن Eye Mode و سرویس Host انجام می‌شود؛ Game Mode تا تعیین مالک و سیاست مجوز غیرفعال می‌ماند." : "This panel saves Eye Mode and privacy preferences. One-shot capture requires Eye Mode and the Host capture service; Game Mode stays disabled until an owner permission policy exists."}</p>
      </div>
      <GlassButton disabled={busy} onClick={() => void refresh()}>{fa ? "بازخوانی وضعیت" : "Refresh status"}</GlassButton>
    </div>
    <div className="kira-domain-two-col">
      <div className="kira-domain-stat">
        <small>{fa ? "وضعیت Eye Mode" : "Eye Mode"}</small>
        <strong>{state.eye_mode_enabled === true ? (state.capture_available === false ? (fa ? "تنظیم‌شده · Capture ناموجود" : "Configured · capture unavailable") : (fa ? "فعال" : "Enabled")) : (fa ? "خاموش" : "Off")}</strong>
      </div>
      <div className="kira-domain-stat">
        <small>{fa ? "مجوز Vision Capture" : "Vision capture permission"}</small>
        <strong>{permissions.vision_capture === true ? (fa ? "مجاز" : "Allowed") : permissions.vision_capture === false ? (fa ? "محدود" : "Restricted") : (fa ? "نامشخص" : "Unavailable")}</strong>
      </div>
      <div className="kira-domain-stat">
        <small>{fa ? "Game Audio" : "Game Audio"}</small>
        <strong>{state.game_audio_active === true ? (fa ? "در حال اجرا" : "Running") : permissions.game_audio_loopback === true ? (fa ? "مجاز، غیرفعال" : "Allowed, idle") : permissions.game_audio_loopback === false ? (fa ? "غیرفعال طبق سیاست Game Mode" : "Disabled by Game Mode policy") : (fa ? "نامشخص" : "Unavailable")}</strong>
      </div>
      <div className="kira-domain-stat">
        <small>{fa ? "سرویس دریافت تصویر" : "Capture service"}</small>
        <strong>{state.capture_available === true ? (fa ? "در دسترس" : "Available") : (fa ? "در دسترس نیست" : "Unavailable")}</strong>
      </div>
      <div className="kira-domain-stat">
        <small>Game Mode</small>
        <strong>{state.game_mode_available === true ? (fa ? "در دسترس" : "Available") : (fa ? "در دسترس نیست" : "Unavailable")}</strong>
      </div>
    </div>
    <GlassSwitch checked={state.eye_mode_enabled === true} disabled={busy}
      label={fa ? "فعال‌سازی Eye Mode" : "Enable Eye Mode"}
      onChange={enabled => void apply("vision.set_eye_enabled", { enabled },
        enabled ? (fa ? "Eye Mode فعال شد." : "Eye Mode enabled.") : (fa ? "Eye Mode خاموش شد." : "Eye Mode disabled."))} />
    <div className="kira-domain-form">
      <h4>{fa ? "اشتراک زندهٔ صفحه با Gemini Live" : "Live screen sharing to Gemini Live"}</h4>
      <p className="kira-domain-hint">{fa
        ? "فقط پنجرهٔ فعال و تأییدشده با نرخ محدود ارسال می‌شود. رمزها و پنجره‌های مسدودشده وارد جریان نمی‌شوند. با توقف Voice یا خاموش‌شدن Eye Mode ارسال خودکار قطع می‌شود."
        : "Only the verified foreground window is sent at a bounded rate. Blocked/private windows are excluded. Sharing stops automatically when Gemini Live or Eye Mode stops."}</p>
      <GlassSwitch checked={liveConsent} disabled={busy || state.eye_mode_enabled !== true || state.capture_available !== true}
        label={fa ? "تأیید می‌کنم فریم‌های صفحه به Gemini Live ارسال شوند." : "I explicitly consent to sending screen frames to Gemini Live."}
        onChange={setLiveConsent} />
      <div className="kira-domain-actions">
        <GlassButton disabled={busy || !liveConsent || state.live_streaming === true || state.eye_mode_enabled !== true || state.capture_available !== true}
          onClick={startLiveVision}>{fa ? "شروع اشتراک صفحه" : "Start screen sharing"}</GlassButton>
        <GlassButton disabled={busy || state.live_streaming !== true}
          onClick={stopLiveVision}>{fa ? "توقف اشتراک" : "Stop sharing"}</GlassButton>
      </div>
      {typeof state.live_error === "string" && state.live_error.length > 0 &&
        <p className="kira-domain-hint" role="status">{state.live_error}</p>}
    </div>
    <div className="kira-domain-two-col">
      <label className="kira-domain-field">
        <span>{fa ? "پروفایل Eye Mode" : "Eye Mode profile"}</span>
        <GlassSelect label={fa ? "پروفایل Eye Mode" : "Eye Mode profile"} value={String(state.profile || "competitive_safe")} options={profileOptions} disabled={busy}
          onChange={profile => void apply("vision.set_profile", { profile }, fa ? "پروفایل Eye Mode ذخیره شد." : "Eye Mode profile saved.")} />
      </label>
      <label className="kira-domain-field">
        <span>{fa ? "حالت پردازش Vision" : "Vision processing mode"}</span>
        <GlassSelect label={fa ? "حالت پردازش Vision" : "Vision processing mode"} value={String(state.vision_mode || "smart")} options={modeOptions} disabled={busy || state.capture_available !== true || permissions.vision_capture !== true}
          onChange={mode => void apply("vision.set_mode", { mode }, fa ? "حالت پردازش Vision ذخیره شد." : "Vision processing mode saved.")} />
      </label>
      <label className="kira-domain-field">
        <span>{fa ? "مانیتور" : "Monitor"}</span>
        <GlassSelect label={fa ? "مانیتور" : "Monitor"} value={String(state.monitor_id || "")} options={monitorOptions} disabled={busy}
          onChange={monitor_id => void apply("vision.set_monitor", { monitor_id }, fa ? "مانیتور انتخاب شد." : "Monitor selected.")} />
      </label>
    </div>
    <div className="kira-domain-two-col">
      <label className="kira-domain-field">
        <span>{fa ? "حداقل فاصله فریم (ثانیه)" : "Minimum frame interval (seconds)"}</span>
        <GlassField type="number" min="1" max="60" step="1" value={intervalDraft} disabled={busy}
          onChange={event => setIntervalDraft(event.target.value)} />
      </label>
      <label className="kira-domain-field">
        <span>{fa ? "حداکثر فریم در دقیقه" : "Maximum frames per minute"}</span>
        <GlassField type="number" min="1" max="60" step="1" value={framesDraft} disabled={busy}
          onChange={event => setFramesDraft(event.target.value)} />
      </label>
    </div>
    <div className="kira-domain-form">
      <h4>Game Mode</h4>
      <p className="kira-domain-hint">{fa ? "Game Mode فعلاً فقط وضعیت را نمایش می‌دهد. تا زمانی که مالک و سیاست مجوز مستقل تعریف نشده، دریافت تصویر، OCR، توضیح زنده و Loopback صدا مسدود است." : "Game Mode is status-only for now. Capture, OCR, live commentary and audio loopback stay blocked until a dedicated owner and permission policy are defined."}</p>
      <div className="kira-domain-two-col">
        <div className="kira-domain-stat"><small>{fa ? "وضعیت Game Mode" : "Game Mode status"}</small>
          <strong>{permissions.allowed === true ? (fa ? "مجاز" : "Allowed") : (fa ? "غیرفعال" : "Disabled")}</strong></div>
        <div className="kira-domain-stat"><small>{fa ? "سطح صدای بازی" : "Game audio level"}</small>
          <strong>{audio.running === true ? Math.round(Number(audio.peak || 0) * 100) + "%" : (fa ? "غیرفعال" : "Disabled")}</strong></div>
      </div>
      {permissions.game_audio_loopback === true ? <>
        <GlassSwitch checked={consent} disabled={busy} label={fa ? "تأیید می‌کنم؛ اندازه‌گیری صدای بازی مجاز است" : "I confirm: allow game audio metering"}
          onChange={setConsent} />
        <div className="kira-domain-actions">
          <GlassButton disabled={busy || !consent || audio.running === true} onClick={() => void startAudio()}>{fa ? "شروع اندازه‌گیری صدای بازی" : "Start game audio meter"}</GlassButton>
          <GlassButton disabled={busy || audio.running !== true} onClick={() => void stopAudio()}>{fa ? "توقف اندازه‌گیری صدا" : "Stop game audio meter"}</GlassButton>
        </div>
      </> : <p className="kira-domain-hint">{fa ? "اندازه‌گیری صدای بازی تا فعال‌شدن مجوز Game Mode در دسترس نیست." : "Game audio metering is unavailable while Game Mode permissions are denied."}</p>}
    </div>
    <div className="kira-domain-actions">
      <GlassButton disabled={busy} onClick={saveBudget}>{fa ? "ذخیره Frame Budget" : "Save frame budget"}</GlassButton>
    </div>
    <div className="kira-domain-two-col">
      <label className="kira-domain-field">
        <span>{fa ? "نوع قانون مجازسازی" : "Allow rule type"}</span>
        <GlassSelect label={fa ? "نوع قانون مجازسازی" : "Allow rule type"} value={allowKind} options={[
          { value: "exe", label: "Executable" }, { value: "title", label: fa ? "عنوان پنجره" : "Window title" },
          { value: "path", label: fa ? "مسیر" : "Path" }
        ]} disabled={busy} onChange={setAllowKind} />
      </label>
      <label className="kira-domain-field">
        <span>{fa ? "مقدار قانون" : "Allow rule value"}</span>
        <GlassField value={allowValue} disabled={busy} dir={allowKind === "path" || allowKind === "exe" ? "ltr" : "auto"} onChange={event => setAllowValue(event.target.value)}
          placeholder={fa ? "نام برنامه، عنوان یا مسیر دقیق" : "Executable, title or exact path"} />
      </label>
    </div>
    <div className="kira-domain-actions">
      <GlassButton disabled={busy || !allowValue.trim()} onClick={addAllowRule}>{fa ? "افزودن قانون" : "Add allow rule"}</GlassButton>
    </div>
    {status && <p className="kira-domain-status" role="status">{status}</p>}
  </GlassPanel>;
}

function HelpDiagnosticsPanel({
  client, fa
}: Pick<DomainPanelProps, "client" | "fa">) {
  const [snapshot, setSnapshot] = useState<unknown>(null);
  const [telemetrySnapshot, setTelemetrySnapshot] = useState<unknown>(null);
  const [mcpSnapshot, setMcpSnapshot] = useState<unknown>(null);
  const [consoleSnapshot, setConsoleSnapshot] = useState<unknown>(null);
  const [consoleQuery, setConsoleQuery] = useState("");
  const [consoleLevel, setConsoleLevel] = useState("all");
  const [busy, setBusy] = useState(false);
  const [flushBusy, setFlushBusy] = useState(false);
  const [consoleBusy, setConsoleBusy] = useState(false);
  const [status, setStatus] = useState("");

  const flushTelemetry = async () => {
    setFlushBusy(true);
    setStatus("");
    try {
      const result = asRecord(await client.call("telemetry.flush"));
      setTelemetrySnapshot(result);
      setStatus(result.flushed === true
        ? (fa ? "صف تله‌متری با موفقیت تخلیه شد." : "Telemetry queue flushed successfully.")
        : (fa ? "مهلت تخلیه صف تمام شد؛ شمارنده‌ها به‌روز شدند." : "Flush deadline elapsed; counters were refreshed."));
    } catch (error) { setStatus(errorMessage(error, fa)); }
    finally { setFlushBusy(false); }
  };

  const refreshConsole = async () => {
    setConsoleBusy(true);
    setStatus("");
    try {
      setConsoleSnapshot(await client.call("console.snapshot", {
        limit: 500, query: consoleQuery, level: consoleLevel
      }));
    } catch (error) { setStatus(errorMessage(error, fa)); }
    finally { setConsoleBusy(false); }
  };

  const refresh = async () => {
    setBusy(true);
    setStatus("");
    const [diagnostics, telemetry, mcp, consoleResult] = await Promise.allSettled([
      client.call("diagnostics.snapshot"),
      client.call("telemetry.status"),
      client.call("mcp.list"),
      client.call("console.snapshot", { limit: 500, query: consoleQuery, level: consoleLevel })
    ]);
    if (diagnostics.status === "fulfilled") setSnapshot(diagnostics.value);
    if (telemetry.status === "fulfilled") setTelemetrySnapshot(telemetry.value);
    if (mcp.status === "fulfilled") setMcpSnapshot(mcp.value);
    if (consoleResult.status === "fulfilled") setConsoleSnapshot(consoleResult.value);
    const failures = [diagnostics, telemetry, mcp, consoleResult].filter(result => result.status === "rejected");
    if (failures.length) {
      const first = failures[0];
      setStatus(first.status === "rejected" ? errorMessage(first.reason, fa) : "");
    } else {
      setStatus(fa ? "اطلاعات عیب‌یابی، تله‌متری، Supervisor، MCP و لاگ‌ها بارگذاری شد." : "Diagnostics, telemetry, Supervisor health, MCP registry and console logs loaded.");
    }
    setBusy(false);
  };

  const consoleData = asRecord(consoleSnapshot);
  const consoleEntries = Array.isArray(consoleData.entries) ? consoleData.entries : [];
  const consoleLines = Array.isArray(consoleData.lines)
    ? consoleData.lines.map(line => String(line))
    : consoleEntries.map(entry => {
      if (typeof entry === "string") return entry;
      const row = asRecord(entry);
      const parts = [row.timestamp, row.level, row.message || row.text || row.event]
        .filter(value => value !== undefined && value !== null && String(value).length > 0);
      return parts.length ? parts.map(String).join(" ") : JSON.stringify(entry);
    });
  const consoleAvailable = Number(consoleData.available ?? consoleEntries.length);
  const consoleTotal = Number(consoleData.total ?? consoleLines.length);
  const consoleIssues = Array.isArray(consoleData.issues) ? consoleData.issues : [];
  const consoleIssuesTotal = Number(consoleData.issues_total ?? consoleIssues.length);
  const mcpState = text(asRecord(mcpSnapshot).runtime_state, "failed");
  const mcpStateMessages: Record<string, string> = fa ? {
    disabled: "قابلیت MCP غیرفعال است.",
    no_servers: "هیچ سرور MCP پیکربندی نشده است. فایل تنظیمات و مسیر سرورها را بررسی کن.",
    starting: "سرورهای MCP در حال اتصال و انجام Handshake هستند.",
    connected: "همه سرورهای MCP پیکربندی‌شده متصل هستند.",
    degraded: "MCP ناقص است: بعضی سرورها متصل‌اند و بعضی در حال اتصال یا ناموفق‌اند.",
    failed: "هیچ سرور MCP متصل نیست یا پیکربندی معتبر نیست. جزئیات خطا را در گزارش زیر بررسی کن."
  } : {
    disabled: "MCP is disabled.",
    no_servers: "No MCP servers are configured. Check the configuration file and server entries.",
    starting: "MCP servers are connecting and completing their handshakes.",
    connected: "All configured MCP servers are connected.",
    degraded: "MCP is degraded: some servers are ready while others are starting or failed.",
    failed: "No MCP server is connected or the configuration is invalid. Review the report below."
  };
  const mcpStateMessage = mcpStateMessages[mcpState] ?? mcpStateMessages.failed;

  const exportDiagnostics = async () => {
    const tauri = (window as unknown as { __TAURI__?: { dialog?: { save?: unknown }; fs?: { writeTextFile?: unknown } } }).__TAURI__;
    const dialog = tauri?.dialog?.save;
    const writeTextFile = tauri?.fs?.writeTextFile;
    if (typeof dialog !== "function" || typeof writeTextFile !== "function") {
      setStatus(fa ? "خروجی فایل در میزبان فعلی در دسترس نیست." : "File export is unavailable in this Host.");
      return;
    }
    if (snapshot === null) return;
    setBusy(true);
    setStatus("");
    try {
      const filePath = await dialog({
        defaultPath: "kira-diagnostics.json",
        filters: [{ name: "JSON", extensions: ["json"] }]
      });
      if (!filePath) return;
      const snapshotValue = asRecord(snapshot).snapshot ?? snapshot;
      const document = {
        format: "kira-redacted-diagnostics-v1",
        exported_at: new Date().toISOString(),
        diagnostics: snapshotValue,
        telemetry: telemetrySnapshot
      };
      await writeTextFile(filePath, JSON.stringify(document, null, 2));
      setStatus(fa ? "گزارش عیب‌یابی پاک‌سازی‌شده ذخیره شد." : "Redacted diagnostics report exported.");
    } catch (error) {
      setStatus(errorMessage(error, fa));
    } finally {
      setBusy(false);
    }
  };

  const clearConsole = async () => {
    setConsoleBusy(true);
    setStatus("");
    try {
      const result = asRecord(await client.call("console.clear"));
      if (result.cleared !== true) throw new Error(fa ? "پاک‌سازی نمای کنسول تأیید نشد." : "Core did not confirm the console view was cleared.");
      setConsoleSnapshot((current: unknown) => ({
        ...asRecord(current), entries: [], lines: [], total: 0, available: 0, limit: 500
      }));
      setStatus(fa ? "نمای کنسول پاک شد؛ فایل‌های لاگ و سوابق خطا حفظ شدند." : "Visible console cleared; persisted logs and issue history were preserved.");
    } catch (error) { setStatus(errorMessage(error, fa)); }
    finally { setConsoleBusy(false); }
  };

  return <GlassPanel className="kira-domain-panel">
    <div className="kira-domain-heading">
      <div><h3>{fa ? "اطلاعات و عیب‌یابی" : "About & diagnostics"}</h3>
        <p>{fa ? "وضعیت Runtime، رجیستری MCP و لاگ‌های ازپیش‌پاک‌سازی‌شده فقط با درخواست صریح از Core خوانده می‌شوند." : "Runtime metadata, the MCP registry and pre-redacted console logs are read from Core only on explicit request."}</p>
      </div>
      <GlassButton disabled={busy} onClick={() => void refresh()}>{fa ? "دریافت همه اطلاعات" : "Load all diagnostics"}</GlassButton>
      <GlassButton disabled={flushBusy} onClick={() => void flushTelemetry()}>{flushBusy ? (fa ? "در حال تخلیه..." : "Flushing...") : (fa ? "تخلیه صف تله‌متری" : "Flush telemetry")}</GlassButton>
      <GlassButton disabled={busy || snapshot === null} onClick={() => void exportDiagnostics()}>{fa ? "خروجی گزارش پاک‌سازی‌شده" : "Export redacted report"}</GlassButton>
    </div>
    {snapshot !== null && <>
      <h4>{fa ? "وضعیت Runtime" : "Runtime diagnostics"}</h4>
      <pre className="kira-domain-json">{JSON.stringify(snapshot, null, 2)}</pre>
    </>}
    {telemetrySnapshot !== null && <>
      <h4>{fa ? "شمارنده‌های تله‌متری" : "Telemetry counters"}</h4>
      <div className="kira-domain-two-col">
        <div><strong>{fa ? "رویدادهای ازدست‌رفته" : "Dropped events"}</strong><p>{String(asRecord(telemetrySnapshot).dropped_events ?? "—")}</p></div>
        <div><strong>{fa ? "خطاهای Sink" : "Sink failures"}</strong><p>{String(asRecord(telemetrySnapshot).sink_failures ?? "—")}</p></div>
      </div>
      <small>{fa ? "فقط شمارنده‌های تجمیعی؛ محتوای رویدادها نمایش داده نمی‌شود." : "Aggregate counters only; event contents are not exposed."}</small>
    </>}
    {mcpSnapshot !== null && <>
      <h4>{fa ? "رجیستری MCP" : "MCP registry"}</h4>
      <p className="kira-domain-empty" data-mcp-state={mcpState}>{mcpStateMessage}</p>
      <pre className="kira-domain-json">{JSON.stringify(mcpSnapshot, null, 2)}</pre>
    </>}
    <div className="kira-domain-console">
      <div className="kira-domain-heading">
        <div><h4>{fa ? "لاگ کنسول" : "Console log"}</h4>
          <small>{fa ? String(consoleTotal) + " خط مطابق فیلتر از " + String(consoleAvailable) + " خط" : String(consoleTotal) + " matching of " + String(consoleAvailable) + " available lines"}</small>
        </div>
        <div className="kira-domain-console__actions">
          <GlassButton disabled={consoleBusy} onClick={() => void refreshConsole()}>{fa ? "فیلتر و بازخوانی" : "Filter & refresh"}</GlassButton>
          <GlassButton disabled={consoleBusy || consoleAvailable === 0} onClick={() => void clearConsole()}>{fa ? "پاک‌کردن نمای فعلی" : "Clear visible log"}</GlassButton>
        </div>
      </div>
      <div className="kira-domain-two-col">
        <label className="kira-domain-field">
          <span>{fa ? "جست‌وجوی لاگ" : "Search logs"}</span>
          <GlassField value={consoleQuery} disabled={consoleBusy} dir="auto" onChange={event => setConsoleQuery(event.target.value)}
            placeholder={fa ? "متن یا کد خطا" : "Text or error code"} />
        </label>
        <label className="kira-domain-field">
          <span>{fa ? "سطح" : "Level"}</span>
          <GlassSelect label={fa ? "سطح" : "Level"} value={consoleLevel} disabled={consoleBusy} onChange={setConsoleLevel} options={[
            { value: "all", label: fa ? "همه" : "All" }, { value: "debug", label: "Debug" },
            { value: "info", label: "Info" }, { value: "warning", label: "Warning" },
            { value: "error", label: "Error" }, { value: "critical", label: "Critical" },
            { value: "fatal", label: "Fatal" }
          ]} />
        </label>
      </div>
      {consoleLines.length > 0
        ? <pre className="kira-domain-json kira-domain-console__lines">{consoleLines.join("\n")}</pre>
        : <p className="kira-domain-empty">{fa ? "لاگی بارگذاری نشده یا نتیجه‌ای با این فیلتر وجود ندارد." : "No logs loaded or no lines match this filter."}</p>}
      {consoleIssues.length > 0 && <details className="kira-domain-console__issues">
        <summary>{fa
          ? "موارد تشخیصی (نمایش " + consoleIssues.length + " از " + consoleIssuesTotal + ")"
          : "Diagnostic issues (showing " + consoleIssues.length + " of " + consoleIssuesTotal + ")"}</summary>
        <pre className="kira-domain-json">{JSON.stringify(consoleIssues, null, 2)}</pre>
      </details>}
    </div>
    {status && <p className="kira-domain-status" role="status">{status}</p>}
  </GlassPanel>;
}

function BrainPanel({ client, characterId, fa }: Omit<DomainPanelProps, "group" | "values">) {
  const [snapshot, setSnapshot] = useState<{ turn: number; hint_pending: boolean; background_running: string[] } | null>(null);
  const [busy, setBusy] = useState(false);
  const [status, setStatus] = useState("");
  const scope = characterId || "kira";

  const loadGate = useRef(createLatestLoad()).current;
  const load = useCallback(async () => {
    const isCurrent = loadGate.begin();
    const result = asRecord(await client.call("brain.status", { character_id: scope }));
    if (!isCurrent()) return;
    setSnapshot({
      turn: typeof result.turn === "number" ? result.turn : 0,
      hint_pending: result.hint_pending === true,
      background_running: Array.isArray(result.background_running)
        ? result.background_running.filter((item): item is string => typeof item === "string")
        : []
    });
  }, [client, scope, loadGate]);

  useEffect(() => {
    let active = true;
    void load().catch(error => { if (active) setStatus(errorMessage(error, fa)); });
    return () => { active = false; loadGate.cancel(); };
  }, [load, fa]);

  const reset = async () => {
    if (!window.confirm(fa
      ? "وضعیت بازبینی Brain برای این شخصیت پاک شود؟"
      : "Reset Brain review state for this character?")) return;
    setBusy(true);
    setStatus("");
    try {
      await client.call("brain.reset", { character_id: scope });
      await load();
      setStatus(fa ? "وضعیت Brain بازنشانی شد." : "Brain review state reset.");
    } catch (error) {
      setStatus(errorMessage(error, fa));
    } finally {
      setBusy(false);
    }
  };

  return <GlassPanel className="kira-domain-panel">
    <div className="kira-domain-heading">
      <div>
        <h3>{fa ? "وضعیت Brain" : "Brain status"}</h3>
        <p>{fa ? "وضعیت بازبینی و یادداشت‌های موقت، جداگانه برای هر شخصیت نگهداری می‌شود." : "Review state and temporary hints are isolated per character."}</p>
      </div>
      <GlassButton disabled={busy || !snapshot} onClick={() => void reset()}>
        {fa ? "بازنشانی Brain" : "Reset Brain"}
      </GlassButton>
    </div>
    {snapshot ? <>
      <div className="kira-domain-two-col">
        <div><strong>{fa ? "تعداد نوبت‌ها" : "Reviewed turns"}</strong><p>{snapshot.turn}</p></div>
        <div><strong>{fa ? "یادداشت معلق" : "Pending hint"}</strong><p>{snapshot.hint_pending ? (fa ? "بله" : "Yes") : (fa ? "خیر" : "No")}</p></div>
      </div>
      <div>
        <strong>{fa ? "کارهای پس‌زمینه" : "Background work"}</strong>
        <p>{snapshot.background_running.length ? snapshot.background_running.join(", ") : (fa ? "وضعیت کارهای پس‌زمینه در این نما گزارش نمی‌شود" : "Background tasks are not reported by this view")}</p>
      </div>
    </> : <p>{fa ? "در حال دریافت وضعیت..." : "Loading Brain status..."}</p>}
    {status && <p className="kira-domain-status" role="status">{status}</p>}
  </GlassPanel>;
}

function McpStatusPanel({ client, fa }: Pick<DomainPanelProps, "client" | "fa">) {
  const [snapshot, setSnapshot] = useState<{
    available: boolean; runtime_state: string; configuration_valid: boolean;
    configured_server_count: number; configured_agent_count: number;
    servers: Array<{ name: string; transport: string; default_level: string; allow_count: number; deny_count: number }>;
    agents: Array<{ name: string; keyword_count: number }>;
  } | null>(null);
  const [busy, setBusy] = useState(false);
  const [status, setStatus] = useState("");

  const load = useCallback(async () => {
    const result = asRecord(await client.call("mcp.list"));
    const rows = (value: unknown) => Array.isArray(value) ? value.flatMap(item => {
      const row = asRecord(item);
      const name = text(row.name);
      return name ? [{
        name,
        transport: text(row.transport, "unknown"),
        default_level: text(row.default_level, "sensitive"),
        allow_count: typeof row.allow_count === "number" ? row.allow_count : 0,
        deny_count: typeof row.deny_count === "number" ? row.deny_count : 0
      }] : [];
    }) : [];
    setSnapshot({
      available: result.available === true,
      runtime_state: text(result.runtime_state, "unknown"),
      configuration_valid: result.configuration_valid === true,
      configured_server_count: typeof result.configured_server_count === "number" ? result.configured_server_count : 0,
      configured_agent_count: typeof result.configured_agent_count === "number" ? result.configured_agent_count : 0,
      servers: rows(result.servers),
      agents: Array.isArray(result.agents) ? result.agents.flatMap(item => {
        const row = asRecord(item);
        const name = text(row.name);
        return name ? [{
          name,
          keyword_count: typeof row.keyword_count === "number" ? row.keyword_count : 0
        }] : [];
      }) : []
    });
  }, [client]);

  useEffect(() => {
    let active = true;
    void load().catch(error => { if (active) setStatus(errorMessage(error, fa)); });
    return () => { active = false; };
  }, [load, fa]);

  const refresh = async () => {
    setBusy(true);
    setStatus("");
    try {
      await load();
      setStatus(fa ? "وضعیت MCP به‌روز شد." : "MCP status refreshed.");
    } catch (error) {
      setStatus(errorMessage(error, fa));
    } finally {
      setBusy(false);
    }
  };

  return <GlassPanel className="kira-domain-panel">
    <div className="kira-domain-heading">
      <div>
        <h3>{fa ? "اتصال‌های MCP" : "MCP connections"}</h3>
        <p>{fa
          ? "فراداده امن پیکربندی و وضعیت واقعی زمان‌اجرای MCP نمایش داده می‌شود."
          : "Safe configuration metadata and the live MCP runtime state are shown."}</p>
      </div>
      <GlassButton disabled={busy} onClick={() => void refresh()}>
        {fa ? "به‌روزرسانی" : "Refresh"}
      </GlassButton>
    </div>
    {!snapshot ? <p role="status">{fa ? "در حال خواندن وضعیت MCP..." : "Loading MCP status..."}</p> : <>
      <div className="kira-domain-two-col">
        <div><strong>{fa ? "وضعیت اجرا" : "Runtime"}</strong><p>{mcpRuntimeDescription(snapshot.runtime_state, fa).label}</p></div>
        <div><strong>{fa ? "اعتبار پیکربندی" : "Configuration"}</strong><p>{snapshot.configuration_valid
          ? (fa ? "معتبر" : "Valid")
          : (fa ? "نامعتبر" : "Invalid")}</p></div>
        <div><strong>{fa ? "سرورها" : "Servers"}</strong><p>{snapshot.configured_server_count}</p></div>
        <div><strong>{fa ? "عامل‌ها" : "Agents"}</strong><p>{snapshot.configured_agent_count}</p></div>
      </div>
      <p className="kira-domain-status" role="note">{mcpRuntimeDescription(snapshot.runtime_state, fa).help}</p>
      {snapshot.servers.length > 0 && <div>
        <strong>{fa ? "سرورهای پیکربندی‌شده" : "Configured servers"}</strong>
        <ul>{snapshot.servers.map(server => <li key={server.name}>
          {server.name} · {server.transport} · {server.default_level}
          {" · "}{fa ? "مجاز" : "allow"}: {server.allow_count}
          {" · "}{fa ? "مسدود" : "deny"}: {server.deny_count}
        </li>)}</ul>
      </div>}
      {snapshot.agents.length > 0 && <div>
        <strong>{fa ? "عامل‌های پیکربندی‌شده" : "Configured agents"}</strong>
        <ul>{snapshot.agents.map(agent => <li key={agent.name}>
          {agent.name} · {fa ? "کلیدواژه" : "keywords"}: {agent.keyword_count}
        </li>)}</ul>
      </div>}
      {!snapshot.configured_server_count && !snapshot.configured_agent_count && <p className="kira-domain-empty">
        {fa ? "هیچ سرور یا عاملی پیکربندی نشده است." : "No MCP servers or agents are configured."}
      </p>}
    </>}
    {status && <p className="kira-domain-status" role="status">{status}</p>}
  </GlassPanel>;
}

export function DomainSettingsPanel(props: DomainPanelProps) {
  switch (props.group) {
    case "assistant":
      return <BrainPanel client={props.client} characterId={props.characterId} fa={props.fa} />;
    case "characters":
      return <CharacterProfilesPanel client={props.client} characterId={props.characterId} fa={props.fa} onCharacterChange={props.onCharacterChange} />;
    case "connections":
      return <>
        <ConnectionsPanel client={props.client} fa={props.fa} />
        <McpStatusPanel client={props.client} fa={props.fa} />
      </>;
    case "eye":
      return <VisionPanel client={props.client} fa={props.fa} />;
    case "news":
      return <NewsPanel client={props.client} characterId={props.characterId} fa={props.fa} />;
    case "skills":
      return <SkillsPanel client={props.client} characterId={props.characterId} fa={props.fa} />;
    case "help":
      return <HelpDiagnosticsPanel client={props.client} fa={props.fa} />;
    default:
      return null;
  }
}
