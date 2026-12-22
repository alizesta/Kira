import { useCallback, useEffect, useMemo, useRef, useState, type ChangeEvent } from "react";
import { GlassButton, GlassField, GlassPanel, GlassSelect, GlassSlider, GlassSwitch, GlassTabs } from "@kira/glass";
import { useI18n, type FontScale } from "@kira/i18n";
import type { CSSProperties } from "react";
import { DomainSettingsPanel } from "./domain-panels";
import { shouldApplySettingsSnapshot } from "./settings-generation.js";
import type { SettingsDomainClient } from "./domain-client";
export { ensureGeminiLiveSession, isGeminiLiveReady } from "./gemini-live-session.js";
import "./settings.css";

export type SettingGroup =
  | "appearance" | "assistant" | "characters" | "connections"
  | "eye" | "news" | "preferences" | "skills" | "voice";

export interface SettingSpec {
  key: string;
  type: "boolean" | "integer" | "number" | "string" | "array" | "object" | "any";
  default: unknown;
  scope: "global" | "character";
  min: number | null;
  max: number | null;
  choices: unknown[];
  label_key: string;
  help_key: string;
  group: SettingGroup;
  requires: string[];
  apply_mode: "live" | "next_use" | "restart";
  sensitive: boolean;
}

export interface SettingsWriteResult {
  key: string;
  value?: unknown;
  apply_mode?: "live" | "next_use" | "restart";
  configured?: boolean;
  revision?: number;
  generation?: number;
}

export interface SettingsReadSnapshot {
  values: Record<string, unknown>;
  revision: number;
  generation: number;
}

export interface SettingsClient {
  catalog(): Promise<SettingSpec[]>;
  search(query: string, limit?: number): Promise<SettingSpec[]>;
  get(keys: string[], characterId?: string): Promise<Record<string, unknown>>;
  getSnapshot?(keys: string[], characterId?: string): Promise<SettingsReadSnapshot>;
  set(key: string, value: unknown, characterId?: string): Promise<SettingsWriteResult>;
  setSecret(secretKey: "tavily_api_key" | "provider_api_key", providerId: string | undefined, value: string): Promise<SettingsWriteResult>;
  reset(input: { key?: string; group?: string; characterId?: string }): Promise<{ reset: string[] }>;
  export(): Promise<unknown>;
  import(document: unknown): Promise<{ imported_keys: string[]; revision: number; warnings: string[] }>;
}

const GROUPS: Array<{ id: SettingGroup | "help"; en: string; fa: string }> = [
  { id: "appearance", en: "Appearance", fa: "ظاهر" },
  { id: "assistant", en: "Assistant / AI", fa: "دستیار و هوش مصنوعی" },
  { id: "characters", en: "Characters", fa: "شخصیت‌ها" },
  { id: "connections", en: "Keys", fa: "کلیدها" },
  { id: "eye", en: "Eye / Vision", fa: "چشم و بینایی" },
  { id: "news", en: "News", fa: "خبرها" },
  { id: "preferences", en: "Preferences", fa: "ترجیحات" },
  { id: "skills", en: "Skills", fa: "مهارت‌ها" },
  { id: "help", en: "Help / About", fa: "راهنما و درباره" }
];

const FIELD_LABELS: Record<string, [string, string]> = {
  "appearance.brightness": ["روشنایی", "Brightness"],
  "appearance.glow": ["درخشش نئون", "Neon glow"],
  "appearance.transparency": ["شفافیت", "Transparency"],
  "appearance.background_color": ["رنگ پس‌زمینه", "Background color"],
  window_effect: ["جلوه پنجره", "Window effect"],
  "appearance.glass_tier": ["کیفیت شیشه", "Glass quality tier"],
  ui_high_contrast: ["کنتراست بالا", "High contrast"],
  ui_reduce_transparency: ["کاهش شفافیت", "Reduce transparency"],
  ui_reduce_motion: ["کاهش حرکت", "Reduce motion"],
  ui_font_scale: ["اندازه متن", "Text scale"],
  desktop_pointer_tolerance_px: ["آستانه تشخیص دخالت کاربر (پیکسل)", "Pointer takeover threshold (px)"],
  active_character_id: ["شخصیت فعال", "Active character"],
  google_api_key: ["کلید API گوگل / Gemini", "Google / Gemini API key"],
  temperature: ["خلاقیت پاسخ", "Response temperature"],
  assistant_name: ["نام دستیار", "Assistant name"],
  model: ["مدل پیش‌فرض", "Default model"],
  web_search: ["جست‌وجوی وب", "Web search"],
  image_search: ["جست‌وجوی تصویر", "Image search"],
  news_feed_enabled: ["فعال‌سازی خبرها", "Enable news feed"],
  news_feed_interval_hours: ["فاصله به‌روزرسانی (ساعت)", "Refresh interval (hours)"],
  desktop_vision_enabled: ["فعال‌سازی بینایی دسکتاپ", "Enable desktop vision"],
  eye_mode_profile: ["پروفایل Eye Mode", "Eye Mode profile"],
  start_with_windows: ["اجرا با ویندوز", "Start with Windows"],
  always_on_top: ["همیشه روی پنجره‌ها", "Always on top"],
  minimize_to_tray: ["کوچک‌سازی در System Tray", "Minimize to tray"],
  close_to_tray: ["بستن به System Tray", "Close to tray"]
};

