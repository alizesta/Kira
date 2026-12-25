import { onVoiceEvents, pullVoiceEvents } from "../bridge/voice-events.js";
import React, { useCallback, useEffect, useRef, useState } from "react";
import {
  GlassButton,
  GlassField,
  GlassPanel,
  GlassSelect,
  GlassSlider,
  GlassSwitch,
  GlassSegmented,
  GlassProgress
} from "@kira/glass";
import { classifyModelInstallEvent } from "./voice-install-events.js";
import { submitVoiceTranscriptToChat } from "./voice-chat-submit.js";
import { ttsEngineOptions, unavailableTtsEngines } from "./voice-tts-engines.js";
import { call as callCore } from "../bridge/call.js";
import { useI18n } from "@kira/i18n";

const WORDS = {
  fa: {
    title:"تنظیمات صدا", subtitle:"کنترل مستقیم Voice Runtime از طریق Core",
    unavailable:"برای استفاده از این صفحه، WebShell دسکتاپ باید به Core متصل باشد.",
    connecting:"در حال اتصال به Voice Runtime…", connected:"اتصال به Core برقرار است",
    refresh:"به‌روزرسانی", route:"مسیر مکالمه", local:"محلی", live:"Gemini Live",
    start:"شروع مکالمه", stop:"توقف مکالمه", mute:"قطع میکروفن", unmute:"وصل کردن میکروفن", muteUnavailable:"قطع میکروفن در مسیر Gemini Live پشتیبانی نمی‌شود.", idle:"آماده", active:"فعال",
    routeReason:"علت انتخاب مسیر", devices:"دستگاه‌های صوتی", input:"میکروفن",
    output:"بلندگو", choose:"انتخاب دستگاه", noDevices:"دستگاهی شناسایی نشد",
    micTest:"تست میکروفن", startMicTest:"شروع تست", stopMicTest:"توقف تست",
    micTestUnavailable:"آزمون میکروفن هنوز در Host فعلی پیاده‌سازی نشده است.",
    inputLevel:"سطح ورودی", outputLevel:"سطح خروجی", recognition:"تشخیص گفتار (STT)",
    asrEngine:"موتور تشخیص", asrModel:"مدل تشخیص", capabilities:"قابلیت‌ها",
    install:"دانلود و نصب مدل", cancelInstall:"لغو نصب", ready:"آماده",
    notReady:"آماده نیست", speech:"تولید گفتار (TTS)", ttsEngine:"موتور گفتار",
    ttsUnavailable:"موتورهای بدون Backend پیکربندی‌شده قابل انتخاب نیستند:",
    rate:"سرعت گفتار", volume:"بلندی صدا", testText:"متن آزمایش",
    sampleText:"سلام، من کیرا هستم. صدای من را می‌شنوی؟", testVoice:"آزمایش صدا",
    speakReplies:"خواندن پاسخ‌ها", streamSpeech:"خواندن پیوسته",
    localASR:"ASR محلی", localTTS:"TTS محلی", realtime:"تشخیص زنده محلی",
    barge:"قطع صدای کیرا با صحبت کاربر", fallback:"بازگشت به Local هنگام قطع Live",
    gemini:"تنظیمات Gemini Live", provider:"شناسه اتصال Google", model:"مدل Live",
    geminiVoice:"صدای Gemini", proactive:"پاسخ صوتی پیش‌دستانه",
    wav:"آزمایش فایل WAV", chooseWav:"انتخاب فایل WAV (حداکثر ۱۰ مگابایت)",
    transcribe:"تبدیل گفتار به متن", transcribing:"در حال پردازش فایل…",
    transcribeUnavailable:"پردازش فایل تا زمان تکمیل مجوز و سرویس STT در دسترس نیست.",
    wavLocalOnly:"پردازش فقط با موتور محلی انجام می‌شود و فایل به سرویس ابری ارسال نمی‌شود.",
    wavConsent:"تأیید می‌کنم این فایل صوتی برای تبدیل گفتار به متن پردازش شود.",
    wavConsentRequired:"برای شروع پردازش، تأیید استفاده از فایل صوتی لازم است.",
    modelInstalled:"مدل نصب شده است", modelMissing:"مدل نصب نشده است",
    transcript:"متن تشخیص داده‌شده", transcriptPending:"نتیجه پس از پایان پردازش نمایش داده می‌شود.",
    diagnostics:"وضعیت Runtime و Diagnostics", backend:"Backend", python:"Python",
    rust:"Rust", switchBackend:"تغییر Backend", backendUnavailable:"تغییر Backend در Host فعلی پشتیبانی نمی‌شود.", copy:"کپی Diagnostics",
    native:"کامپوننت‌های Native", events:"رویدادهای Voice",
    ezafe:"پردازش تلفظ و اضافه‌ی فارسی", loaded:"بارگذاری‌شده", notLoaded:"بارگذاری‌نشده",
    noEvents:"رویداد تازه‌ای وجود ندارد", error:"خطا", saved:"ذخیره شد",
    busy:"در حال اجرا…", unavailable:"در دسترس نیست", available:"در دسترس",
    inactive:"غیرفعال", selectBackend:"برای تغییر Backend ابتدا مکالمه، تست میکروفن و پخش صدا را متوقف کن.",
    maxWav:"حداکثر اندازه فایل WAV برابر ۱۰ مگابایت است.",
    wavOnly:"فقط فایل WAV پشتیبانی می‌شود.", bridgeError:"ارتباط با Voice Bridge برقرار نشد.",
    routeLocalHelp:"میکروفن → Shenava → مدل گفت‌وگو → TTS",
    routeLiveHelp:"مکالمه‌ی دوطرفه‌ی زنده از مسیر Gemini Live",
    noCatalog:"فهرست موتورهای ASR در دسترس نیست.",
    profileNote:"صدای هر شخصیت مستقل از تنظیمات عمومی ذخیره می‌شود؛ فیلد خالی از پیش‌فرض سراسری استفاده می‌کند.",
    characterVoices:"پروفایل صدای شخصیت‌ها", character:"شخصیت", inheritGlobal:"استفاده از پیش‌فرض سراسری", engine:"موتور اختصاصی", voiceId:"شناسه صدا / مسیر مدل", model:"مدل Kitten", saveProfile:"ذخیره پروفایل", useGlobal:"بازگشت به صدای سراسری", profileLoading:"در حال خواندن پروفایل…", profileSaved:"پروفایل صدای شخصیت ذخیره شد.", profileLoadError:"خواندن پروفایل صدای شخصیت ناموفق بود.", profileSaveError:"ذخیره پروفایل صدای شخصیت ناموفق بود.",
    selected:"انتخاب‌شده", default:"پیش‌فرض", hotplug:"فهرست دستگاه‌های صوتی تغییر کرد.",
    installAccepted:"درخواست نصب مدل ثبت شد.", installCancelled:"نصب مدل لغو شد.", micBusy:"میکروفن در حال استفاده است.",
    unknown:"نامشخص", cancel:"لغو", settings:"تنظیمات"
  },
  en: {
    title:"Voice settings", subtitle:"Direct controls for Kira's Voice Runtime",
    unavailable:"The desktop WebShell must be connected to Core to use this page.",
    connecting:"Connecting to Voice Runtime…", connected:"Connected to Core",
    refresh:"Refresh", route:"Conversation route", local:"Local", live:"Gemini Live",
    start:"Start conversation", stop:"Stop conversation", mute:"Mute microphone", unmute:"Unmute microphone", muteUnavailable:"Microphone mute is unavailable on the Gemini Live route.", idle:"Ready", active:"Active",
    routeReason:"Route reason", devices:"Audio devices", input:"Microphone",
    output:"Speaker", choose:"Select device", noDevices:"No device was detected",
    micTest:"Microphone test", startMicTest:"Start test", stopMicTest:"Stop test",
    micTestUnavailable:"Microphone loopback testing is not implemented by the current Host.",
    inputLevel:"Input level", outputLevel:"Output level", recognition:"Speech recognition (STT)",
    asrEngine:"Recognition engine", asrModel:"Recognition model", capabilities:"Capabilities",
    install:"Download and install model", cancelInstall:"Cancel installation", ready:"Ready",
    notReady:"Not ready", speech:"Speech synthesis (TTS)", ttsEngine:"Speech engine",
    ttsUnavailable:"Engines without a configured backend cannot be selected:",
    rate:"Speech rate", volume:"Volume", testText:"Test text",
    sampleText:"Hello, I am Kira. Can you hear my voice?", testVoice:"Test voice",
    speakReplies:"Speak replies", streamSpeech:"Stream speech",
    localASR:"Local ASR", localTTS:"Local TTS", realtime:"Local real-time recognition",
    barge:"Interrupt Kira when the user speaks", fallback:"Use Local if Live disconnects",
    gemini:"Gemini Live settings", provider:"Google connection ID", model:"Live model",
    geminiVoice:"Gemini voice", proactive:"Proactive audio responses",
    wav:"WAV file test", chooseWav:"Choose WAV file (maximum 10 MB)",
    transcribe:"Transcribe file", transcribing:"Processing file…",
    transcribeUnavailable:"File transcription is unavailable until the STT service and approval flow are implemented.",
    wavLocalOnly:"Processing runs through the local ASR engine; the audio file is not sent to a cloud service.",
    wavConsent:"I confirm that this audio file may be processed for speech recognition.",
    wavConsentRequired:"Confirm audio processing before starting transcription.",
    modelInstalled:"Model installed", modelMissing:"Model not installed",
    transcript:"Recognized text", transcriptPending:"The result will appear when processing finishes.",
    diagnostics:"Runtime status and diagnostics", backend:"Backend", python:"Python",
    rust:"Rust", switchBackend:"Switch backend", backendUnavailable:"Backend switching is not supported by the current Host.", copy:"Copy diagnostics",
    ezafe:"Persian pronunciation / ezafe", loaded:"Loaded", notLoaded:"Not loaded",
    native:"Native components", events:"Voice events",
    noEvents:"No recent events", error:"Error", saved:"Saved",
    busy:"Working…", unavailable:"Unavailable", available:"Available",
    inactive:"Inactive", selectBackend:"Stop the conversation, microphone test and playback before switching the backend.",
    maxWav:"The WAV file limit is 10 MB.",
    wavOnly:"Only WAV files are supported.", bridgeError:"Could not connect to the Voice Bridge.",
    routeLocalHelp:"Microphone → Shenava → chat model → TTS",
    routeLiveHelp:"Real-time full-duplex conversation through Gemini Live",
    noCatalog:"The ASR engine catalogue is unavailable.",
    profileNote:"Each character has an independent voice profile. Empty fields inherit the global defaults.",
    characterVoices:"Per-character voice profiles", character:"Character", inheritGlobal:"Use global default", engine:"Character TTS engine", voiceId:"Voice ID / model path", model:"Kitten model", saveProfile:"Save profile", useGlobal:"Use global voice", profileLoading:"Loading character profile…", profileSaved:"Character voice profile saved.", profileLoadError:"Could not load the character voice profile.", profileSaveError:"Could not save the character voice profile.",
    selected:"Selected", default:"Default", hotplug:"The available audio devices changed.",
    installAccepted:"Model installation request accepted.", installCancelled:"Model installation cancelled.", micBusy:"The microphone is in use.",
    unknown:"Unknown", cancel:"Cancel", settings:"Settings"
  }
};

