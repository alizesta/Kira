import { useCallback, useEffect, useLayoutEffect, useMemo, useRef, useState, type ChangeEvent } from "react";
import {
  GlassButton, GlassField, GlassPanel, GlassSelect, GlassSwitch
} from "@kira/glass";
import type { SettingGroup } from "./index";
import type { SettingsDomainClient } from "./domain-client";
import { normalizeVisionState } from "./vision-state.js";
import { mcpRuntimeDescription } from "./mcp-state.js";
import { activateCharacter } from "./activate-character.js";
import { createLatestLoad } from "./latest-load.js";
import { secretTooLong } from "./secret-limits.js";
import { clearProviderSecretDraft } from "./provider-secret-drafts.js";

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

interface RouteEntry {
  id: string;
  provider: string;
  model: string;
  enabled?: boolean;
  timeout?: number;
  cooldown?: number;
}

interface ProviderEntry {
  provider_id: string;
  label: string;
  kind: string;
  type: string;
  base_url: string;
  enabled: boolean;
  local: boolean;
  is_builtin: boolean;
  has_api_key: boolean;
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
  client, values, fa
}: Pick<DomainPanelProps, "client" | "values" | "fa">) {
  const [routes, setRoutes] = useState<RouteEntry[]>([]);
  const [providers, setProviders] = useState<ProviderEntry[]>([]);
  const [providerDrafts, setProviderDrafts] = useState<Record<string, { label: string; baseUrl: string; apiKey: string }>>({});
  const [busy, setBusy] = useState(false);
  const [status, setStatus] = useState("");
  const [draftModels, setDraftModels] = useState<Record<string, string>>({});
  const [routeLimits, setRouteLimits] = useState<Record<string, { timeout: string; cooldown: string }>>({});
  const [providerCreate, setProviderCreate] = useState({ label: "", baseUrl: "", firstModel: "", apiKey: "", local: false });
  const providerSecretsContainer = useRef<HTMLDivElement | null>(null);
  const [providerRemovalPending, setProviderRemovalPending] = useState("");
  const [routeCreate, setRouteCreate] = useState({ providerId: "", model: "" });
  const [routeRemovalPending, setRouteRemovalPending] = useState("");
  const [defaultId, setDefaultId] = useState(text(values.default_route_id));
  const [manualId, setManualId] = useState(text(values.manual_route_id));
  const [failover, setFailover] = useState(values.failover_enabled !== false);

  useEffect(() => {
    setDefaultId(text(values.default_route_id));
    setManualId(text(values.manual_route_id));
    setFailover(values.failover_enabled !== false);
  }, [values.default_route_id, values.manual_route_id, values.failover_enabled]);

  const load = useCallback(async () => {
    const payload = await client.call("providers.get_routes");
    const snapshot = asRecord(payload);
    if (typeof snapshot.default_route_id === "string") setDefaultId(snapshot.default_route_id);
    if (typeof snapshot.manual_route_id === "string") setManualId(snapshot.manual_route_id);
    if (typeof snapshot.failover_enabled === "boolean") setFailover(snapshot.failover_enabled);
    const raw = Array.isArray(payload) ? payload : Array.isArray(snapshot.routes) ? snapshot.routes : [];
    const normalized = raw.flatMap(item => {
      const row = asRecord(item);
      const id = text(row.id);
      if (!id) return [];
      return [{
        id, provider: text(row.provider, "unknown"), model: text(row.model),
        enabled: row.enabled !== false,
        timeout: typeof row.timeout === "number" ? row.timeout : undefined,
        cooldown: typeof row.cooldown === "number" ? row.cooldown : undefined
      }];
    });
    const providerRows = Array.isArray(snapshot.providers) ? snapshot.providers as unknown[] : [];
    const normalizedProviders = providerRows.flatMap(item => {
      const row = asRecord(item);
      const providerId = text(row.provider_id);
      if (!providerId) return [];
      return [{
        provider_id: providerId,
        label: text(row.label, providerId),
        kind: text(row.kind, "cloud"),
        type: text(row.type),
        base_url: text(row.base_url),
        enabled: row.enabled !== false,
        local: row.local === true,
        is_builtin: row.is_builtin === true,
        has_api_key: row.has_api_key === true
      }];
    });
    setRoutes(normalized);
    setRouteLimits(current => Object.fromEntries(normalized.map(route => [
      route.id,
      current[route.id] ?? {
        timeout: String(route.timeout ?? 30),
        cooldown: String(route.cooldown ?? 45)
      }
    ])));
    setProviders(normalizedProviders);
    setRouteCreate(current => ({
      ...current,
      providerId: normalizedProviders.some(provider => provider.provider_id === current.providerId)
        ? current.providerId : normalizedProviders[0]?.provider_id || ""
    }));
    setProviderDrafts(Object.fromEntries(normalizedProviders.map(provider => [
      provider.provider_id,
      { label: provider.label, baseUrl: provider.base_url, apiKey: "" }
    ])));
    setDraftModels(current => Object.fromEntries(normalized.map(route => [route.id, current[route.id] ?? route.model])));
  }, [client]);

  useEffect(() => {
    let active = true;
    void load().catch(error => { if (active) setStatus(errorMessage(error, fa)); });
    return () => { active = false; };
  }, [load, fa]);

  useLayoutEffect(() => () => {
    providerSecretsContainer.current
      ?.querySelectorAll<HTMLInputElement>('input[type="password"]')
      .forEach((input: HTMLInputElement) => { input.value = ""; });
  }, []);

  const update = async (routeId: string, changes: Record<string, unknown>) => {
    setBusy(true);
    setStatus("");
    try {
      const result = await client.call("providers.update_route", { route_id: routeId, changes });
      if (result === false || asRecord(result).success === false) throw new Error(fa ? "Core تغییر Route را نپذیرفت." : "Core rejected the route update.");
      await load();
      setStatus(fa ? "Route به‌روزرسانی شد." : "Route updated.");
    } catch (error) {
      setStatus(errorMessage(error, fa));
    } finally {
      setBusy(false);
    }
  };

  const setDefault = async (routeId: string) => {
    const previous = defaultId;
    setBusy(true);
    try {
      const result = await client.call("providers.set_default_route", { route_id: routeId });
      if (result === false || asRecord(result).success === false) throw new Error(fa ? "Core Route پیش‌فرض را نپذیرفت." : "Core rejected the default route.");
      setDefaultId(routeId);
      setStatus(fa ? "Route پیش‌فرض ذخیره شد." : "Default route saved.");
    } catch (error) {
      setDefaultId(previous);
      setStatus(errorMessage(error, fa));
    } finally { setBusy(false); }
  };

  const setManual = async (routeId: string) => {
    const previous = manualId;
    setBusy(true);
    try {
      const result = await client.call("providers.set_manual_route", { route_id: routeId });
      if (result === false || asRecord(result).success === false) throw new Error(fa ? "Core انتخاب دستی را نپذیرفت." : "Core rejected the manual route.");
      setManualId(routeId);
      setStatus(fa ? "انتخاب دستی ذخیره شد." : "Manual route saved.");
    } catch (error) {
      setManualId(previous);
      setStatus(errorMessage(error, fa));
    } finally { setBusy(false); }
  };

  const setFailoverValue = async (enabled: boolean) => {
    setFailover(enabled);
    setBusy(true);
    try {
      const result = await client.call("providers.set_failover", { enabled });
      if (result === false || asRecord(result).success === false) throw new Error(fa ? "Core تنظیم Failover را نپذیرفت." : "Core rejected the failover setting.");
      setStatus(fa ? "تنظیم Failover ذخیره شد." : "Failover preference saved.");
    } catch (error) {
      setFailover(!enabled);
      setStatus(errorMessage(error, fa));
    } finally { setBusy(false); }
  };

  const updateProvider = async (providerId: string, changes: Record<string, unknown>) => {
    setBusy(true);
    setStatus("");
    try {
      const result = await client.call("providers.update_provider", {
        provider_id: providerId, changes
      });
      if (result === false || asRecord(result).success === false) {
        throw new Error(fa ? "Core تغییرات Provider را نپذیرفت." : "Core rejected provider changes.");
      }
      await load();
      setStatus(fa ? "تنظیمات Provider ذخیره شد." : "Provider settings saved.");
    } catch (error) {
      setStatus(errorMessage(error, fa));
    } finally {
      setBusy(false);
    }
  };

  const saveProviderDraft = async (provider: ProviderEntry) => {
    const draft = providerDrafts[provider.provider_id];
    if (!draft) return;
    const changes: Record<string, unknown> = {};
    if (!provider.is_builtin && draft.label.trim() && draft.label.trim() !== provider.label) {
      changes.label = draft.label.trim();
    }
    if (draft.baseUrl.trim() !== provider.base_url) changes.base_url = draft.baseUrl.trim();
    let newApiKey = draft.apiKey.trim();
    setProviderDrafts(current => ({
      ...current,
      [provider.provider_id]: clearProviderSecretDraft(
        current[provider.provider_id] ?? { label: provider.label, baseUrl: provider.base_url, apiKey: "" }
      )
    }));
    if (Object.keys(changes).length === 0 && !newApiKey) return;
    if (secretTooLong(newApiKey)) {
      newApiKey = "";
      setStatus(fa ? "API Key بیش از ۲۵۶۰ بایت است." : "The API key exceeds 2560 bytes.");
      return;
    }
    let metadataSaved = false;
    let credentialSaved = !newApiKey;
    setBusy(true);
    setStatus("");
    try {
      if (Object.keys(changes).length > 0) {
        const result = await client.call("providers.update_provider", {
          provider_id: provider.provider_id, changes
        });
        if (result === false || asRecord(result).success === false) {
          throw new Error(fa ? "Core تغییرات Provider را نپذیرفت." : "Core rejected provider changes.");
        }
        metadataSaved = true;
      }
      if (newApiKey) {
        const result = await client.call("settings.set_secret", {
          secret_key: "provider_api_key", provider_id: provider.provider_id, value: newApiKey
        });
        if (result === false || asRecord(result).success === false) {
          throw new Error(fa ? "Core ذخیره امن کلید را نپذیرفت." : "Core rejected the secure credential update.");
        }
        credentialSaved = true;
      }
      await load();
      setProviderDrafts(current => ({
        ...current,
        [provider.provider_id]: {
          ...(current[provider.provider_id] ?? { label: provider.label, baseUrl: provider.base_url, apiKey: "" }),
          apiKey: ""
        }
      }));
      setStatus(newApiKey
        ? (fa ? "اتصال و Credential به‌صورت امن ذخیره شد." : "Provider settings and credential saved securely.")
        : (fa ? "تنظیمات Provider ذخیره شد." : "Provider settings saved."));
    } catch (error) {
      const savedAnything = metadataSaved || (Boolean(newApiKey) && credentialSaved);
      if (savedAnything) {
        await load().catch(() => undefined);
      }
      const message = errorMessage(error, fa);
      if (metadataSaved && !credentialSaved) {
        setStatus(fa
          ? `اطلاعات Provider ذخیره شد، اما کلید API ذخیره نشد؛ ورودی کلید پاک شد، دوباره واردش کن: ${message}`
          : `Provider details were saved, but the API key was not saved. The key field was cleared; re-enter it to retry: ${message}`);
      } else if (savedAnything) {
        setStatus(fa
          ? `تغییرات ذخیره شدند، اما بازخوانی فهرست Provider ناموفق بود: ${message}`
          : `Changes were saved, but refreshing the provider list failed: ${message}`);
      } else {
        setStatus(message);
      }
    } finally {
      newApiKey = "";
      setBusy(false);
    }
  };

  const createProvider = async () => {
    const label = providerCreate.label.trim();
    const baseUrl = providerCreate.baseUrl.trim();
    const local = providerCreate.local;
    let newApiKey = providerCreate.apiKey.trim();
    setProviderCreate(current => clearProviderSecretDraft(current));
    if (!label || !/^https?:\/\/\S+$/i.test(baseUrl)) {
      newApiKey = "";
      setStatus(fa ? "نام و آدرس معتبر Provider را وارد کن." : "Enter a provider name and a valid HTTP(S) URL.");
      return;
    }
    if (!local && secretTooLong(newApiKey)) {
      newApiKey = "";
      setStatus(fa ? "API Key بیش از ۲۵۶۰ بایت است." : "The API key exceeds 2560 bytes.");
      return;
    }
    setBusy(true);
    setStatus("");
    try {
      const result = await client.call("providers.add_provider", {
        label, base_url: baseUrl, local,
        first_model: providerCreate.firstModel.trim()
      });
      const providerId = typeof result === "string" ? result : text(asRecord(result).provider_id);
      if (!providerId) throw new Error(fa ? "هسته شناسه Provider جدید را برنگرداند." : "Core did not return the new provider ID.");
      if (!local && newApiKey) {
        const secretResult = await client.call("settings.set_secret", {
          secret_key: "provider_api_key", provider_id: providerId, value: newApiKey
        });
        if (secretResult === false || asRecord(secretResult).success === false) {
          throw new Error(fa
            ? "Provider ساخته شد، اما ذخیره امن API Key ناموفق بود. کلید را از کارت Provider وارد کن."
            : "Provider was created, but secure API-key storage failed. Add the key from its provider card.");
        }
      }
      setProviderCreate({ label: "", baseUrl: "", firstModel: "", apiKey: "", local: false });
      await load();
      setStatus(fa ? "Provider جدید ساخته شد." : "Provider created.");
    } catch (error) {
      await load().catch(() => undefined);
      setProviderCreate(current => clearProviderSecretDraft(current));
      setStatus(errorMessage(error, fa));
    } finally {
      newApiKey = "";
      setBusy(false);
    }
  };

  const removeProvider = async (providerId: string) => {
    const selected = providers.find(item => item.provider_id === providerId);
    if (!selected || selected.is_builtin) return;
    setBusy(true);
    setStatus("");
    try {
      const result = await client.call("providers.remove_provider", { provider_id: providerId });
      if (result === false || asRecord(result).success === false) throw new Error(fa ? "Core حذف Provider را نپذیرفت." : "Core rejected provider removal.");
      setProviderRemovalPending("");
      await load();
      setStatus(fa ? "Provider و Routeهای وابسته حذف شدند." : "Provider and its attached routes were removed.");
    } catch (error) {
      setStatus(errorMessage(error, fa));
    } finally {
      setBusy(false);
    }
  };

  const createRoute = async () => {
    const providerId = routeCreate.providerId || providers[0]?.provider_id || "";
    const model = routeCreate.model.trim();
    if (!providerId || !model) return;
    setBusy(true);
    setStatus("");
    try {
      const result = await client.call("providers.add_route", { provider_id: providerId, model, enabled: true });
      if (result === false || asRecord(result).success === false) throw new Error(fa ? "Core ساخت Route را نپذیرفت." : "Core rejected the new route.");
      setRouteCreate(current => ({ ...current, model: "" }));
      await load();
      setStatus(fa ? "Route جدید ساخته شد." : "Route created.");
    } catch (error) {
      setStatus(errorMessage(error, fa));
    } finally {
      setBusy(false);
    }
  };

  const removeRoute = async (routeId: string) => {
    setBusy(true);
    setStatus("");
    try {
      const result = await client.call("providers.remove_route", { route_id: routeId });
      if (result === false || asRecord(result).success === false) throw new Error(fa ? "Core حذف Route را نپذیرفت." : "Core rejected route removal.");
      setRouteRemovalPending("");
      await load();
      setStatus(fa ? "Route حذف شد." : "Route removed.");
    } catch (error) {
      setStatus(errorMessage(error, fa));
    } finally {
      setBusy(false);
    }
  };

  const routeOptions = routes.map(route => ({
    value: route.id, label: route.provider + " · " + route.model
  }));

  return <GlassPanel className="kira-domain-panel">
    <div className="kira-domain-heading">
      <div>
        <h3>{fa ? "مدیریت Routeها" : "Route management"}</h3>
        <p>{fa ? "ترتیب و انتخاب Routeهای موجود را مدیریت کن؛ تنظیمات Provider و کلیدها در فهرست اتصال‌ها باقی می‌مانند." : "Manage existing route priority and selection. Provider settings and credentials remain in the Connections fields below."}</p>
      </div>
      <GlassButton disabled={busy} onClick={() => void load()}>{fa ? "بازخوانی" : "Refresh"}</GlassButton>
    </div>
    <div className="kira-domain-provider-list" ref={providerSecretsContainer}>
      <h4>{fa ? "اتصال‌های Provider" : "Provider connections"}</h4>
      <div className="kira-domain-create">
        <h5>{fa ? "افزودن Provider" : "Add provider"}</h5>
        <div className="kira-domain-two-col">
          <GlassField aria-label={fa ? "نام Provider جدید" : "New provider name"}
            placeholder={fa ? "نام اتصال" : "Provider name"} value={providerCreate.label} disabled={busy}
            onChange={(event: ChangeEvent<HTMLInputElement>) => setProviderCreate(current => ({ ...current, label: event.target.value }))} />
          <GlassField aria-label="Base URL" placeholder="https://api.example.com/v1" dir="ltr"
            value={providerCreate.baseUrl} disabled={busy}
            onChange={(event: ChangeEvent<HTMLInputElement>) => setProviderCreate(current => ({ ...current, baseUrl: event.target.value }))} />
        </div>
        <GlassField aria-label={fa ? "مدل اولیه (اختیاری)" : "Initial model (optional)"}
          placeholder={fa ? "شناسه مدل" : "Model ID"} dir="ltr" value={providerCreate.firstModel} disabled={busy}
          onChange={(event: ChangeEvent<HTMLInputElement>) => setProviderCreate(current => ({ ...current, firstModel: event.target.value }))} />
        <GlassSwitch checked={providerCreate.local} disabled={busy}
          label={fa ? "Provider محلی (بدون API Key)" : "Local provider (no API key)"}
          onChange={local => setProviderCreate(current => ({ ...current, local, apiKey: local ? "" : current.apiKey }))} />
        {!providerCreate.local && <GlassField type="password" autoComplete="new-password" dir="ltr"
          aria-label={fa ? "API Key اولیه" : "Initial API key"}
          placeholder={fa ? "کلید API (اختیاری؛ امن ذخیره می‌شود)" : "API key (optional; stored securely)"}
          value={providerCreate.apiKey} disabled={busy}
          onChange={(event: ChangeEvent<HTMLInputElement>) => setProviderCreate(current => ({ ...current, apiKey: event.target.value }))} />}
        <GlassButton disabled={busy || !providerCreate.label.trim() || !/^https?:\/\/\S+$/i.test(providerCreate.baseUrl.trim())}
          onClick={() => void createProvider()}>{fa ? "ساخت اتصال" : "Create provider"}</GlassButton>
      </div>
      {providers.map(provider => {
        const draft = providerDrafts[provider.provider_id] ?? {
          label: provider.label, baseUrl: provider.base_url, apiKey: ""
        };
        return <article className="kira-domain-provider" key={provider.provider_id}>
          <div className="kira-domain-route__top">
            <div>
              <strong>{provider.label}</strong>
              <small><bdi dir="ltr">{provider.provider_id}</bdi> · {provider.kind}{provider.is_builtin ? " · " + (fa ? "پیش‌فرض" : "Built-in") : ""}</small>
            </div>
            <GlassSwitch checked={provider.enabled} disabled={busy}
              label={fa ? "اتصال فعال" : "Enabled"}
              onChange={enabled => void updateProvider(provider.provider_id, { enabled })} />
          </div>
          {!provider.is_builtin && <GlassField aria-label={fa ? "نام Provider" : "Provider label"}
            value={draft.label} disabled={busy}
            onChange={(event: ChangeEvent<HTMLInputElement>) => setProviderDrafts(current => ({
              ...current, [provider.provider_id]: { ...draft, label: event.target.value }
            }))} />}
          {provider.type !== "cloudflare" && <GlassField aria-label="Base URL" placeholder="https://api.example.com/v1" dir="ltr"
            value={draft.baseUrl} disabled={busy}
            onChange={(event: ChangeEvent<HTMLInputElement>) => setProviderDrafts(current => ({
              ...current, [provider.provider_id]: { ...draft, baseUrl: event.target.value }
            }))} />}
          {provider.kind !== "local" && <div className="kira-domain-provider__secret">
            <GlassField type="password" autoComplete="new-password" dir="ltr"
              aria-label={fa ? "کلید API جدید" : "New API key"}
              placeholder={provider.has_api_key
                ? (fa ? "کلید ذخیره‌شده موجود است؛ خالی = بدون تغییر" : "Key configured; blank keeps it unchanged")
                : (fa ? "کلید API" : "API key")}
              value={draft.apiKey} disabled={busy}
              onChange={(event: ChangeEvent<HTMLInputElement>) => setProviderDrafts(current => ({
                ...current, [provider.provider_id]: { ...draft, apiKey: event.target.value }
              }))} />
          </div>}
          <GlassButton disabled={busy || (
            (provider.is_builtin || draft.label.trim() === provider.label) &&
            draft.baseUrl.trim() === provider.base_url && !draft.apiKey.trim()
          )} onClick={() => void saveProviderDraft(provider)}>
            {fa ? "ذخیره اتصال" : "Save provider"}
          </GlassButton>
          {!provider.is_builtin && (providerRemovalPending === provider.provider_id
            ? <div className="kira-domain-actions">
                <span>{fa ? "Routeهای متصل هم حذف می‌شوند." : "Attached routes will also be removed."}</span>
                <GlassButton disabled={busy} onClick={() => void removeProvider(provider.provider_id)}>{fa ? "تأیید حذف" : "Confirm remove"}</GlassButton>
                <GlassButton disabled={busy} onClick={() => setProviderRemovalPending("")}>{fa ? "انصراف" : "Cancel"}</GlassButton>
              </div>
            : <GlassButton disabled={busy} onClick={() => setProviderRemovalPending(provider.provider_id)}>{fa ? "حذف Provider..." : "Remove provider…"}</GlassButton>)}

        </article>;
      })}
      {providers.length === 0 && <p>{fa ? "اطلاعات Provider از هسته دریافت نشد." : "No provider details were returned by Core."}</p>}
    </div>
    {routeOptions.length > 0 && <>
      <div className="kira-domain-two-col">
        <GlassSelect label={fa ? "Route پیش‌فرض" : "Default route"}
          value={defaultId} options={routeOptions} disabled={busy} dir="ltr"
          onChange={next => void setDefault(next)} />
        <GlassSelect label={fa ? "انتخاب دستی" : "Manual route"}
          value={manualId || "__auto"} options={[{ value: "__auto", label: fa ? "خودکار" : "Automatic" }, ...routeOptions]}
          disabled={busy} dir="ltr" onChange={next => void setManual(next === "__auto" ? "" : next)} />
      </div>
    </>}
    <GlassSwitch checked={failover} disabled={busy}
      label={fa ? "رفتن به Route بعدی هنگام خطا" : "Fail over to the next route on errors"}
      onChange={value => void setFailoverValue(value)} />
    <div className="kira-domain-create">
      <h4>{fa ? "افزودن مدل به Provider" : "Add model route"}</h4>
      <GlassSelect label="Provider"
        value={routeCreate.providerId || providers[0]?.provider_id || ""}
        options={providers.map(provider => ({ value: provider.provider_id, label: provider.label + " · " + provider.provider_id }))} dir="ltr"
        disabled={busy || providers.length === 0}
        onChange={providerId => setRouteCreate(current => ({ ...current, providerId }))} />
      <GlassField aria-label={fa ? "شناسه مدل جدید" : "New model ID"}
        placeholder={fa ? "شناسه دقیق مدل" : "Exact model ID"} dir="ltr"
        value={routeCreate.model} disabled={busy || providers.length === 0}
        onChange={(event: ChangeEvent<HTMLInputElement>) => setRouteCreate(current => ({ ...current, model: event.target.value }))} />
      <GlassButton disabled={busy || providers.length === 0 || !routeCreate.model.trim()}
        onClick={() => void createRoute()}>{fa ? "افزودن Route" : "Add route"}</GlassButton>
    </div>
    <div className="kira-domain-route-list">
      {routes.map(route => <article className="kira-domain-route" key={route.id}>
        <div className="kira-domain-route__top">
          <div><strong>{route.provider}</strong><small dir="ltr">{route.id}</small></div>
          <GlassSwitch checked={Boolean(route.enabled)} disabled={busy}
            label={fa ? "فعال" : "Enabled"}
            onChange={enabled => void update(route.id, { enabled })} />
        </div>
        <GlassField aria-label={fa ? "شناسه مدل" : "Model ID"} dir="ltr" value={draftModels[route.id] ?? route.model}
          disabled={busy} onChange={(event: ChangeEvent<HTMLInputElement>) => setDraftModels(current => ({ ...current, [route.id]: event.target.value }))} />
        <div className="kira-domain-two-col">
          <label className="kira-setting-row__label">
            <span>{fa ? "مهلت پاسخ (ثانیه)" : "Timeout (seconds)"}</span>
            <GlassField type="number" min={5} max={600} step={1}
              value={routeLimits[route.id]?.timeout ?? String(route.timeout ?? 30)}
              disabled={busy} onChange={(event: ChangeEvent<HTMLInputElement>) => setRouteLimits(current => ({
                ...current, [route.id]: { ...(current[route.id] ?? { timeout: "30", cooldown: "45" }), timeout: event.target.value }
              }))} />
          </label>
          <label className="kira-setting-row__label">
            <span>{fa ? "زمان بازیابی (ثانیه)" : "Cooldown (seconds)"}</span>
            <GlassField type="number" min={0} max={3600} step={1}
              value={routeLimits[route.id]?.cooldown ?? String(route.cooldown ?? 45)}
              disabled={busy} onChange={(event: ChangeEvent<HTMLInputElement>) => setRouteLimits(current => ({
                ...current, [route.id]: { ...(current[route.id] ?? { timeout: "30", cooldown: "45" }), cooldown: event.target.value }
              }))} />
          </label>
        </div>
        <div className="kira-domain-actions">
          <GlassButton disabled={busy || !String(draftModels[route.id] || "").trim() || draftModels[route.id] === route.model}
            onClick={() => void update(route.id, { model: String(draftModels[route.id] || "").trim() })}>
            {fa ? "ذخیره مدل" : "Save model"}
          </GlassButton>
          <GlassButton disabled={busy} onClick={() => void setDefault(route.id)}>
            {fa ? "پیش‌فرض" : "Make default"}
          </GlassButton>
          <GlassButton disabled={busy ||
            !Number.isFinite(Number(routeLimits[route.id]?.timeout)) ||
            Number(routeLimits[route.id]?.timeout) < 5 || Number(routeLimits[route.id]?.timeout) > 600 ||
            !Number.isInteger(Number(routeLimits[route.id]?.cooldown)) ||
            Number(routeLimits[route.id]?.cooldown) < 0 || Number(routeLimits[route.id]?.cooldown) > 3600 ||
            (Number(routeLimits[route.id]?.timeout) === Number(route.timeout ?? 30) &&
             Number(routeLimits[route.id]?.cooldown) === Number(route.cooldown ?? 45))}
            onClick={() => void update(route.id, {
              timeout_seconds: Number(routeLimits[route.id].timeout),
              cooldown_seconds: Number(routeLimits[route.id].cooldown)
            })}>
            {fa ? "ذخیره محدودیت‌ها" : "Save limits"}
          </GlassButton>
        </div>
          {routeRemovalPending === route.id
            ? <><GlassButton disabled={busy} onClick={() => void removeRoute(route.id)}>{fa ? "تأیید حذف Route" : "Confirm route removal"}</GlassButton>
                <GlassButton disabled={busy} onClick={() => setRouteRemovalPending("")}>{fa ? "انصراف" : "Cancel"}</GlassButton></>
            : <GlassButton disabled={busy} onClick={() => setRouteRemovalPending(route.id)}>{fa ? "حذف Route..." : "Remove route…"}</GlassButton>}

      </article>)}
      {routes.length === 0 && <p>{fa ? "Route فعالی در کاتالوگ دریافت نشد." : "No routes were returned by Core."}</p>}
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
        <McpStatusPanel client={props.client} fa={props.fa} />
        <ConnectionsPanel client={props.client} values={props.values} fa={props.fa} />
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