function fieldLabel(spec: SettingSpec, fa: boolean): string {
  const known = FIELD_LABELS[spec.key];
  return known ? known[fa ? 0 : 1] : spec.key.split(".").map(part => part.replaceAll("_", " ")).join(" · ");
}

function settingInputDirection(key: string): "ltr" | "auto" {
  return /(?:^|[._])(?:id|key|url|uri|path|dir|model|provider|engine|backend|device|voice|token|endpoint|command|file|folder|host|port)(?:$|[._])/i.test(key)
    ? "ltr"
    : "auto";
}

function groupLabel(group: string, fa: boolean): string {
  const match = GROUPS.find(item => item.id === group);
  return match ? (fa ? match.fa : match.en) : group;
}

function applyLabel(mode: SettingSpec["apply_mode"], fa: boolean): string {
  if (mode === "restart") return fa ? "پس از راه‌اندازی مجدد" : "After restart";
  if (mode === "next_use") return fa ? "در استفاده بعدی" : "On next use";
  return fa ? "فوری" : "Live";
}

function parseValue(spec: SettingSpec, raw: string): unknown {
  if (spec.type === "integer") return Number.parseInt(raw, 10);
  if (spec.type === "number") return Number(raw);
  if (spec.type === "boolean") return raw === "true";
  return raw;
}

const SETTINGS_READ_BATCH_SIZE = 64;

async function readSettingsInBatches(
  client: SettingsClient,
  specs: SettingSpec[],
  characterId?: string
): Promise<SettingsReadSnapshot> {
  const keys = specs.filter(spec => !spec.sensitive).map(spec => spec.key);
  for (let attempt = 0; attempt < 3; attempt += 1) {
    const values: Record<string, unknown> = {};
    let generation: number | undefined;
    let revision: number | undefined;
    let changedDuringRead = false;
    for (let offset = 0; offset < keys.length; offset += SETTINGS_READ_BATCH_SIZE) {
      const batchKeys = keys.slice(offset, offset + SETTINGS_READ_BATCH_SIZE);
      const snapshot = client.getSnapshot
        ? await client.getSnapshot(batchKeys, characterId)
        : { values: await client.get(batchKeys, characterId), generation: 0, revision: 0 };
      if (generation !== undefined && snapshot.generation !== generation) {
        changedDuringRead = true;
        break;
      }
      generation = snapshot.generation;
      revision = snapshot.revision;
      Object.assign(values, snapshot.values);
    }
    if (!changedDuringRead) {
      return { values, generation: generation ?? 0, revision: revision ?? 0 };
    }
  }
  throw new Error("Settings changed while reading; retry the request.");
}

function secretTarget(key: string): { secretKey: "tavily_api_key" | "provider_api_key"; providerId?: string } | null {
  if (key === "tavily_api_key") return { secretKey: "tavily_api_key" };
  if (key === "google_api_key") return { secretKey: "provider_api_key", providerId: "google" };
  const match = /^providers\.([a-zA-Z0-9_-]+)\.api_key$/.exec(key);
  return match ? { secretKey: "provider_api_key", providerId: match[1] } : null;
}

function CharacterVoiceEditor({
  value, fa, disabled, onSave
}: {
  value: unknown;
  fa: boolean;
  disabled: boolean;
  onSave: (value: unknown) => Promise<void>;
}) {
  const voice = value && typeof value === "object" && !Array.isArray(value)
    ? value as Record<string, unknown> : {};
  const [rate, setRate] = useState(String(voice.voice_rate ?? 0));
  const [volume, setVolume] = useState(String(voice.voice_volume ?? 0.9));
  useEffect(() => {
    setRate(String(voice.voice_rate ?? 0));
    setVolume(String(voice.voice_volume ?? 0.9));
  }, [value]);
  const parsedRate = Number(rate);
  const parsedVolume = Number(volume);
  const valid = Number.isInteger(parsedRate) && parsedRate >= -30 && parsedRate <= 30
    && Number.isFinite(parsedVolume) && parsedVolume >= 0 && parsedVolume <= 1;
  return <div className="kira-setting-row kira-setting-row--stacked">
    <strong>{fa ? "پروفایل صدای شخصیت" : "Character voice profile"}</strong>
    <div className="kira-domain-two-col">
      <label className="kira-setting-row__label">
        <span>{fa ? "سرعت گفتار" : "Speech rate"} ({rate})</span>
        <GlassField type="number" min={-30} max={30} step={1} value={rate} disabled={disabled} dir="ltr"
          onChange={event => setRate(event.target.value)} />
      </label>
      <label className="kira-setting-row__label">
        <span>{fa ? "بلندی صدا" : "Voice volume"} ({volume})</span>
        <GlassField type="number" min={0} max={1} step={0.05} value={volume} disabled={disabled} dir="ltr"
          onChange={event => setVolume(event.target.value)} />
      </label>
    </div>
    <div className="kira-setting-row__actions">
      <small>{fa ? "محدوده مجاز: سرعت ‎−۳۰ تا ۳۰، بلندی ۰ تا ۱" : "Allowed range: rate −30 to 30, volume 0 to 1"}</small>
      <GlassButton disabled={disabled || !valid} onClick={() => void onSave({
        voice_rate: parsedRate, voice_volume: parsedVolume
      })}>{fa ? "ذخیره صدا" : "Save voice"}</GlassButton>
    </div>
  </div>;
}