const VOICE_EVENT_POLL_ACTIVE_INTERVAL_MS = 250;
const VOICE_EVENT_POLL_IDLE_INTERVAL_MS = 1500;

const GEMINI_VOICES = [
  "Zephyr","Puck","Charon","Kore","Fenrir","Leda","Orus","Aoede","Callirrhoe",
  "Autonoe","Enceladus","Iapetus","Umbriel","Algieba","Despina","Erinome",
  "Algenib","Rasalgethi","Laomedeia","Achernar","Alnilam","Schedar","Gacrux",
  "Pulcherrima","Achird","Zubenelgenubi","Vindemiatrix","Sadachbia","Sadaltager","Sulafat"
];

function createSerializedIpcClient(transport) {
  let tail = Promise.resolve();
  let pendingCount = 0;
  const inFlight = new Map();

  return {
    get pendingCount() { return pendingCount; },
    call(command, payload = {}) {
      let key;
      try {
        key = String(command) + ":" + JSON.stringify(payload);
      } catch (_) {
        key = null;
      }
      if (key && inFlight.has(key)) return inFlight.get(key);

      pendingCount += 1;
      const execute = () => transport(command, payload);
      const request = tail.then(execute, execute);
      tail = request.then(() => undefined, () => undefined);
      if (key) inFlight.set(key, request);
      request.then(
        () => {
          pendingCount = Math.max(0, pendingCount - 1);
          if (key && inFlight.get(key) === request) inFlight.delete(key);
        },
        () => {
          pendingCount = Math.max(0, pendingCount - 1);
          if (key && inFlight.get(key) === request) inFlight.delete(key);
        }
      );
      return request;
    }
  };
}

function record(value) {
  return value && typeof value === "object" && !Array.isArray(value) ? value : {};
}
function endpointPayload(value) {
  const endpoint = record(value);
  const payload = { name: String(endpoint.name || "").trim() };
  const hostApi = String(endpoint.host_api || "").trim();
  if (hostApi) payload.host_api = hostApi;
  if (Number.isInteger(endpoint.index) && endpoint.index >= 0) payload.index = endpoint.index;
  return payload;
}
function normalizeVoiceStatus(value) {
  const raw = record(value);
  const activeRoute = String(raw.active_route || raw.route?.route || "");
  const active = raw.phase === "ready" && Boolean(activeRoute);
  return {
    ...raw,
    route: { ...record(raw.route), route: activeRoute, reason: String(raw.fallback_reason || raw.route?.reason || "") },
    capture_active: raw.capture_active ?? (active && activeRoute === "local"),
    voice_session_active: raw.voice_session_active ?? (active && activeRoute === "gemini_live"),
    speaker_active: raw.speaker_active ?? (active && raw.device_open === true),
    mic_test_active: raw.mic_test_active === true
  };
}
function normalizeDeviceList(value, settings = {}) {
  const snapshot = record(value);
  const devices = Array.isArray(value) ? value : Array.isArray(snapshot.devices) ? snapshot.devices : [];
  return devices.flatMap(deviceValue => {
    const device = record(deviceValue);
    if (device.direction && device.endpoint) return [device];
    const id = String(device.id || "");
    const name = String(device.name || id);
    if (!id || !name) return [];
    const endpoint = {
      name,
      host_api: String(device.host_api || ""),
      ...(Number.isInteger(device.index) ? { index: device.index } : {}),
      stable_key: id
    };
    const base = { endpoint, setting_value: id, label: name, available: true };
    const rows = [];
    if (device.supports_input === true) rows.push({
      ...base, direction: "input",
      selected: settings.mic_device ? settings.mic_device === id : device.is_default_input === true
    });
    if (device.supports_output === true) rows.push({
      ...base, direction: "output",
      selected: settings.output_device ? settings.output_device === id : device.is_default_output === true
    });
    return rows;
  });
}
function normalizeVoiceEvents(value) {
  const response = record(value);
  return Array.isArray(value) ? value : Array.isArray(response.events) ? response.events : [];
}
function deviceLabel(device) {
  return String(device.label || device.endpoint?.name || device.setting_value || "Audio device");
}
function eventTitle(item) {
  const details = record(item.details);
  const engine = details.engine_id ? " · " + details.engine_id : "";
  return String(item.kind || item.type || "VoiceEvent") + engine;
}
function clampPercent(value) {
  const number = Number(value);
  return Number.isFinite(number) ? Math.max(0, Math.min(100, number)) : 0;
}
function collectMetricRows(value, prefix = "", depth = 0, output = []) {
  if (depth > 5 || output.length >= 32 || !value || typeof value !== "object" || Array.isArray(value)) return output;
  for (const [key, child] of Object.entries(value)) {
    if (output.length >= 32) break;
    const path = prefix ? prefix + "." + key : key;
    if (typeof child === "number" && Number.isFinite(child) &&
        /(p50|p95|p99|max|queue|underrun|drop|first.?audio|barge|latency|samples)/i.test(key)) {
      const formatted = key.endsWith("_ns") ? (child / 1000000).toFixed(2) + " ms" :
        key.endsWith("_us") ? (child / 1000).toFixed(2) + " ms" : String(child);
      output.push({ key: path, value: formatted });
    } else if (child && typeof child === "object" && !Array.isArray(child)) {
      collectMetricRows(child, path, depth + 1, output);
    }
  }
  return output;
}

