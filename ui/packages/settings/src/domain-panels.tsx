import { useCallback, useEffect, useMemo, useRef, useState, type ChangeEvent } from "react";
import {
  GlassButton, GlassField, GlassPanel, GlassSelect, GlassSwitch
} from "@kira/glass";
import type { SettingGroup } from "./index";
import type { DomainCommand, SettingsDomainClient } from "./domain-client";
import { normalizeVisionState } from "./vision-state.js";
import { ensureGeminiLiveSession } from "./gemini-live-session.js";
import { mcpRuntimeDescription } from "./mcp-state.js";
import { KeysPanel } from "./KeysPanel";
import { HelpPanel } from "./HelpPanel";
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
  }, [current]);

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

function VisionPanel({ client, fa }: Pick<DomainPanelProps, "client" | "fa">) {
  const [state, setState] = useState<Dict | null>(null);
  const [busy, setBusy] = useState(false);
  const [status, setStatus] = useState("");
  const [allowKind, setAllowKind] = useState("exe");
  const [allowValue, setAllowValue] = useState("");
  const [liveConsent, setLiveConsent] = useState(false);
  const livePollInFlight = useRef(false);

  const run = async (action: () => Promise<void>) => {
    setBusy(true);
    setStatus("");
    try { await action(); } catch (error) { setStatus(errorMessage(error, fa)); } finally { setBusy(false); }
  };
  const refresh = useCallback(async () => {
    setStatus("");
    const snapshot = asRecord(await client.call("vision.get_state"));
    const next = normalizeVisionState(snapshot);
    const [liveValue, gameModeValue, voiceValue] = await Promise.all([
      client.call("vision.live_status"),
      client.call("game_mode.permissions", { profile: String(next.profile || "competitive_safe") }),
      client.call("voice.status")
    ]);
    const liveStatus = asRecord(liveValue);
    const gameMode = asRecord(gameModeValue);
    const voiceStatus = asRecord(voiceValue);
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
      voice_status: voiceStatus,
      game_mode_available: gameMode.allowed === true
    };
    setState(resolved);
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
  const monitorOptions = [
    { value: "", label: fa ? "انتخاب خودکار" : "Automatic" },
    ...monitors.map(monitor => ({
      value: String(monitor.id || ""),
      label: String(monitor.name || monitor.id || "Monitor") + (monitor.primary === true ? (fa ? " · اصلی" : " · Primary") : "")
    })).filter(option => option.value)
  ];

  const addAllowRule = () => {
    if (!allowValue.trim()) return;
    void apply("vision.allow_window", { kind: allowKind, value: allowValue.trim(), user_confirmed: true },
      fa ? "قانون مجازسازی ذخیره شد." : "Privacy allow rule saved.");
    setAllowValue("");
  };
  const startLiveVision = () => {
    if (!liveConsent) {
      setStatus(fa
        ? "برای شروع اشتراک، رضایت ارسال تصویر و فعال‌شدن میکروفن در نشست Gemini Live لازم است."
        : "Consent is required to share screen frames and start the Gemini Live microphone session.");
      return;
    }
    void run(async () => {
      const session = await ensureGeminiLiveSession(
        (command: DomainCommand, payload: Record<string, unknown> = {}) => client.call(command, payload)
      );
      try {
        const result = asRecord(await client.call("vision.start_live", { user_confirmed: true }));
        if (result.running !== true) throw new Error("Host did not confirm that screen sharing started.");
        const nextVoiceStatus = asRecord(await client.call("voice.status"));
        setState(current => ({
          ...(current || {}),
          voice_status: nextVoiceStatus,
          live_streaming: true,
          live_error: ""
        }));
        setLiveConsent(false);
        setStatus(fa
          ? "اشتراک زندهٔ صفحه با Gemini Live فعال شد."
          : "Live screen sharing to Gemini Live is active.");
      } catch (error) {
        let rollbackError = "";
        if (session.started) {
          try {
            await client.call("voice.command", { operation: "stop_primary" });
          } catch (stopError) {
            rollbackError = stopError instanceof Error ? stopError.message : String(stopError);
          }
        }
        try {
          const [voiceValue, liveValue] = await Promise.all([
            client.call("voice.status"),
            client.call("vision.live_status")
          ]);
          const live = asRecord(liveValue);
          setState(current => ({
            ...(current || {}),
            voice_status: asRecord(voiceValue),
            live_streaming: live.running === true,
            live_error: typeof live.last_error === "string" ? live.last_error : ""
          }));
        } catch { /* Preserve the original startup/capture error. */ }
        if (rollbackError) {
          throw new Error((error instanceof Error ? error.message : String(error)) + " · " + (fa
            ? "توقف نشست صوتیِ تازه‌شروع‌شده ناموفق بود: " + rollbackError
            : "Could not stop the newly started Voice session: " + rollbackError));
        }
        throw error;
      }
    });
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
    </div>
    <div className="kira-domain-form">
      <h4>{fa ? "اشتراک زندهٔ صفحه با Gemini Live" : "Live screen sharing to Gemini Live"}</h4>
      <p className="kira-domain-hint">{fa
        ? "فقط پنجرهٔ فعال و تأییدشده با نرخ محدود ارسال می‌شود. رمزها و پنجره‌های مسدودشده وارد جریان نمی‌شوند. با توقف Voice یا خاموش‌شدن Eye Mode ارسال خودکار قطع می‌شود."
        : "Only the verified foreground window is sent at a bounded rate. Blocked/private windows are excluded. Sharing stops automatically when Gemini Live or Eye Mode stops."}</p>
      <GlassSwitch checked={liveConsent} disabled={busy || state.eye_mode_enabled !== true || state.capture_available !== true}
        label={fa
           ? "تأیید می‌کنم میکروفن و فریم‌های صفحه در نشست Gemini Live به Google ارسال شوند."
           : "I consent to sending microphone audio and screen frames to Google through Gemini Live."}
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
        <span>{fa ? "مانیتور" : "Monitor"}</span>
        <GlassSelect label={fa ? "مانیتور" : "Monitor"} value={String(state.monitor_id || "")} options={monitorOptions} disabled={busy}
          onChange={monitor_id => void apply("vision.set_monitor", { monitor_id }, fa ? "مانیتور انتخاب شد." : "Monitor selected.")} />
      </label>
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
    case "characters":
      return <CharacterProfilesPanel client={props.client} characterId={props.characterId} fa={props.fa} onCharacterChange={props.onCharacterChange} />;
    case "connections":
      return <KeysPanel client={props.client} fa={props.fa} />;
    case "eye":
      return <VisionPanel client={props.client} fa={props.fa} />;
    case "skills":
      return <>
        <SkillsPanel client={props.client} characterId={props.characterId} fa={props.fa} />
        <McpStatusPanel client={props.client} fa={props.fa} />
      </>;
    case "help":
      return <HelpPanel client={props.client} fa={props.fa} />;
    default:
      return null;
  }
}