function CharacterResourcesEditor({
  value, fa, disabled, onSave
}: {
  value: unknown;
  fa: boolean;
  disabled: boolean;
  onSave: (value: unknown) => Promise<void>;
}) {
  const resources = value && typeof value === "object" && !Array.isArray(value)
    ? value as Record<string, unknown> : {};
  const [skills, setSkills] = useState("");
  const [mcp, setMcp] = useState("");
  const [connectors, setConnectors] = useState("");
  useEffect(() => {
    const current = value && typeof value === "object" && !Array.isArray(value)
      ? value as Record<string, unknown> : {};
    const asLines = (entry: unknown) => Array.isArray(entry) ? entry.filter(item => typeof item === "string").join("\n") : "";
    setSkills(asLines(current.skills));
    setMcp(asLines(current.mcp));
    setConnectors(asLines(current.connectors));
  }, [value]);
  const parseItems = (source: string) => [...new Set(source.split(/[\n,;]+/).map(item => item.trim()).filter(Boolean))]
    .slice(0, 30).map(item => item.slice(0, 120));
  return <div className="kira-setting-row kira-setting-row--stacked">
    <strong>{fa ? "منابع اختصاصی شخصیت" : "Character-specific resources"}</strong>
    <label className="kira-setting-row__label">
      <span>{fa ? "مهارت‌ها (هر مورد در یک خط)" : "Skills (one item per line)"}</span>
      <textarea rows={3} value={skills} disabled={disabled} dir="ltr" onChange={event => setSkills(event.target.value)} />
    </label>
    <label className="kira-setting-row__label">
      <span>MCP</span>
      <textarea rows={3} value={mcp} disabled={disabled} dir="ltr" onChange={event => setMcp(event.target.value)} />
    </label>
    <label className="kira-setting-row__label">
      <span>{fa ? "اتصال‌ها" : "Connectors"}</span>
      <textarea rows={3} value={connectors} disabled={disabled} dir="ltr" onChange={event => setConnectors(event.target.value)} />
    </label>
    <div className="kira-setting-row__actions">
      <small>{fa ? "حداکثر ۳۰ مورد برای هر دسته، هر مورد حداکثر ۱۲۰ نویسه" : "Up to 30 entries per group; 120 characters per entry"}</small>
      <GlassButton disabled={disabled} onClick={() => void onSave({
        ...resources,
        skills: parseItems(skills),
        mcp: parseItems(mcp),
        connectors: parseItems(connectors)
      })}>{fa ? "ذخیره منابع" : "Save resources"}</GlassButton>
    </div>
  </div>;
}

function NewsRegionEditor({
  value, fa, disabled, onSave
}: {
  value: unknown;
  fa: boolean;
  disabled: boolean;
  onSave: (value: unknown) => Promise<void>;
}) {
  const initial = value && typeof value === "object" && !Array.isArray(value)
    ? value as Record<string, unknown> : {};
  const [city, setCity] = useState(String(initial.city ?? ""));
  const [country, setCountry] = useState(String(initial.country ?? ""));
  const [confirmed, setConfirmed] = useState(initial.confirmed === true);
  useEffect(() => {
    const current = value && typeof value === "object" && !Array.isArray(value)
      ? value as Record<string, unknown> : {};
    setCity(String(current.city ?? ""));
    setCountry(String(current.country ?? ""));
    setConfirmed(current.confirmed === true);
  }, [value]);
  const save = () => void onSave({
    city: city.trim(),
    country: country.trim(),
    confirmed,
    source: confirmed ? "user_confirmed" : "",
    confirmed_at: confirmed ? new Date().toISOString() : ""
  });
  return <div className="kira-setting-row kira-setting-row--stacked">
    <strong>{fa ? "منطقه سلامت محلی میکا" : "Mika local health region"}</strong>
    <div className="kira-domain-two-col">
      <label className="kira-setting-row__label">
        <span>{fa ? "شهر" : "City"}</span>
        <GlassField value={city} disabled={disabled} dir="auto" onChange={event => {
          setCity(event.target.value); setConfirmed(false);
        }} />
      </label>
      <label className="kira-setting-row__label">
        <span>{fa ? "کشور" : "Country"}</span>
        <GlassField value={country} disabled={disabled} dir="auto" onChange={event => {
          setCountry(event.target.value); setConfirmed(false);
        }} />
      </label>
    </div>
    <GlassSwitch checked={confirmed} disabled={disabled || !city.trim() || !country.trim()}
      label={fa ? "این منطقه را برای هشدارهای محلی تأیید می‌کنم" : "I confirm this region for local alerts"}
      onChange={setConfirmed} />
    <div className="kira-setting-row__actions">
      <small>{fa ? "تا زمانی که منطقه را تأیید نکنی، هشدار محلی فعال نمی‌شود." : "Local alerts stay off until you explicitly confirm this region."}</small>
      <GlassButton disabled={disabled || !city.trim() || !country.trim()} onClick={save}>
        {fa ? "ذخیره منطقه" : "Save region"}
      </GlassButton>
    </div>
  </div>;
}

