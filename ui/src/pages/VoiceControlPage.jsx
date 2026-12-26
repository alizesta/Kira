import React, { lazy, Suspense, useCallback, useEffect, useRef, useState } from "react";
import { GlassButton, GlassPanel, GlassSelect } from "@kira/glass";
import { ensureGeminiLiveSession, isGeminiLiveReady } from "@kira/settings";
import { call as callCore } from "../bridge/call.js";
import { useI18n } from "@kira/i18n";

const AdvancedVoicePage = lazy(() => import("./VoicePage.jsx"));

const WORDS = {
  fa: {
    title: "صدا",
    subtitle: "کنترل سادهٔ مکالمهٔ زندهٔ Gemini",
    connected: "اتصال به Core برقرار است",
    connectingCore: "در حال اتصال به Core…",
    refresh: "به‌روزرسانی",
    live: "Gemini Live",
    active: "فعال",
    connecting: "در حال اتصال",
    stopped: "متوقف",
    failed: "ناموفق",
    localActive: "نشست محلی فعال است",
    start: "شروع مکالمه",
    stop: "توقف مکالمه",
    microphone: "میکروفن",
    speaker: "بلندگو",
    chooseDevice: "انتخاب دستگاه",
    noDevices: "دستگاه سازگار پیدا نشد",
    deviceUnavailable: "فهرست دستگاه‌های صوتی در دسترس نیست.",
    busy: "در حال اجرا…",
    error: "خطا",
    advanced: "تنظیمات پیشرفته",
    advancedHint: "تنظیمات محلی، موتورهای ASR و TTS، پروفایل صدا و Diagnostics"
  },
  en: {
    title: "Voice",
    subtitle: "Simple controls for Gemini Live conversation",
    connected: "Connected to Core",
    connectingCore: "Connecting to Core…",
    refresh: "Refresh",
    live: "Gemini Live",
    active: "Active",
    connecting: "Connecting",
    stopped: "Stopped",
    failed: "Failed",
    localActive: "A Local session is active",
    start: "Start conversation",
    stop: "Stop conversation",
    microphone: "Microphone",
    speaker: "Speaker",
    chooseDevice: "Select device",
    noDevices: "No compatible device was found",
    deviceUnavailable: "The audio device inventory is unavailable.",
    busy: "Working…",
    error: "Error",
    advanced: "Advanced settings",
    advancedHint: "Local engines, ASR/TTS, voice profiles and diagnostics"
  }
};

const record = value => value && typeof value === "object" && !Array.isArray(value) ? value : {};

function normalizeDevices(value, settings = {}) {
  const snapshot = record(value);
  const devices = Array.isArray(value)
    ? value
    : Array.isArray(snapshot.devices) ? snapshot.devices : [];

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
      ...base,
      direction: "input",
      selected: settings.mic_device ? settings.mic_device === id : device.is_default_input === true
    });
    if (device.supports_output === true) rows.push({
      ...base,
      direction: "output",
      selected: settings.output_device ? settings.output_device === id : device.is_default_output === true
    });
    return rows;
  });
}

function endpointPayload(value) {
  const endpoint = record(value);
  return {
    name: String(endpoint.name || "").trim(),
    host_api: String(endpoint.host_api || "").trim(),
    index: endpoint.index
  };
}

function deviceLabel(device) {
  return String(device.label || device.endpoint?.name || device.setting_value || "Audio device");
}