export default function VoicePage() {
  const { locale } = useI18n();
  const fa = locale === "fa";
  const t = WORDS[locale] || WORDS.en;
  const clientRef = useRef(null);
  const deviceFingerprintRef = useRef("");
  const deviceRefreshInFlight = useRef(false);
  const [clientReady, setClientReady] = useState(false);
  const [connected, setConnected] = useState(false);
  const [error, setError] = useState("");
  const [busy, setBusy] = useState("");
  const [status, setStatus] = useState(null);
  const [settings, setSettings] = useState({});
  const [devices, setDevices] = useState([]);
  const [levels, setLevels] = useState({});
  const [catalog, setCatalog] = useState([]);
  const [catalogAvailable, setCatalogAvailable] = useState(false);
  const [deviceInventoryAvailable, setDeviceInventoryAvailable] = useState(null);
  const [events, setEvents] = useState([]);
  const [micTest, setMicTest] = useState(false);
  const [muted, setMuted] = useState(false);
  const [modelInstalling, setModelInstalling] = useState(false);
  const [installRequesting, setInstallRequesting] = useState(false);
  const installRequestRef = useRef(false);
  const [wavFile, setWavFile] = useState(null);
  const [wavConsent, setWavConsent] = useState(false);
  const [transcribing, setTranscribing] = useState(false);
  const [transcript, setTranscript] = useState("");
  const [localTranscript, setLocalTranscript] = useState("");
  const [voiceSubmissionStatus, setVoiceSubmissionStatus] = useState("");
  const voiceSubmitQueueRef = useRef(Promise.resolve());
  const [sampleText, setSampleText] = useState(t.sampleText);
  const [lastSaved, setLastSaved] = useState("");
  const [hotplugNote, setHotplugNote] = useState("");
  const [characters, setCharacters] = useState([]);
  const [selectedCharacterId, setSelectedCharacterId] = useState("kira");
  const [profileDraft, setProfileDraft] = useState({ engine: "", voice_id: "", model: "" });
  const [profileBusy, setProfileBusy] = useState(false);
  const [profileError, setProfileError] = useState("");
  const [profileMessage, setProfileMessage] = useState("");
  const statusRef = useRef(status);
  const micTestRef = useRef(micTest);
  statusRef.current = status;
  micTestRef.current = micTest;

  useEffect(() => {
    setSampleText(current => current || t.sampleText);
  }, [t.sampleText]);

  const load = useCallback(async activeClient => {
    const api = activeClient || clientRef.current;
    if (!api) return;
    setBusy("refresh");
    setError("");
    try {
      const [nextStatus, snapshot, nextDevices, nextCatalog, nextCharacters] = await Promise.all([
        api.call("voice.status"),
        api.call("voice.settings_snapshot"),
        api.call("voice.devices"),
        api.call("voice.model_catalog"),
        api.call("character.list").catch(() => ({ characters: [] }))
      ]);
      const values = record(record(snapshot).values);
      const normalizedStatus = normalizeVoiceStatus(nextStatus);
      setStatus(normalizedStatus);
      if (typeof normalizedStatus.muted === "boolean") setMuted(normalizedStatus.muted);
      setSettings(values);
      const characterRows = Array.isArray(record(nextCharacters).characters)
        ? record(nextCharacters).characters.filter(item => item && typeof item === "object" && typeof item.id === "string")
        : [];
      setCharacters(characterRows);
      setSelectedCharacterId(current => characterRows.some(item => item.id === current)
        ? current
        : String(characterRows.find(item => item.active)?.id || characterRows[0]?.id || "kira"));
      const deviceSnapshot = record(nextDevices);
      const list = normalizeDeviceList(nextDevices, values);
      setDevices(list);
      setDeviceInventoryAvailable(deviceSnapshot.available === true);
      const catalogSnapshot = record(nextCatalog);
      const modelRows = Array.isArray(catalogSnapshot.models) ? catalogSnapshot.models : [];
      const engines = new Map();
      for (const model of modelRows) {
        const engineId = String(model.engine_id || "").trim();
        const modelId = String(model.model_id || model.id || "").trim();
        if (!engineId || !modelId) continue;
        if (!engines.has(engineId)) engines.set(engineId, { id: engineId, label: engineId === "shenava" ? "Shenava" : engineId, models: [] });
        engines.get(engineId).models.push({ id: modelId, label: String(model.label || modelId), installed: model.installed === true });
      }
      setCatalog(Array.isArray(nextCatalog) ? nextCatalog : [...engines.values()]);
      setModelInstalling(catalogSnapshot.install?.running === true);
      setCatalogAvailable(catalogSnapshot.available !== false);
      deviceFingerprintRef.current = list
        .map(item => String(item.direction) + "|" + String(item.endpoint?.stable_key || item.endpoint?.name || "") + "|" + String(item.setting_value || ""))
        .sort().join(";");
      setConnected(true);
    } catch (cause) {
      setError(cause instanceof Error ? cause.message : t.bridgeError);
      setConnected(false);
    } finally {
      setBusy("");
    }
  }, [t.bridgeError]);

  useEffect(() => {
    const api = createSerializedIpcClient(callCore);
    clientRef.current = api;
    setClientReady(true);
    void load(api);
    return () => {
      clientRef.current = null;
      setClientReady(false);
    };
  }, [load]);

  const call = useCallback(async (command, payload = {}) => {
    const api = clientRef.current;
    if (!api) throw new Error(t.unavailable);
    return api.call(command, payload);
  }, [t.unavailable]);

  const sendVoiceTranscript = useCallback(async (text, characterId) => {
    setVoiceSubmissionStatus(fa ? "در حال ارسال متن صوتی به گفتگو…" : "Sending voice transcript to chat…");
    try {
      await submitVoiceTranscriptToChat(call, characterId, text);
      setVoiceSubmissionStatus(fa ? "متن صوتی به گفتگو ارسال شد." : "Voice transcript sent to chat.");
      setError("");
    } catch (cause) {
      const message = cause instanceof Error ? cause.message : String(cause);
      setVoiceSubmissionStatus(fa ? "ارسال متن صوتی ناموفق بود." : "Could not send voice transcript to chat.");
      setError(message);
    }
  }, [call, fa]);

  const enqueueVoiceTranscript = useCallback((text) => {
    const characterId = selectedCharacterId;
    voiceSubmitQueueRef.current = voiceSubmitQueueRef.current
      .then(() => sendVoiceTranscript(text, characterId))
      .catch(() => {});
  }, [selectedCharacterId, sendVoiceTranscript]);

  useEffect(() => {
    if (!clientReady || !selectedCharacterId) return undefined;
    let active = true;
    setProfileBusy(true);
    setProfileError("");
    setProfileMessage("");
    void call("settings.get", {
      keys: ["character_voice"],
      character_id: selectedCharacterId
    }).then(result => {
      if (!active) return;
      const values = record(record(result).values);
      const scoped = record(values.character_voice);
      const profile = record(scoped[selectedCharacterId] || scoped);
      setProfileDraft({
        engine: String(profile.engine || profile.backend || ""),
        voice_id: String(profile.voice_id || ""),
        model: String(profile.model || "")
      });
    }).catch(() => {
      if (active) setProfileError(t.profileLoadError);
    }).finally(() => {
      if (active) setProfileBusy(false);
    });
    return () => { active = false; };
  }, [clientReady, selectedCharacterId, call, t.profileLoadError]);


  const refreshDevices = useCallback(async (isActive = () => true) => {
    if (deviceRefreshInFlight.current) return;
    deviceRefreshInFlight.current = true;
    try {
      const result = await call("voice.devices");
      if (!isActive()) return;
      const list = normalizeDeviceList(result, settings);
      const snapshot = record(result);
      setDeviceInventoryAvailable(snapshot.available === true);
      const fingerprint = list
        .map(item => String(item.direction) + "|" + String(item.endpoint?.stable_key || item.endpoint?.name || "") + "|" + String(item.setting_value || ""))
        .sort().join(";");
      if (deviceFingerprintRef.current && fingerprint !== deviceFingerprintRef.current) {
        setHotplugNote(t.hotplug);
      }
      deviceFingerprintRef.current = fingerprint;
      setDevices(list);
    } finally {
      deviceRefreshInFlight.current = false;
    }
  }, [call, settings, t.hotplug]);

  // One deadline-driven scheduler owns Voice telemetry polling. IPC calls are
  // serialized/coalesced by the client, so a slow bridge never accumulates timer work.
  useEffect(() => {
    if (!clientReady) return undefined;

    let running = true;
    let inFlight = false;
    let timer = null;
    let lastEventsAt = 0;
    let lastDevicesAt = 0;
    let lastStatusAt = 0;
    let lastLevelsAt = 0;

    const schedule = delay => {
      if (!running) return;
      if (timer !== null) window.clearTimeout(timer);
      timer = window.setTimeout(() => { void pump(); }, delay);
    };

    const handleVoiceEvents = result => {
      if (!running) return;
      const batch = normalizeVoiceEvents(result);
      if (!batch.length) return;

      setEvents(previous => [...batch.slice().reverse(), ...previous].slice(0, 30));
      for (const item of batch) {
        const details = record(item.details);
        const kind = String(item.kind || item.type || "");
        if (kind === "CallState" && typeof details.muted === "boolean") {
          setMuted(details.muted);
        } else if (kind === "FileTranscriptionCompleted") {
          setTranscribing(false);
          setTranscript(String(item.text || details.transcript || ""));
          setError("");
        } else if (kind === "FileTranscriptionFailed") {
          setTranscribing(false);
          setError(String(item.message || details.message || "WAV transcription failed."));
        } else if (kind === "transcript_final") {
          const recognized = String(item.text || details.text || "").trim();
          if (recognized) {
            setLocalTranscript(recognized);
            enqueueVoiceTranscript(recognized);
          }
        } else if (classifyModelInstallEvent(item)) {
          const outcome = classifyModelInstallEvent(item);
          if (outcome.phase === "started") {
            setModelInstalling(true);
          } else if (outcome.phase === "completed") {
            setModelInstalling(false);
            void load();
          } else if (outcome.phase === "cancelled") {
            setModelInstalling(false);
            setLastSaved(t.installCancelled);
          } else {
            setModelInstalling(false);
            setError(outcome.message || "Model installation failed.");
          }
        } else if (kind === "Stopped" && details.source === "mic_test") {
          setMicTest(false);
        }
      }
    };

    const stopListening = onVoiceEvents(handleVoiceEvents);
    const pollVoiceEvents = () => pullVoiceEvents(call, 32);

    const pump = async () => {
      if (!running) return;
      if (document.visibilityState === "hidden") {
        schedule(1000);
        return;
      }
      if (inFlight || (clientRef.current && clientRef.current.pendingCount > 0)) {
        schedule(50);
        return;
      }

      inFlight = true;
      const now = Date.now();
      const currentStatus = statusRef.current;
      const activeSession = Boolean(
        currentStatus?.capture_active ||
        currentStatus?.voice_session_active ||
        currentStatus?.speaker_active ||
        currentStatus?.mic_test_active ||
        micTestRef.current
      );

      try {
        // Events are a separate one-shot stream (transcription/install/mic lifecycle).
        // Poll quickly while voice is active so the end-of-speech clock is claimed
        // promptly; retain the lower idle cadence and single serialized scheduler.
        const eventInterval = activeSession
          ? VOICE_EVENT_POLL_ACTIVE_INTERVAL_MS
          : VOICE_EVENT_POLL_IDLE_INTERVAL_MS;
        if (now - lastEventsAt >= eventInterval) {
          lastEventsAt = now;
          try {
            await pollVoiceEvents();
          } catch (cause) {
            if (running) setError(cause instanceof Error ? cause.message : t.bridgeError);
          }
        } else if (now - lastStatusAt >= (activeSession ? 1500 : 5000)) {
          lastStatusAt = now;
          try {
            const snapshot = normalizeVoiceStatus(await call("voice.status"));
            if (running) {
              setStatus(snapshot);
              if (typeof snapshot.muted === "boolean") setMuted(snapshot.muted);
            }
          } catch (_) {
            // Retain the last authoritative status; do not interrupt an audio session.
          }
        } else if (now - lastDevicesAt >= 6000) {
          lastDevicesAt = now;
          await refreshDevices(() => running).catch(() => {});
        } else if (activeSession && now - lastLevelsAt >= 40) {
          lastLevelsAt = now;
          try {
            const snapshot = record(await call("voice.levels"));
            if (running) {
              setLevels({
                ...snapshot,
                input_rms: snapshot.input,
                output_rms: snapshot.output
              });
            }
          } catch (_) {
            // Meter errors are non-fatal and must not interrupt capture/playback.
          }
        }
      } finally {
        inFlight = false;
        if (running) {
          const stillActive = Boolean(
            statusRef.current?.capture_active ||
            statusRef.current?.voice_session_active ||
            statusRef.current?.speaker_active ||
            statusRef.current?.mic_test_active ||
            micTestRef.current
          );
          if (!stillActive) setLevels({});
          schedule(stillActive ? 40 : 250);
        }
      }
    };

    const onVisibilityChange = () => {
      if (document.visibilityState === "visible") schedule(0);
    };
    document.addEventListener("visibilitychange", onVisibilityChange);
    schedule(0);
    return () => {
      running = false;
      stopListening();
      if (timer !== null) window.clearTimeout(timer);
      document.removeEventListener("visibilitychange", onVisibilityChange);
    };
  }, [clientReady, call, load, refreshDevices, enqueueVoiceTranscript, t.bridgeError]);

  const save = useCallback(async (key, value) => {
    setBusy(key);
    setError("");
    try {
      const result = record(await call("voice.update_settings", { values: { [key]: value } }));
      const snapshot = record(result.values || record(result.snapshot).values);
      if (Object.keys(snapshot).length) setSettings(snapshot);
      else setSettings(previous => ({ ...previous, [key]: value }));
      setLastSaved(key);
      return true;
    } catch (cause) {
      setError(cause instanceof Error ? cause.message : "Voice setting update failed.");
      return false;
    } finally {
      setBusy("");
    }
  }, [call]);

  const saveMany = useCallback(async values => {
    setBusy("settings");
    setError("");
    try {
      const result = record(await call("voice.update_settings", { values }));
      const snapshot = record(result.values || record(result.snapshot).values);
      setSettings(Object.keys(snapshot).length ? snapshot : previous => ({ ...previous, ...values }));
      setLastSaved(Object.keys(values).join(", "));
      return true;
    } catch (cause) {
      setError(cause instanceof Error ? cause.message : "Voice settings update failed.");
      return false;
    } finally {
      setBusy("");
    }
  }, [call]);

  const saveCharacterProfile = useCallback(async nextDraft => {
    if (!selectedCharacterId) return;
    setProfileBusy(true);
    setProfileError("");
    setProfileMessage("");
    const value = {};
    const engine = String(nextDraft.engine || "").trim();
    const voiceId = String(nextDraft.voice_id || "").trim();
    const model = String(nextDraft.model || "").trim();
    if (engine) value.engine = engine;
    if (voiceId) value.voice_id = voiceId;
    if (model) value.model = model;
    try {
      await call("settings.set", {
        key: "character_voice",
        value,
        character_id: selectedCharacterId
      });
      setProfileDraft({ engine, voice_id: voiceId, model });
      setProfileMessage(t.profileSaved);
      setLastSaved("character_voice");
    } catch {
      setProfileError(t.profileSaveError);
    } finally {
      setProfileBusy(false);
    }
  }, [call, selectedCharacterId, t.profileSaveError, t.profileSaved]);

  const settingSwitch = (key, label) => (
    <GlassSwitch key={key} checked={Boolean(settings[key])} disabled={Boolean(busy)}
      label={label} onChange={value => { void save(key, value); }} />
  );

  const setRoute = async route => {
    setBusy("route");
    setError("");
    try {
      await call("voice.update_settings", { values: { voice_engine: route } });
      await call("voice.command", { operation: "start", route });
      setMuted(false);
      await load();
    } catch (cause) {
      setError(cause instanceof Error ? cause.message : "Voice route failed.");
    } finally {
      setBusy("");
    }
  };

  const stopRoute = async () => {
    setBusy("route");
    setError("");
    try {
      await call("voice.command", { operation: "stop_primary" });
      setMuted(false);
      setMicTest(false);
      await load();
    } catch (cause) {
      setError(cause instanceof Error ? cause.message : "Could not stop Voice.");
    } finally {
      setBusy("");
    }
  };

  const toggleMute = async () => {
    if (!routeActive || activeRoute !== "local" || busy) return;
    const nextMuted = !muted;
    setBusy("mute");
    setError("");
    try {
      const result = record(await call("voice.command", {
        operation: "set_muted",
        muted: nextMuted
      }));
      if (result.muted !== nextMuted) throw new Error(fa ? "وضعیت میکروفن تأیید نشد." : "The microphone mute state was not confirmed.");
      setMuted(nextMuted);
    } catch (cause) {
      setError(cause instanceof Error ? cause.message : (fa ? "تغییر وضعیت میکروفن ناموفق بود." : "Could not change microphone mute state."));
    } finally {
      setBusy("");
    }
  };

  const selectDevice = async (direction, settingValue) => {
    const device = devices.find(item => item.direction === direction && String(item.setting_value) === String(settingValue));
    if (!device || !device.endpoint) return;
    const settingKey = direction === "input" ? "mic_device" : "output_device";
    const operationPayload = { operation: "select_devices", [direction === "input" ? "input_device" : "output_device"]: endpointPayload(device.endpoint) };
    setBusy("device");
    setError("");
    try {
      await call("voice.command", operationPayload);
      setSettings(previous => ({ ...previous, [settingKey]: device.setting_value }));
      await refreshDevices();
    } catch (cause) {
      setError(cause instanceof Error ? cause.message : "Audio device selection failed.");
    } finally {
      setBusy("");
    }
  };

  const toggleMicTest = async () => {
    setBusy("mic-test");
    setError("");
    try {
      const stopping = micTest || Boolean(status?.mic_test_active);
      const started = await call("voice.command", { operation: stopping ? "stop_mic_test" : "start_mic_test", ...(stopping ? {} : { loopback: true }) });
      if (started === false && !stopping) throw new Error(t.micBusy);
      setMicTest(!stopping);
      setStatus(previous => ({ ...record(previous), mic_test_active: !stopping }));
    } catch (cause) {
      setError(cause instanceof Error ? cause.message : "Microphone test failed.");
    } finally {
      setBusy("");
    }
  };

  const startInstall = async () => {
    if (installRequestRef.current) return;
    const engineId = String(settings.local_voice_asr_backend || "shenava");
    const engine = catalog.find(item => item.id === engineId);
    const modelId = String(settings.local_voice_asr_model || engine?.default_model || "");
    if (!modelId) {
      setError(fa ? "ابتدا موتور و مدل ASR را انتخاب کن." : "Select an ASR engine and model first.");
      return;
    }
    installRequestRef.current = true;
    setInstallRequesting(true);
    setError("");
    try {
      const saved = await saveMany({
        local_voice_asr_backend: engineId,
        local_voice_asr_model: modelId
      });
      if (!saved) return;
      await call("voice.install_model", { engine_id: engineId, model_id: modelId });
      setModelInstalling(true);
      setLastSaved(t.installAccepted);
    } catch (cause) {
      setError(cause instanceof Error ? cause.message : "Model installation failed.");
    } finally {
      installRequestRef.current = false;
      setInstallRequesting(false);
    }
  };

  const cancelInstall = async () => {
    try {
      const result = record(await call("voice.cancel_model_install"));
      if (!result.cancelled) setModelInstalling(false);
    } catch (cause) {
      setError(cause instanceof Error ? cause.message : "Could not cancel installation.");
    }
  };

  const testVoice = async () => {
    setBusy("speak");
    setError("");
    try {
      const characterId = String(status?.character_id || "kira");
      const result = await call("voice.speak", {
        character_id: characterId,
        text: sampleText.trim() || t.sampleText,
        test: true
      });
      if (result === false) throw new Error("Voice test could not be started.");
      await load();
    } catch (cause) {
      setError(cause instanceof Error ? cause.message : "TTS test failed.");
    } finally {
      setBusy("");
    }
  };

  const transcribeWav = async () => {
    if (!wavFile) return;
    if (!wavConsent) {
      setError(t.wavConsentRequired);
      return;
    }
    if (!wavFile.name.toLowerCase().endsWith(".wav")) {
      setError(t.wavOnly);
      return;
    }
    if (wavFile.size > 10 * 1024 * 1024) {
      setError(t.maxWav);
      return;
    }
    setBusy("wav");
    setTranscript("");
    setError("");
    try {
      const bytes = new Uint8Array(await wavFile.arrayBuffer());
      let binary = "";
      const chunkSize = 0x8000;
      for (let offset = 0; offset < bytes.length; offset += chunkSize) {
        const chunk = bytes.subarray(offset, Math.min(bytes.length, offset + chunkSize));
        let part = "";
        for (let index = 0; index < chunk.length; index += 1) part += String.fromCharCode(chunk[index]);
        binary += part;
      }
      await call("voice.transcribe_file", {
        filename: wavFile.name,
        audio_b64: window.btoa(binary)
      });
      setTranscribing(true);
    } catch (cause) {
      setError(cause instanceof Error ? cause.message : "WAV transcription failed.");
    } finally {
      setBusy("");
    }
  };

  const switchBackend = async backend => {
    if (!window.confirm(t.selectBackend)) return;
    setBusy("backend");
    setError("");
    try {
      const result = await call("voice.command", { operation: "set_backend", backend });
      setStatus(previous => ({ ...record(previous), backend: record(result) }));
      await load();
    } catch (cause) {
      setError(cause instanceof Error ? cause.message : "Voice backend switch failed.");
    } finally {
      setBusy("");
    }
  };

  const copyDiagnostics = async () => {
    const diagnostics = record(status?.diagnostics);
    const performance = record(diagnostics.performance);
    const ezafe = record(performance.ezafe);
    const nativeComponents = record(diagnostics.native_components);
    const asr = record(diagnostics.asr);
    const safePayload = {
      route: record(status?.route),
      mode: status?.mode || "unknown",
      capture_active: Boolean(status?.capture_active),
      voice_session_active: Boolean(status?.voice_session_active),
      mic_test_active: Boolean(status?.mic_test_active),
      speaker_active: Boolean(status?.speaker_active),
      backend: record(status?.backend),
      engines: (Array.isArray(status?.engines) ? status.engines : []).map(item => ({
        engine_id: item.engine_id,
        name: item.name,
        ready: Boolean(item.ready),
        state: item.state,
        error_code: item.error_code,
        capabilities: item.capabilities
      })),
      devices: devices.map(item => ({
        direction: item.direction,
        label: deviceLabel(item),
        available: Boolean(item.available),
        selected: Boolean(item.selected),
        is_default: Boolean(item.is_default)
      })),
      levels,
      diagnostics: {
        asr: {
          engine_id: asr.engine_id,
          model_id: asr.model_id,
          state: asr.state,
          ready: Boolean(asr.ready),
          error_code: asr.error_code
        },
        native_components: Object.fromEntries(Object.entries(nativeComponents).map(([key,value]) => [key, {
          enabled: Boolean(value.enabled),
          available: Boolean(value.available),
          effective: Boolean(value.effective),
          source: value.source,
          reason: value.reason
        }])),
        ezafe: {
          enabled: Boolean(ezafe.enabled),
          backend: ezafe.backend,
          loaded: Boolean(ezafe.loaded),
          load_failures: ezafe.load_failures,
          retry_in_seconds: ezafe.retry_in_seconds,
          load_ms: ezafe.load_ms,
          inference_ms: ezafe.inference_ms,
          inference_metrics: collectMetricRows(ezafe.inference_metrics)
        },
        performance: collectMetricRows(performance)
      }
    };
    const body = JSON.stringify(safePayload, null, 2);
    try {
      if (typeof window.kiraShell?.copyText === "function") await window.kiraShell.copyText(body);
      else await navigator.clipboard.writeText(body);
    } catch (cause) {
      setError(cause instanceof Error ? cause.message : "Could not copy diagnostics.");
    }
  }

  const selectedRoute = String(settings.voice_engine || status?.route?.route || "gemini_live");
  const activeRoute = String(status?.route?.route || selectedRoute);
  const asrEngine = String(settings.local_voice_asr_backend || "shenava");
  const selectedEngine = catalog.find(item => item.id === asrEngine);
  const modelOptions = (selectedEngine?.models || []).map(item => ({
    value: String(item.id),
    label: String(item.label || item.id) + (item.size_mb ? " · " + item.size_mb + " MB" : "")
  }));
  const selectedModelId = String(settings.local_voice_asr_model || selectedEngine?.default_model || "");
  const selectedModel = selectedEngine?.models?.find(item => item.id === selectedModelId);
  const selectedModelInstalled = selectedModel?.installed === true;
  if (!modelOptions.length && selectedEngine?.default_model) {
    modelOptions.push({ value: selectedEngine.default_model, label: selectedEngine.default_model });
  }
  const inputDevices = devices.filter(item => item.direction === "input" && item.available !== false);
  const outputDevices = devices.filter(item => item.direction === "output" && item.available !== false);
  const backendState = record(status?.backend);
  const nativeComponents = record(status?.diagnostics?.native_components);
  const asrState = record(status?.diagnostics?.asr);
  const engineRows = Array.isArray(status?.engines) ? status.engines : [];
  const routeActive = Boolean(status?.voice_session_active || status?.capture_active);
  const micTestActive = Boolean(micTest || status?.mic_test_active);
  const metricRows = collectMetricRows(record(status?.diagnostics?.performance));
  const ezafeState = record(status?.diagnostics?.performance?.ezafe);
  const inputLevel = clampPercent(Number(levels.input_rms ?? levels.input ?? 0) * 100);
  const outputLevel = clampPercent(Number(levels.output_rms ?? levels.output ?? 0) * 100);
  const globalBusy = Boolean(busy) || installRequesting;
  const ttsBaseOptions = [
    { value: "piper", label: "Piper" },
    { value: "kitten", label: "Kitten" },
    { value: "gemini_cloud", label: "Gemini Cloud" }
  ];
  const ttsOptions = ttsEngineOptions(status?.tts_engines, ttsBaseOptions, t.unavailable);
  const unavailableTts = unavailableTtsEngines(status?.tts_engines, ttsBaseOptions);

  if (!connected) {
    return <section className="kira-voice-page" dir={fa ? "rtl" : "ltr"} aria-live="polite">
      <GlassPanel tier="frost" className="kira-voice-intro">
        <h1>{t.title}</h1>
        <p>{error || t.unavailable}</p>
        <small>{clientReady ? t.connecting : t.unavailable}</small>
        <GlassButton disabled={!clientReady || globalBusy} onClick={() => void load()}>{t.refresh}</GlassButton>
      </GlassPanel>
    </section>;
  }

  return <section className="kira-voice-page" dir={fa ? "rtl" : "ltr"}>
    <header className="kira-voice-header">
      <div><h1>{t.title}</h1><p>{t.subtitle}</p></div>
      <div className="kira-voice-actions">
        <span className={routeActive ? "kira-voice-dot is-active" : "kira-voice-dot"} />
        <small>{t.connected}</small>
        <GlassButton disabled={globalBusy} onClick={() => void load()}>{t.refresh}</GlassButton>
      </div>
    </header>

    {error && <GlassPanel tier="frost" className="kira-voice-alert" role="alert"><strong>{t.error}</strong><p>{error}</p></GlassPanel>}
    {hotplugNote && <p className="kira-voice-note" role="status">{hotplugNote}</p>}

    <div className="kira-voice-grid">
      <GlassPanel tier="frost" className="kira-voice-card">
        <h2>{t.route}</h2>
        <GlassSegmented label={t.route} value={selectedRoute}
          options={[{value:"local",label:t.local},{value:"gemini_live",label:t.live}]}
          onChange={value => setSettings(previous => ({ ...previous, voice_engine: value }))} />
        <p>{selectedRoute === "local" ? t.routeLocalHelp : t.routeLiveHelp}</p>
        <div className="kira-voice-route-state">
          <strong>{routeActive ? t.active : t.idle}</strong>
          <span>{activeRoute === "gemini_live" ? t.live : t.local}</span>
        </div>
        {status?.route?.reason && <small>{t.routeReason}: {String(status.route.reason)}</small>}
        <div className="kira-voice-actions">
          <GlassButton tone="accent" disabled={globalBusy || routeActive || micTestActive || status?.speaker_active} onClick={() => void setRoute(selectedRoute)}>{t.start}</GlassButton>
          <GlassButton tone="quiet" disabled={globalBusy || !routeActive} onClick={() => void stopRoute()}>{t.stop}</GlassButton>
          <GlassButton tone="quiet" disabled={globalBusy || !routeActive || activeRoute !== "local"} aria-pressed={muted} onClick={() => void toggleMute()}>{muted ? t.unmute : t.mute}</GlassButton>
        </div>
        {routeActive && activeRoute !== "local" && <small>{t.muteUnavailable}</small>}
      </GlassPanel>

      <GlassPanel tier="frost" className="kira-voice-card">
        <h2>{t.devices}</h2>
        <div className="kira-voice-field">
          <span>{t.input}</span>
          <GlassSelect value={String(settings.mic_device || inputDevices.find(item => item.selected)?.setting_value || "")}
            options={inputDevices.map(item => ({value:String(item.setting_value),label:deviceLabel(item)}))}
            label={t.choose} dir="auto" disabled={globalBusy || !inputDevices.length}
            onChange={value => void selectDevice("input", value)} />
        </div>
        <div className="kira-voice-field">
          <span>{t.output}</span>
          <GlassSelect value={String(settings.output_device || outputDevices.find(item => item.selected)?.setting_value || "")}
            options={outputDevices.map(item => ({value:String(item.setting_value),label:deviceLabel(item)}))}
            label={t.choose} dir="auto" disabled={globalBusy || !outputDevices.length}
            onChange={value => void selectDevice("output", value)} />
        </div>
        {!inputDevices.length && !outputDevices.length && <small>{deviceInventoryAvailable === false ? t.unavailable : t.noDevices}</small>}
        <h3>{t.micTest}</h3>
        <GlassButton disabled={Boolean(busy) || Boolean(routeActive) || Boolean(status?.speaker_active)} onClick={() => void toggleMicTest()}>
          {micTestActive ? t.stopMicTest : t.startMicTest}
        </GlassButton>
        <div className="kira-voice-level">
          <span>{t.inputLevel}</span><GlassProgress value={inputLevel} label={t.inputLevel} />
          <span>{t.outputLevel}</span><GlassProgress value={outputLevel} label={t.outputLevel} />
        </div>
      </GlassPanel>

      <GlassPanel tier="frost" className="kira-voice-card">
        <h2>{t.recognition}</h2>
        <GlassSelect value={asrEngine}
          options={catalog.map(item => ({value:String(item.id),label:String(item.label || item.id)}))}
          label={t.asrEngine} dir="ltr" disabled={globalBusy || !catalog.length}
          onChange={value => {
            const engine = catalog.find(item => item.id === value);
            const values = { local_voice_asr_backend: value };
            if (engine?.default_model) values.local_voice_asr_model = engine.default_model;
            void saveMany(values);
          }} />
        <GlassSelect value={String(settings.local_voice_asr_model || selectedEngine?.default_model || "")}
          options={modelOptions} label={t.asrModel} dir="ltr" disabled={globalBusy || !modelOptions.length}
          onChange={value => void save("local_voice_asr_model", value)} />
        <div className="kira-voice-status-line">
          <span className={asrState.ready ? "is-ready" : "is-warning"}>{asrState.ready ? t.ready : t.notReady}</span>
          <small>{String(asrState.error_code || asrState.state || t.unknown)}</small>
        </div>
        <p className="kira-voice-note">{t.capabilities}: {(engineRows.find(item => item.engine_id === asrEngine)?.capabilities || []).join(", ") || "—"}</p>
        {!catalogAvailable && <small>{t.noCatalog}</small>}
        <GlassButton disabled={globalBusy || modelInstalling || installRequesting || routeActive || !catalogAvailable || !modelOptions.length} onClick={() => void startInstall()}>{t.install}</GlassButton>
        {modelInstalling && <GlassButton tone="quiet" disabled={globalBusy} onClick={() => void cancelInstall()}>{t.cancelInstall}</GlassButton>}
      </GlassPanel>

      <GlassPanel tier="frost" className="kira-voice-card">
        <h2>{t.speech}</h2>
        <GlassSelect value={String(settings.default_tts_backend || "piper")}
          options={ttsOptions}
          label={t.ttsEngine} dir="ltr" disabled={globalBusy}
          onChange={value => {
            const values = { default_tts_backend: value };
            if (value === "piper" || value === "kitten") values.tts_engine = value;
            void saveMany(values);
          }} />
        {unavailableTts.length > 0 && <small>{t.ttsUnavailable} {unavailableTts.map(item => `${item.label} (${item.reason || "unavailable"})`).join("، ")}</small>}
        <div className="kira-voice-field">
          <span>{t.rate} · {Number(settings.voice_rate ?? 0)}</span>
          <GlassSlider min={-30} max={30} step={1} value={Number(settings.voice_rate ?? 0)}
            label={t.rate} disabled={globalBusy} onChange={value => void save("voice_rate", value)} />
        </div>
        <div className="kira-voice-field">
          <span>{t.volume} · {Number(settings.voice_volume ?? 0.9).toFixed(2)}</span>
          <GlassSlider min={0} max={1} step={0.05} value={Number(settings.voice_volume ?? 0.9)}
            label={t.volume} disabled={globalBusy} onChange={value => void save("voice_volume", value)} />
        </div>
        <div className="kira-voice-field">
          <span>{t.testText}</span>
          <GlassField aria-label={t.testText} value={sampleText} disabled={globalBusy} onChange={event => setSampleText(event.target.value)} />
        </div>
        <GlassButton tone="accent" disabled={globalBusy || !sampleText.trim()} onClick={() => void testVoice()}>{t.testVoice}</GlassButton>
        {settingSwitch("speak_replies", t.speakReplies)}
        {settingSwitch("stream_speech", t.streamSpeech)}
        {settingSwitch("local_voice_tts", t.localTTS)}
      </GlassPanel>

      <GlassPanel tier="flat" className="kira-voice-card kira-voice-character-profiles">
        <h2>{t.characterVoices}</h2>
        <p className="kira-voice-note">{t.profileNote}</p>
        <GlassSelect value={selectedCharacterId}
          options={characters.map(character => ({ value: character.id, label: String(character.name || character.id) }))}
          label={t.character} dir="auto" disabled={globalBusy || profileBusy || !characters.length}
          onChange={value => setSelectedCharacterId(value)} />
        <GlassSelect value={profileDraft.engine || "__global__"}
          options={[
            { value: "__global__", label: t.inheritGlobal },
            ...ttsOptions
          ]}
          label={t.engine} dir="ltr" disabled={globalBusy || profileBusy || !selectedCharacterId}
          onChange={value => setProfileDraft(previous => ({ ...previous, engine: value === "__global__" ? "" : value }))} />
        <div className="kira-voice-field">
          <span>{t.voiceId}</span>
          <GlassField value={profileDraft.voice_id} disabled={globalBusy || profileBusy || !selectedCharacterId}
            placeholder={fa ? "مثلاً mana یا مسیر فایل مدل" : "e.g. mana or a model file path"} aria-label={t.voiceId} dir="ltr"
            onChange={event => setProfileDraft(previous => ({ ...previous, voice_id: event.target.value }))} />
        </div>
        {profileDraft.engine === "kitten" && <div className="kira-voice-field">
          <span>{t.model}</span>
          <GlassField value={profileDraft.model} disabled={globalBusy || profileBusy || !selectedCharacterId}
            placeholder="mini" aria-label={t.model} dir="ltr"
            onChange={event => setProfileDraft(previous => ({ ...previous, model: event.target.value }))} />
        </div>}
        <div className="kira-voice-actions">
          <GlassButton tone="accent" disabled={globalBusy || profileBusy || !selectedCharacterId}
            onClick={() => void saveCharacterProfile(profileDraft)}>{t.saveProfile}</GlassButton>
          <GlassButton tone="quiet" disabled={globalBusy || profileBusy || !selectedCharacterId}
            onClick={() => void saveCharacterProfile({})}>{t.useGlobal}</GlassButton>
        </div>
        {profileBusy && <small>{t.profileLoading}</small>}
        {profileMessage && <small role="status">{profileMessage}</small>}
        {profileError && <small role="alert" className="kira-voice-error">{profileError}</small>}
      </GlassPanel>

      <GlassPanel tier="frost" className="kira-voice-card">
        <h2>{t.gemini}</h2>
        <div className="kira-voice-field">
          <span>{t.provider}</span>
          <GlassField aria-label={t.provider} value={String(settings.gemini_live_provider || "")} disabled={globalBusy}
            onChange={event => setSettings(previous => ({...previous,gemini_live_provider:event.target.value}))}
            onBlur={() => void save("gemini_live_provider", String(settings.gemini_live_provider || ""))} />
        </div>
        <div className="kira-voice-field">
          <span>{t.model}</span>
          <GlassField aria-label={t.model} value={String(settings.gemini_live_model || "")} disabled={globalBusy}
            onChange={event => setSettings(previous => ({...previous,gemini_live_model:event.target.value}))}
            onBlur={() => void save("gemini_live_model", String(settings.gemini_live_model || ""))} />
        </div>
        <GlassSelect value={String(settings.gemini_voice || "Zephyr")}
          options={GEMINI_VOICES.map(value => ({value,label:value}))}
          label={t.geminiVoice} dir="ltr" disabled={globalBusy} onChange={value => void save("gemini_voice", value)} />
        {settingSwitch("voice_local_fallback", t.fallback)}
        {settingSwitch("gemini_live_proactive_audio", t.proactive)}
      </GlassPanel>

      <GlassPanel tier="frost" className="kira-voice-card">
        <h2>{t.diagnostics}</h2>
        <div className="kira-voice-backend">
          <span>{t.backend}: {backendState.selected === "rust" ? t.rust : backendState.selected === "python" ? t.python : t.unavailable}</span>
          <small>{backendState.reason || (backendState.available ? t.available : t.unavailable)}</small>
          <GlassSegmented label={t.switchBackend} value={backendState.selected || "rust"} disabled
            options={[{value:"python",label:t.python},{value:"rust",label:t.rust}]} />
          <small>{t.backendUnavailable}</small>
        </div>
        <h3>{fa ? "وضعیت موتورهای صوتی" : "Audio engine status"}</h3>
        {engineRows.map((item,index) => <div className="kira-voice-native-row" key={String(item.engine_id || item.name || index)}>
          <span>{String(item.name || item.engine_id || "Voice engine")}</span>
          <small>{item.ready ? t.ready : String(item.state || t.unavailable)} · {String(item.error_code || item.error_message || (item.capabilities || []).join(", ") || "")}</small>
        </div>)}
        <h3>{t.ezafe}</h3>
        <div className="kira-voice-native-row">
          <span>{ezafeState.backend || t.unknown}</span>
          <small>{ezafeState.enabled ? t.active : t.inactive} · {ezafeState.loaded ? t.loaded : t.notLoaded}
            {ezafeState.error ? " · " + String(ezafeState.error) : ""}
          </small>
        </div>
        <h3>{t.native}</h3>
        {Object.entries(nativeComponents).map(([name,value]) => <div className="kira-voice-native-row" key={name}>
          <span>{name}</span><small>{value.effective ? t.active : (value.available ? t.inactive : t.unavailable)} · {String(value.reason || value.source || "")}</small>
        </div>)}
        <h3>{fa ? "معیارهای عملکرد موجود" : "Available runtime telemetry"}</h3>
        {metricRows.length ? metricRows.map(item => <div className="kira-voice-native-row" key={item.key}>
          <span>{item.key}</span><small>{item.value}</small>
        </div>) : <small>{fa ? "هنوز نمونه‌ی اندازه‌گیری‌شده‌ای از Runtime دریافت نشده است." : "No runtime metric samples have been reported yet."}</small>}
        <GlassButton disabled={globalBusy} onClick={() => void copyDiagnostics()}>{t.copy}</GlassButton>
        <p className="kira-voice-note">{t.profileNote}</p>
      </GlassPanel>

      <GlassPanel tier="frost" className="kira-voice-card">
        <h2>{t.wav}</h2>
        <div className="kira-voice-field">
          <span>{t.chooseWav}</span>
          <input type="file" aria-label={t.chooseWav} accept=".wav,audio/wav" disabled={globalBusy || transcribing}
            onChange={event => {
              setWavFile(event.target.files?.[0] || null);
              setWavConsent(false);
              setTranscript("");
              setError("");
            }} />
        </div>
        <p className="kira-voice-note">{t.wavLocalOnly}</p>
        <label className="kira-voice-field">
          <input type="checkbox" checked={wavConsent} disabled={globalBusy || transcribing || !wavFile}
            onChange={event => setWavConsent(event.target.checked)} />
          <span>{t.wavConsent}</span>
        </label>
        <small>{selectedModelInstalled ? t.modelInstalled : t.modelMissing}</small>
        <GlassButton disabled={globalBusy || !wavFile || !wavConsent || !selectedModelInstalled || transcribing}
          onClick={() => void transcribeWav()}>{transcribing ? t.transcribing : t.transcribe}</GlassButton>
        {transcript && <div className="kira-voice-transcript"><strong>{t.transcript}</strong><p>{transcript}</p></div>}
        {transcribing && <small>{t.transcriptPending}</small>}
      </GlassPanel>

      <GlassPanel tier="frost" className="kira-voice-card kira-voice-card--advanced">
        <h2>{t.settings}</h2>
        {settingSwitch("realtime_asr_enabled", t.realtime)}
        {settingSwitch("local_voice_asr", t.localASR)}
        {settingSwitch("barge_in", t.barge)}
        <div className="kira-voice-field">
          <span>{t.inputLevel} · {Number(settings.mic_gain ?? 100)}%</span>
          <GlassSlider min={50} max={300} step={5} value={Number(settings.mic_gain ?? 100)}
            label={t.inputLevel} disabled={globalBusy} onChange={value => void save("mic_gain", value)} />
        </div>
        <div className="kira-voice-field">
          <span>{t.input} sensitivity · {Number(settings.mic_sensitivity ?? 100)}%</span>
          <GlassSlider min={50} max={200} step={5} value={Number(settings.mic_sensitivity ?? 100)}
            label={t.input + " sensitivity"} disabled={globalBusy} onChange={value => void save("mic_sensitivity", value)} />
        </div>
        <div className="kira-voice-field">
          <span>Wake timeout · {Number(settings.wake_timeout ?? 25)} s</span>
          <GlassSlider min={5} max={120} step={1} value={Number(settings.wake_timeout ?? 25)}
            label="Wake timeout" disabled={globalBusy} onChange={value => void save("wake_timeout", value)} />
        </div>
        {lastSaved && <p className="kira-voice-note" role="status">{t.saved}: {lastSaved}</p>}
      </GlassPanel>
    </div>

    {localTranscript && <GlassPanel tier="frost" className="kira-voice-card">
      <h2>{fa ? "متن گفتار محلی" : "Local voice transcript"}</h2>
      <p>{localTranscript}</p>
      {voiceSubmissionStatus && <small role="status">{voiceSubmissionStatus}</small>}
    </GlassPanel>}

    <GlassPanel tier="frost" className="kira-voice-events">
      <h2>{t.events}</h2>
      {!events.length && <small>{t.noEvents}</small>}
      {events.map((item,index) => <div className="kira-voice-event" key={String(item.timestamp)+"-"+index}>
        <strong>{eventTitle(item)}</strong>
        <small>{item.timestamp ? new Date(Number(item.timestamp) * 1000).toLocaleTimeString(locale) : ""}</small>
        <p>{String(record(item.details).message || record(item.details).reason || "")}</p>
      </div>)}
    </GlassPanel>
  </section>;
}