function StringArrayEditor({
  value, label, fa, disabled, onSave
}: {
  value: string[];
  label: string;
  fa: boolean;
  disabled: boolean;
  onSave: (value: unknown) => Promise<void>;
}) {
  const [draft, setDraft] = useState("");
  const items = value.filter(item => typeof item === "string");
  const commit = (next: string[]) => void onSave(next);
  const add = () => {
    const item = draft.trim();
    if (!item || items.includes(item)) return;
    commit([...items, item]);
    setDraft("");
  };
  const move = (index: number, delta: number) => {
    const target = index + delta;
    if (target < 0 || target >= items.length) return;
    const next = [...items];
    [next[index], next[target]] = [next[target], next[index]];
    commit(next);
  };
  return <div className="kira-setting-array">
    <strong>{label}</strong>
    <div className="kira-setting-array__add">
      <GlassField value={draft} disabled={disabled}
        aria-label={fa ? "مقدار جدید" : "New value"}
        placeholder={fa ? "مقدار جدید..." : "Add a value..."}
        onChange={event => setDraft(event.target.value)}
        onKeyDown={event => { if (event.key === "Enter") { event.preventDefault(); add(); } }} />
      <GlassButton disabled={disabled || !draft.trim()} onClick={add}>{fa ? "افزودن" : "Add"}</GlassButton>
    </div>
    {items.map((item, index) => <div className="kira-setting-array__item" key={item + "-" + index}>
      <span>{item}</span>
      <div>
        <GlassButton disabled={disabled || index === 0} onClick={() => move(index, -1)}>↑</GlassButton>
        <GlassButton disabled={disabled || index === items.length - 1} onClick={() => move(index, 1)}>↓</GlassButton>
        <GlassButton disabled={disabled} onClick={() => commit(items.filter((_, itemIndex) => itemIndex !== index))}>
          {fa ? "حذف" : "Remove"}
        </GlassButton>
      </div>
    </div>)}
  </div>;
}

function StructuredValueEditor({
  value, spec, fa, disabled, onSave
}: {
  value: unknown;
  spec: SettingSpec;
  fa: boolean;
  disabled: boolean;
  onSave: (value: unknown) => Promise<void>;
}) {
  const serialized = JSON.stringify(value ?? (spec.type === "array" ? [] : {}), null, 2);
  const [draft, setDraft] = useState(serialized);
  const [error, setError] = useState("");
  useEffect(() => {
    setDraft(serialized);
    setError("");
  }, [serialized]);
  const save = async () => {
    try {
      if (draft.length > 24000) throw new Error(fa ? "حجم داده بیش از حد مجاز است." : "Structured value is too large.");
      const parsed: unknown = JSON.parse(draft);
      if (spec.type === "array" && !Array.isArray(parsed)) {
        throw new Error(fa ? "مقدار باید آرایه باشد." : "Value must be an array.");
      }
      if ((spec.type === "object" || spec.type === "any") &&
          (!parsed || typeof parsed !== "object" || Array.isArray(parsed))) {
        throw new Error(fa ? "مقدار باید یک شیء JSON باشد." : "Value must be a JSON object.");
      }
      await onSave(parsed);
      setError("");
    } catch (reason) {
      setError(reason instanceof Error ? reason.message : String(reason));
    }
  };
  return <div className="kira-setting-structure">
    <strong>{fieldLabel(spec, fa)}</strong>
    <textarea value={draft} disabled={disabled} rows={7} spellCheck={false} dir="ltr"
      aria-label={fieldLabel(spec, fa)}
      onChange={event => setDraft(event.target.value)} />
    <div className="kira-setting-row__actions">
      <small>{applyLabel(spec.apply_mode, fa)}</small>
      <GlassButton disabled={disabled || draft === serialized} onClick={() => void save()}>
        {fa ? "ذخیره ساختار" : "Save structure"}
      </GlassButton>
    </div>
    {error && <small className="kira-settings__error" role="alert">{error}</small>}
  </div>;
}