export default function VoiceControlPage() {
  const { locale } = useI18n();
  const fa = locale === "fa";
  const t = WORDS[fa ? "fa" : "en"];
  const [status, setStatus] = useState(null);
  const [devices, setDevices] = useState([]);
  const [settings, setSettings] = useState({ mic_device: "", output_device: "" });
  const [connected, setConnected] = useState(false);
  const [loading, setLoading] = useState(true);
  const [busy, setBusy] = useState("");
  const [error, setError] = useState("");
  const [advancedOpen, setAdvancedOpen] = useState(false);
  const statusPollInFlight = useRef(false);
  // Set when a full load failed, so the first status poll that succeeds loads again.
  const reloadNeeded = useRef(false);

  const refresh = useCallback(async () => {
    setError("");
    try {
      const [nextStatus, snapshot, nextDevices] = await Promise.all([
        callCore("voice.status"),
        callCore("voice.settings_snapshot"),
        callCore("voice.devices")
      ]);
      const values = record(record(snapshot).values);
      setStatus(record(nextStatus));
      setSettings({ mic_device: String(values.mic_device || ""), output_device: String(values.output_device || "") });
      setDevices(normalizeDevices(nextDevices, values));
      setConnected(true);
      reloadNeeded.current = false;
    } catch (cause) {
      setConnected(false);
      reloadNeeded.current = true;
      setError(cause instanceof Error ? cause.message : t.deviceUnavailable);
    } finally {
      setLoading(false);
    }
  }, [t.deviceUnavailable]);

  useEffect(() => {
    void refresh();
  }, [refresh]);

  useEffect(() => {
    let active = true;
    const timer = window.setInterval(() => {
      if (statusPollInFlight.current) return;
      statusPollInFlight.current = true;
      void callCore("voice.status")
        .then(value => {
          if (!active) return;
          setStatus(record(value));
          if (reloadNeeded.current) { reloadNeeded.current = false; void refresh(); }
        })
        .catch(() => {})
        .finally(() => { statusPollInFlight.current = false; });
    }, 1200);
    return () => {
      active = false;
      window.clearInterval(timer);
    };
  }, [refresh]);

  const start = async () => {
    if (busy) return;
    setBusy("start");
    setError("");
    try {
      const result = await ensureGeminiLiveSession((command, payload = {}) => callCore(command, payload));
      setStatus(result.status);
    } catch (cause) {
      const message = cause instanceof Error ? cause.message : String(cause);
      setError(message);
      try { setStatus(record(await callCore("voice.status"))); } catch { /* Keep the original startup error. */ }
    } finally {
      setBusy("");
    }
  };

  const stop = async () => {
    if (busy) return;
    setBusy("stop");
    setError("");
    try {
      await callCore("voice.command", { operation: "stop_primary" });
      setStatus(record(await callCore("voice.status")));
    } catch (cause) {
      setError(cause instanceof Error ? cause.message : String(cause));
    } finally {
      setBusy("");
    }
  };

  const selectDevice = async (direction, value) => {
    if (busy) return;
    const device = devices.find(item =>
      item.direction === direction && String(item.setting_value) === String(value));
    if (!device?.endpoint || !Number.isInteger(device.endpoint.index)
      || !String(device.endpoint.host_api || "").trim()) return;

    setBusy("device");
    setError("");
    try {
      await callCore("voice.command", {
        operation: "select_devices",
        [direction === "input" ? "input_device" : "output_device"]: endpointPayload(device.endpoint)
      });
      await refresh();
    } catch (cause) {
      setError(cause instanceof Error ? cause.message : "Audio device selection failed.");
    } finally {
      setBusy("");
    }
  };

  const activeRoute = String(status?.active_route || "");
  const liveReady = isGeminiLiveReady(status);
  const opening = status?.opening === true;
  const hasSession = Boolean(activeRoute) || opening;
  const statusLabel = liveReady
    ? t.active
    : opening
      ? t.connecting
      : activeRoute === "local"
        ? t.localActive
        : status?.last_error_detail || status?.last_error_message || status?.last_error_code
          ? t.failed
          : t.stopped;
  const inputDevices = devices.filter(item => item.direction === "input" && item.available !== false
    && Number.isInteger(item.endpoint?.index) && String(item.endpoint?.host_api || "").trim());
  const outputDevices = devices.filter(item => item.direction === "output" && item.available !== false
    && Number.isInteger(item.endpoint?.index) && String(item.endpoint?.host_api || "").trim());
  const inputValue = String(settings.mic_device || inputDevices.find(item => item.selected)?.setting_value || "");
  const outputValue = String(settings.output_device || outputDevices.find(item => item.selected)?.setting_value || "");

  return <section className="kira-voice-page" dir={fa ? "rtl" : "ltr"}>
    <header className="kira-voice-header">
      <div>
        <h1>{t.title}</h1>
        <p>{t.subtitle}</p>
      </div>
      <div className="kira-voice-actions">
        <span className={liveReady ? "kira-voice-dot is-active" : "kira-voice-dot"} />
        <small>{connected ? t.connected : t.connectingCore}</small>
        <GlassButton disabled={Boolean(busy)} onClick={() => void refresh()}>{t.refresh}</GlassButton>
      </div>
    </header>

    {error && <GlassPanel tier="frost" className="kira-voice-alert" role="alert">
      <strong>{t.error}</strong><p>{error}</p>
    </GlassPanel>}

    <div className="kira-voice-grid">
      <GlassPanel tier="frost" className="kira-voice-card">
        <h2>{t.live}</h2>
        <div className="kira-voice-route-state">
          <strong>{statusLabel}</strong>
          <span>{t.live}</span>
        </div>
        {!liveReady && !opening && Boolean(status?.last_error_detail || status?.last_error_message || status?.last_error_code) &&
          <p className="kira-voice-error">{String(status?.last_error_detail || status?.last_error_message || status?.last_error_code)}</p>}
        <div className="kira-voice-actions">
          <GlassButton tone="accent" disabled={!connected || loading || Boolean(busy) || liveReady || opening || Boolean(activeRoute && activeRoute !== "gemini_live")}
            onClick={() => void start()}>{busy === "start" ? t.busy : t.start}</GlassButton>
          <GlassButton tone="quiet" disabled={!connected || loading || Boolean(busy) || !hasSession}
            onClick={() => void stop()}>{busy === "stop" ? t.busy : t.stop}</GlassButton>
        </div>
      </GlassPanel>

      <GlassPanel tier="frost" className="kira-voice-card">
        <h2>{t.microphone} / {t.speaker}</h2>
        <label className="kira-voice-field">
          <span>{t.microphone}</span>
          <GlassSelect value={inputValue}
            options={inputDevices.map(item => ({ value: String(item.setting_value), label: deviceLabel(item) }))}
            label={t.chooseDevice} dir="auto"
            disabled={!connected || Boolean(busy) || hasSession || !inputDevices.length}
            onChange={value => void selectDevice("input", value)} />
        </label>
        <label className="kira-voice-field">
          <span>{t.speaker}</span>
          <GlassSelect value={outputValue}
            options={outputDevices.map(item => ({ value: String(item.setting_value), label: deviceLabel(item) }))}
            label={t.chooseDevice} dir="auto"
            disabled={!connected || Boolean(busy) || hasSession || !outputDevices.length}
            onChange={value => void selectDevice("output", value)} />
        </label>
        {!inputDevices.length && !outputDevices.length &&
          <small>{connected ? t.noDevices : t.deviceUnavailable}</small>}
      </GlassPanel>
    </div>

    <details className="kira-voice-advanced" onToggle={event => setAdvancedOpen(event.currentTarget.open)}>
      <summary className="kira-voice-note">
        <strong>{t.advanced}</strong>
        <small> · {t.advancedHint}</small>
      </summary>
      {advancedOpen && <Suspense fallback={<p className="kira-voice-note" role="status">{t.busy}</p>}>
        <AdvancedVoicePage />
      </Suspense>}
    </details>
  </section>;
}