function SettingEditor({
  spec, value, fa, disabled, onSave, onSaveSecret
}: {
  spec: SettingSpec;
  value: unknown;
  fa: boolean;
  disabled: boolean;
  onSave: (value: unknown) => Promise<void>;
  onSaveSecret: (value: string) => Promise<void>;
}) {
  const [draft, setDraft] = useState(String(value ?? ""));
  const [secretDraft, setSecretDraft] = useState("");
  useEffect(() => setDraft(String(value ?? "")), [value]);

  if (spec.key === "active_character_id") {
    return <div className="kira-setting-row">
      <strong>{fieldLabel(spec, fa)}</strong>
      <code>{String(value ?? spec.default)}</code>
      <small>{fa ? "این مقدار فقط از انتخابگر شخصیت تغییر می‌کند." : "This value is controlled by the character selector."}</small>
    </div>;
  }

  if (spec.key === "tavily_api_key") {
    return <div className="kira-setting-row">
      <strong>{fieldLabel(spec, fa)}</strong>
      <small>{fa
        ? "در نسخه فعلی مصرف‌کننده Production برای این کلید وجود ندارد؛ تا زمان اتصال Tavily، این ورودی غیرفعال است."
        : "No production consumer is connected to this key in the current build; this field remains disabled until Tavily integration is implemented."}</small>
    </div>;
  }

  if (spec.sensitive) {
    return <div className="kira-setting-row">
      <div className="kira-setting-row__heading">
        <strong>{fieldLabel(spec, fa)}</strong>
        <span>{spec.key === "google_api_key"
          ? (fa
            ? "کلید Gemini در Windows Credential Manager و برای کاربر فعلی ذخیره می‌شود؛ در خروجی تنظیمات قرار نمی‌گیرد."
            : "The Gemini key is stored in Windows Credential Manager for the current user and is excluded from settings exports.")
          : (fa
            ? "مقدار فقط هنگام ذخیره ارسال می‌شود و در خروجی تنظیمات قرار نمی‌گیرد."
            : "The value is only sent when saved and is excluded from settings exports.")}</span>
      </div>
      <div className="kira-setting-row__secret">
        <GlassField type="password" autoComplete="new-password" value={secretDraft}
          aria-label={fieldLabel(spec, fa)} placeholder={fa ? "کلید جدید (خالی = بدون تغییر)" : "New key (blank = unchanged)"}
          disabled={disabled} onChange={event => setSecretDraft(event.target.value)} />
        <GlassButton disabled={disabled || !secretDraft} onClick={async () => {
          const value = secretDraft;
          // Clear immediately: a failed vault/IPC request must not leave the
          // credential resident in React state while the page remains open.
          setSecretDraft("");
          try {
            await onSaveSecret(value);
          } catch {
            // The parent already reports the failure; never retain the secret for implicit retry.
          }
        }}>{fa ? "ذخیره امن" : "Save securely"}</GlassButton>
        <GlassButton disabled={disabled || !secretDraft} onClick={() => setSecretDraft("")}>
          {fa ? "پاک‌کردن ورودی" : "Clear input"}
        </GlassButton>
      </div>
    </div>;
  }

  if (spec.type === "boolean") {
    return <div className="kira-setting-row">
      <GlassSwitch checked={Boolean(value)} disabled={disabled}
        label={fieldLabel(spec, fa)} onChange={next => void onSave(next)} />
      <small>{applyLabel(spec.apply_mode, fa)}</small>
    </div>;
  }

  if (spec.choices.length) {
    const options = spec.choices.map(choice => ({ value: String(choice), label: String(choice) }));
    return <div className="kira-setting-row">
      <GlassSelect value={String(value ?? "")} options={options} disabled={disabled}
        label={fieldLabel(spec, fa)} dir={settingInputDirection(spec.key)}
        onChange={next => void onSave(parseValue(spec, next))} />
      <small>{applyLabel(spec.apply_mode, fa)}</small>
    </div>;
  }

  if ((spec.type === "integer" || spec.type === "number") && spec.min !== null && spec.max !== null) {
    return <div className="kira-setting-row">
      <GlassSlider value={Number(draft || value || spec.default)} min={spec.min} max={spec.max}
        step={spec.type === "integer" ? 1 : 0.01} disabled={disabled}
        label={fieldLabel(spec, fa) + ": " + (draft || String(value ?? spec.default))}
        onChange={next => setDraft(String(next))} />
      <div className="kira-setting-row__actions">
        <small>{applyLabel(spec.apply_mode, fa)}</small>
        <GlassButton disabled={disabled || Number(draft) === Number(value)} onClick={() => void onSave(parseValue(spec, draft))}>
          {fa ? "اعمال" : "Apply"}
        </GlassButton>
      </div>
    </div>;
  }

  if (spec.type === "integer" || spec.type === "number") {
    return <div className="kira-setting-row">
      <label className="kira-setting-row__label">
        <strong>{fieldLabel(spec, fa)}</strong>
        <GlassField type="number" step={spec.type === "integer" ? 1 : "any"}
          min={spec.min ?? undefined} max={spec.max ?? undefined}
          value={draft} disabled={disabled} aria-label={fieldLabel(spec, fa)} dir={settingInputDirection(spec.key)}
          onChange={event => setDraft(event.target.value)}
          onBlur={() => {
            const parsed = parseValue(spec, draft);
            if (draft.trim() && Number.isFinite(Number(parsed)) && parsed !== value) void onSave(parsed);
          }}
          onKeyDown={event => { if (event.key === "Enter") event.currentTarget.blur(); }} />
      </label>
      <small>{applyLabel(spec.apply_mode, fa)}</small>
    </div>;
  }

  if (spec.type === "string") {
    return <div className="kira-setting-row">
      <label className="kira-setting-row__label">
        <strong>{fieldLabel(spec, fa)}</strong>
        <GlassField value={draft} disabled={disabled} aria-label={fieldLabel(spec, fa)}
          onChange={event => setDraft(event.target.value)}
          onBlur={() => { if (draft !== String(value ?? "")) void onSave(draft); }}
          onKeyDown={event => { if (event.key === "Enter") event.currentTarget.blur(); }} />
      </label>
      <small>{applyLabel(spec.apply_mode, fa)}</small>
    </div>;
  }

  if (spec.key === "character_voice") {
    return <CharacterVoiceEditor value={value} fa={fa} disabled={disabled} onSave={onSave} />;
  }

  if (spec.key === "character_resources") {
    return <CharacterResourcesEditor value={value} fa={fa} disabled={disabled} onSave={onSave} />;
  }

  if (spec.key === "news_health_region") {
    return <NewsRegionEditor value={value} fa={fa} disabled={disabled} onSave={onSave} />;
  }

  if (spec.type === "array" && Array.isArray(value) && value.every(item => typeof item === "string")) {
    return <div className="kira-setting-row kira-setting-row--stacked">
      <StringArrayEditor value={value as string[]} label={fieldLabel(spec, fa)} fa={fa}
        disabled={disabled} onSave={onSave} />
      <small>{applyLabel(spec.apply_mode, fa)}</small>
    </div>;
  }

  if (spec.type === "array" || spec.type === "object" || spec.type === "any") {
    return <div className="kira-setting-row kira-setting-row--stacked">
      <StructuredValueEditor value={value ?? spec.default} spec={spec} fa={fa}
        disabled={disabled} onSave={onSave} />
    </div>;
  }

  return <div className="kira-setting-row">
    <strong>{fieldLabel(spec, fa)}</strong>
    <pre className="kira-setting-row__readonly">{JSON.stringify(value ?? spec.default, null, 2)}</pre>
  </div>;
}

export interface SettingsWorkspaceProps {
  client: SettingsClient;
  characterId?: string;
  initialGroup?: SettingGroup | "help";
  visibleGroups?: Array<SettingGroup | "help">;
  domainClient?: SettingsDomainClient;
}

export function SettingsWorkspace({
  client, characterId, initialGroup = "appearance", visibleGroups, domainClient
}: SettingsWorkspaceProps) {
  const { locale, direction, setLocale, setHighContrast, setReduceTransparency, setReduceMotion, setFontScale } = useI18n();
  const fa = locale === "fa";
  const [selectedCharacterId, setSelectedCharacterId] = useState(characterId);
  useEffect(() => setSelectedCharacterId(characterId), [characterId]);
  const [catalog, setCatalog] = useState<SettingSpec[]>([]);
  const [values, setValues] = useState<Record<string, unknown>>({});
  const [group, setGroup] = useState<SettingGroup | "help">(initialGroup);
  const [query, setQuery] = useState("");
  const [busy, setBusy] = useState(false);
  const [status, setStatus] = useState("");
  const [loadError, setLoadError] = useState("");
  const importInputRef = useRef<HTMLInputElement>(null);
  const latestGeneration = useRef(0);
  const latestLoadRequest = useRef(0);
  const availableGroups = useMemo(
    () => visibleGroups ? GROUPS.filter(item => visibleGroups.includes(item.id)) : GROUPS,
    [visibleGroups]
  );

  const loadCatalog = useCallback(async () => {
    setLoadError("");
    try {
      setCatalog(await client.catalog());
    } catch (error) {
      setLoadError(error instanceof Error ? error.message : String(error));
    }
  }, [client]);

  const loadValues = useCallback(async (specs: SettingSpec[]) => {
    const requestId = ++latestLoadRequest.current;
    if (!specs.some(spec => !spec.sensitive)) {
      setValues({});
      return true;
    }
    const snapshot = await readSettingsInBatches(client, specs, selectedCharacterId);
    if (!shouldApplySettingsSnapshot(
      requestId,
      latestLoadRequest.current,
      snapshot.generation,
      latestGeneration.current
    )) return false;
    latestGeneration.current = snapshot.generation;
    setValues(snapshot.values);
    return true;
  }, [client, selectedCharacterId]);

  useEffect(() => {
    const receiveSettingsChange = (event: Event) => {
      const change = (event as CustomEvent).detail;
      const key = change?.payload?.key;
      if (typeof key !== "string") return;
      const eventCharacterId = change?.character_id;
      if (typeof eventCharacterId === "string" && eventCharacterId !== selectedCharacterId) return;
      const eventGeneration = change?.payload?.generation ?? change?.generation;
      if (Number.isSafeInteger(eventGeneration) && eventGeneration >= latestGeneration.current) {
        latestGeneration.current = eventGeneration;
      }
      const spec = catalog.find(item => item.key === key && item.group === group);
      if (!spec || spec.sensitive) return;
      void loadValues([spec]).catch(error => {
        setLoadError(error instanceof Error ? error.message : String(error));
      });
    };
    window.addEventListener("kira-settings-changed", receiveSettingsChange);
    return () => window.removeEventListener("kira-settings-changed", receiveSettingsChange);
  }, [catalog, group, selectedCharacterId, loadValues]);

  useEffect(() => { void loadCatalog(); }, [loadCatalog]);


  const visibleSpecs = useMemo(() => {
    const normalized = query.trim().toLocaleLowerCase();
    return catalog.filter(spec => {
      const providerManaged = group === "connections" && /^providers\.[^.]+\.(enabled|base_url)$/.test(spec.key);
      const googleKeyManaged = group === "connections" && spec.key === "google_api_key";
      const otherSecretManaged = group === "connections" && spec.sensitive && spec.key !== "google_api_key";
      const visionManaged = group === "eye" && new Set([
        "desktop_vision_enabled", "eye_mode_profile", "vision_mode", "desktop_vision_monitor_id",
        "eye_live_min_interval_seconds", "eye_live_max_frames_per_minute"
      ]).has(spec.key);
      if (spec.group !== group || providerManaged || visionManaged || googleKeyManaged || otherSecretManaged) return false;
      return !normalized || [fieldLabel(spec, fa), spec.key, spec.group].join(" ").toLocaleLowerCase().includes(normalized);
    });
  }, [catalog, group, query, fa]);

  useEffect(() => {
    if (group === "help" || catalog.length === 0) return;
    let active = true;
    const readable = catalog.filter(spec => spec.group === group);
    setBusy(true);
    void loadValues(readable).then(applied => {
      if (active && applied) setBusy(false);
    }).catch(error => {
      if (active) {
        setLoadError(error instanceof Error ? error.message : String(error));
        setBusy(false);
      }
    });
    return () => { active = false; };
  }, [catalog, group, loadValues]);


  useEffect(() => {
    if (values.ui_high_contrast !== undefined) setHighContrast(Boolean(values.ui_high_contrast));
    if (values.ui_reduce_transparency !== undefined) setReduceTransparency(Boolean(values.ui_reduce_transparency));
    if (values.ui_reduce_motion !== undefined) setReduceMotion(Boolean(values.ui_reduce_motion));
    if (values.ui_font_scale !== undefined) setFontScale(Number(values.ui_font_scale) as FontScale);
  }, [values, setHighContrast, setReduceTransparency, setReduceMotion, setFontScale]);

  const saveValue = useCallback(async (key: string, value: unknown) => {
    setBusy(true);
    setStatus("");
    try {
      const providerMatch = /^providers\.([a-zA-Z0-9_-]+)\.(.+)$/.exec(key);
      const runtimeProviderField = providerMatch && ["enabled", "base_url", "label"].includes(providerMatch[2]);
      const result = runtimeProviderField && providerMatch && domainClient
        ? await domainClient.call("providers.update_provider", {
            provider_id: providerMatch[1], changes: { [providerMatch[2]]: value }
          })
        : await client.set(key, value, selectedCharacterId);
      const generation = (result as SettingsWriteResult | null)?.generation;
      if (Number.isSafeInteger(generation) && generation! >= latestGeneration.current) {
        latestGeneration.current = generation!;
      }
      latestLoadRequest.current += 1;
      setValues(current => ({ ...current, [key]: value }));
      if (key === "ui_lang" && (value === "fa" || value === "en")) setLocale(value);
      const spec = catalog.find(item => item.key === key);
      const applyMode = (result as SettingsWriteResult | null)?.apply_mode ?? (runtimeProviderField ? "next_use" : "live");
      setStatus((spec ? fieldLabel(spec, fa) : key) + " · " + applyLabel(applyMode, fa));
    } catch (error) {
      setStatus(error instanceof Error ? error.message : String(error));
    } finally {
      setBusy(false);
    }
  }, [client, domainClient, selectedCharacterId, catalog, fa, setLocale]);

  const saveSecret = useCallback(async (key: string, value: string) => {
    const target = secretTarget(key);
    if (!target) throw new Error("Unsupported secret setting.");
    setBusy(true);
    setStatus("");
    try {
      const result = await client.setSecret(target.secretKey, target.providerId, value);
      if (Number.isSafeInteger(result.generation) && result.generation! >= latestGeneration.current) {
        latestGeneration.current = result.generation!;
      }
      latestLoadRequest.current += 1;
      setStatus(fa ? "کلید به‌صورت امن ذخیره شد." : "Credential saved securely.");
    } catch (error) {
      setStatus(error instanceof Error ? error.message : String(error));
      throw error;
    } finally {
      setBusy(false);
    }
  }, [client, fa]);

  const resetGroup = async () => {
    setBusy(true);
    setStatus("");
    try {
      await client.reset({ group, characterId: selectedCharacterId });
      await loadValues(catalog.filter(spec => spec.group === group));
      setStatus(fa ? "تنظیمات این بخش بازنشانی شد." : "Section settings were reset.");
    } catch (error) {
      setStatus(error instanceof Error ? error.message : String(error));
    } finally {
      setBusy(false);
    }
  };

  const exportSettings = async () => {
    setBusy(true);
    setStatus("");
    try {
      const payload = await client.export();
      const blob = new Blob([JSON.stringify(payload, null, 2)], { type: "application/json" });
      const objectUrl = URL.createObjectURL(blob);
      const anchor = document.createElement("a");
      anchor.href = objectUrl;
      anchor.download = "kira-settings.json";
      anchor.click();
      URL.revokeObjectURL(objectUrl);
      setStatus(fa ? "خروجی تنظیمات آماده شد؛ اطلاعات محرمانه حذف شده‌اند." : "Settings exported without credentials.");
    } catch (error) {
      setStatus(error instanceof Error ? error.message : String(error));
    } finally {
      setBusy(false);
    }
  };

  const importSettings = async (event: ChangeEvent<HTMLInputElement>) => {
    const input = event.currentTarget;
    const file = input.files?.[0];
    input.value = "";
    if (!file) return;
    if (file.size > 2 * 1024 * 1024) {
      setStatus(fa ? "حجم فایل تنظیمات نباید بیشتر از ۲ مگابایت باشد." : "Settings file must be 2 MB or smaller.");
      return;
    }
    if (!window.confirm(fa
      ? "تنظیمات موجود با فایل انتخاب‌شده جایگزین می‌شوند. کلیدهای API از فایل وارد نمی‌شوند. ادامه می‌دهید؟"
      : "Current settings may be replaced by this file. API credentials are never imported. Continue?")) return;
    setBusy(true);
    setStatus("");
    try {
      const document: unknown = JSON.parse(await file.text());
      const result = await client.import(document);
      await loadValues(catalog);
      const warningText = result.warnings.length
        ? (fa ? " هشدارها: " : " Warnings: ") + result.warnings.join("; ")
        : "";
      setStatus((fa
        ? `تنظیمات وارد شد: ${result.imported_keys.length} مورد.`
        : `Settings imported: ${result.imported_keys.length} entries.`) + warningText);
    } catch (error) {
      setStatus(error instanceof Error ? error.message : String(error));
    } finally {
      setBusy(false);
    }
  };

  const tabs = availableGroups.map(item => ({ id: item.id, label: fa ? item.fa : item.en }));
  const style = { "--kira-settings-direction": direction } as CSSProperties;

  return <section className="kira-settings" dir={direction} style={style}>
    <header className="kira-settings__header" hidden={group === "connections"}>
      <div>
        <span className="kira-settings__eyebrow">KIRA · SETTINGS</span>
        <h1>{fa ? "تنظیمات کیرا" : "Kira settings"}</h1>
      </div>
      <div className="kira-settings__toolbar" hidden={group === "connections"}>
        <GlassField value={query} aria-label={fa ? "جست‌وجوی تنظیمات" : "Search settings"} dir="auto"
          placeholder={fa ? "جست‌وجو..." : "Search settings..."}
          onChange={(event: ChangeEvent<HTMLInputElement>) => setQuery(event.target.value)} />
        <input ref={importInputRef} type="file" accept=".json,application/json" hidden onChange={event => void importSettings(event)} />
        <GlassButton disabled={busy} onClick={() => importInputRef.current?.click()}>{fa ? "ورودی" : "Import"}</GlassButton>
        <GlassButton disabled={busy} onClick={() => void exportSettings()}>{fa ? "خروجی" : "Export"}</GlassButton>
      </div>
    </header>

    <GlassTabs label={fa ? "بخش‌های تنظیمات" : "Settings sections"} value={group}
      onChange={next => setGroup(next as SettingGroup | "help")}
      items={tabs} />

    {group === "help" ? <>
      <GlassPanel className="kira-settings__panel">
        <h2>{fa ? "راهنما و درباره" : "Help & About"}</h2>
        <p>{fa ? "تنظیمات هر صفحه به‌صورت بخش‌بندی‌شده ذخیره می‌شوند. کلیدهای API در خروجی قرار نمی‌گیرند." : "Settings are organized by section. API credentials are never included in settings exports."}</p>
      </GlassPanel>
      {domainClient && <DomainSettingsPanel group="help" client={domainClient}
        characterId={selectedCharacterId} values={values} fa={fa} />}
    </> : group === "connections" ? (domainClient && <DomainSettingsPanel group={group} client={domainClient}
      characterId={selectedCharacterId} values={values} fa={fa} />) : <GlassPanel className="kira-settings__panel">
      <div className="kira-settings__section-heading">
        <h2>{groupLabel(group, fa)}</h2>
        <GlassButton disabled={busy || !catalog.some(spec => spec.group === group)} onClick={() => void resetGroup()}>
          {fa ? "بازنشانی بخش" : "Reset section"}
        </GlassButton>
      </div>
      {loadError && <p className="kira-settings__error" role="alert">{loadError}</p>}
      {busy && <p className="kira-settings__status" role="status">{fa ? "در حال پردازش..." : "Working..."}</p>}
      {!busy && visibleSpecs.length === 0 && <p>{fa ? "تنظیمی برای این جست‌وجو پیدا نشد." : "No settings match this search."}</p>}
      {domainClient && <DomainSettingsPanel group={group} client={domainClient}
        characterId={selectedCharacterId} values={values} fa={fa}
        onCharacterChange={setSelectedCharacterId} />}
      <div className="kira-settings__list">
        {visibleSpecs.map(spec => <SettingEditor key={spec.key} spec={spec}
          value={spec.sensitive ? "" : values[spec.key] ?? spec.default}
          fa={fa} disabled={busy}
          onSave={value => saveValue(spec.key, value)}
          onSaveSecret={value => saveSecret(spec.key, value)} />)}
      </div>
    </GlassPanel>}
    {status && <p className="kira-settings__status" role="status">{status}</p>}
  </section>;
}

type SettingsPageProps = Omit<SettingsWorkspaceProps, "initialGroup" | "visibleGroups">;

export function AppearanceSettingsPage(props: SettingsPageProps) {
  return <SettingsWorkspace {...props} initialGroup="appearance" visibleGroups={["appearance"]} />;
}

export function AssistantSettingsPage(props: SettingsPageProps) {
  return <SettingsWorkspace {...props} initialGroup="assistant" visibleGroups={["assistant"]} />;
}

export function CharactersSettingsPage(props: SettingsPageProps) {
  return <SettingsWorkspace {...props} initialGroup="characters" visibleGroups={["characters"]} />;
}

export function ConnectionsSettingsPage(props: SettingsPageProps) {
  return <SettingsWorkspace {...props} initialGroup="connections" visibleGroups={["connections"]} />;
}

export function EyeVisionSettingsPage(props: SettingsPageProps) {
  return <SettingsWorkspace {...props} initialGroup="eye" visibleGroups={["eye"]} />;
}

export function NewsSettingsPage(props: SettingsPageProps) {
  return <SettingsWorkspace {...props} initialGroup="news" visibleGroups={["news"]} />;
}

export function PreferencesSettingsPage(props: SettingsPageProps) {
  return <SettingsWorkspace {...props} initialGroup="preferences" visibleGroups={["preferences"]} />;
}

export function SkillsSettingsPage(props: SettingsPageProps) {
  return <SettingsWorkspace {...props} initialGroup="skills" visibleGroups={["skills"]} />;
}

export function HelpSettingsPage(props: SettingsPageProps) {
  return <SettingsWorkspace {...props} initialGroup="help" visibleGroups={["help"]} />;
}
