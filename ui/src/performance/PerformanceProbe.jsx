import React, { useEffect, useRef, useState } from "react";

const PHASES = [
  "startup",
  "idle-visible",
  "idle-hidden",
  "chat-scroll",
  "chat-typing",
  "page-switch",
  "streaming-chat",
  "dpi-100",
  "dpi-125",
  "dpi-150",
  "glass-flat",
  "glass-frost",
  "glass-refraction",
  "long-session-soak"
];

const labels = {
  fa: {
    title: "اندازه‌گیری عملکرد UI",
    open: "Performance",
    hint: "گزارش محلی مرورگر؛ CPU و GPU ویندوز را با اسکریپت جداگانه ثبت کن.",
    phase: "مرحله اندازه‌گیری",
    notes: "شرح بار کاری / یادداشت",
    tier: "Glass tier آزمایشی",
    start: "شروع ثبت",
    stop: "پایان و ساخت گزارش",
    close: "بستن",
    download: "دریافت JSON",
    running: "در حال ثبت داده‌ها...",
    ready: "آماده ثبت",
    noReport: "هنوز گزارشی ساخته نشده است.",
    shortcut: "میان‌بر: Ctrl + Alt + Shift + P",
    frames: "فریم‌های ثبت‌شده",
    p95: "Frame P95",
    dropped: "بیش از 16.7ms",
    longTasks: "Long taskها",
    stream: "تکه‌های Stream",
    tierFlat: "Flat",
    tierFrost: "Frost",
    tierRefraction: "Refraction",
    help: "برای هر بار کاری یک گزارش جدا ذخیره کن. هنگام اندازه‌گیری، پنل را ببند تا خودش جزو بار UI نباشد."
  },
  en: {
    title: "UI performance capture",
    open: "Performance",
    hint: "Local browser report. Capture Windows CPU/GPU with the companion PowerShell sampler.",
    phase: "Measurement phase",
    notes: "Workload notes",
    tier: "Test glass tier",
    start: "Start capture",
    stop: "Stop and build report",
    close: "Close",
    download: "Download JSON",
    running: "Recording...",
    ready: "Ready",
    noReport: "No report captured yet.",
    shortcut: "Shortcut: Ctrl + Alt + Shift + P",
    frames: "Frames sampled",
    p95: "Frame P95",
    dropped: "Over 16.7ms",
    longTasks: "Long tasks",
    stream: "Stream chunks",
    tierFlat: "Flat",
    tierFrost: "Frost",
    tierRefraction: "Refraction",
    help: "Save a separate report for each workload. Close this panel while recording so the panel itself is not part of the UI workload."
  }
};

function boundedPush(items, value, limit = 20000) {
  if (items.length < limit) items.push(value);
}

function percentile(values, fraction) {
  if (!values.length) return null;
  const sorted = values.slice().sort((a, b) => a - b);
  const index = Math.min(sorted.length - 1, Math.max(0, Math.ceil(fraction * sorted.length) - 1));
  return sorted[index];
}

function summarize(values) {
  if (!values.length) return { count: 0, p50: null, p95: null, p99: null, max: null, mean: null };
  const sum = values.reduce((total, value) => total + value, 0);
  return {
    count: values.length,
    p50: percentile(values, 0.50),
    p95: percentile(values, 0.95),
    p99: percentile(values, 0.99),
    max: Math.max(...values),
    mean: sum / values.length
  };
}

function navigationSnapshot() {
  const entry = /** @type {any} */ (performance.getEntriesByType("navigation")[0]);
  if (!entry) return null;
  return {
    type: entry.type,
    domInteractiveMs: entry.domInteractive || null,
    domContentLoadedMs: entry.domContentLoadedEventEnd || null,
    loadEventMs: entry.loadEventEnd || null,
    responseStartMs: entry.responseStart || null,
    transferSizeBytes: Number.isFinite(entry.transferSize) ? entry.transferSize : null
  };
}

function buildReport(active, endedAt) {
  const frameSummary = summarize(active.frameIntervals);
  const latency = Object.fromEntries(
    Object.entries(active.latencies).map(([name, values]) => [name, summarize(values)])
  );
  const streamSpanMs = active.streamFirstAt !== null && active.streamLastAt !== null
    ? Math.max(0, active.streamLastAt - active.streamFirstAt) : null;
  const heap = /** @type {any} */ (performance).memory;
  const memory = heap ? {
    usedJsHeapSizeBytes: heap.usedJSHeapSize,
    totalJsHeapSizeBytes: heap.totalJSHeapSize,
    jsHeapSizeLimitBytes: heap.jsHeapSizeLimit
  } : null;
  const nav = navigationSnapshot();
  const paint = performance.getEntriesByType("paint").map(entry => ({
    name: entry.name,
    startTimeMs: entry.startTime,
    durationMs: entry.duration
  }));

  return {
    schema: "kira.ui.performance.v1",
    phase: active.phase,
    notes: active.notes,
    glassTier: active.glassTier,
    startedAt: active.startedAt,
    endedAt,
    durationMs: Math.max(0, performance.now() - active.startedPerf),
    environment: {
      userAgent: navigator.userAgent,
      platform: navigator.platform || null,
      language: navigator.language,
      direction: document.documentElement.dir || null,
      visibilityAtStart: active.visibilityAtStart,
      devicePixelRatio: window.devicePixelRatio || null,
      viewport: { width: window.innerWidth, height: window.innerHeight },
      screen: {
        width: window.screen?.width || null,
        height: window.screen?.height || null,
        availableWidth: window.screen?.availWidth || null,
        availableHeight: window.screen?.availHeight || null,
        colorDepth: window.screen?.colorDepth || null
      },
      navigation: nav,
      jsMemory: memory,
      longTaskObserverSupported: active.longTaskObserverSupported,
      eventTimingObserverSupported: active.eventTimingObserverSupported
    },
    frame: {
      ...frameSummary,
      over16_7ms: active.frameIntervals.filter(value => value > 16.7).length,
      over33_3ms: active.frameIntervals.filter(value => value > 33.3).length,
      thresholdsNote: "16.7ms and 33.3ms are nominal 60Hz frame-budget markers, not refresh-rate detection."
    },
    interactionToNextFrameMs: latency,
    longTasksMs: summarize(active.longTasks),
    eventTimingMs: summarize(active.eventTimings),
    streaming: {
      chunks: active.streamChunks,
      spanMs: streamSpanMs,
      chunksPerSecond: streamSpanMs && streamSpanMs > 0 ? active.streamChunks / (streamSpanMs / 1000) : null,
      chunkToNextFrameMs: summarize(active.latencies.streaming)
    },
    visibilityChanges: active.visibilityChanges
  };
}

function makeRecorder(phase, notes, glassTier) {
  const active = {
    phase,
    notes,
    glassTier,
    startedAt: new Date().toISOString(),
    startedPerf: performance.now(),
    visibilityAtStart: document.visibilityState,
    frameIntervals: [],
    longTasks: [],
    eventTimings: [],
    latencies: { typing: [], scroll: [], navigation: [], streaming: [] },
    visibilityChanges: [],
    streamChunks: 0,
    streamFirstAt: null,
    streamLastAt: null,
    pendingNavigationAt: null,
    lastFrameAt: null,
    rafId: 0,
    observer: null,
    eventObserver: null,
    longTaskObserverSupported: false,
    eventTimingObserverSupported: false,
    listeners: []
  };

  const addListener = (target, name, handler, options) => {
    target.addEventListener(name, handler, options);
    active.listeners.push(() => target.removeEventListener(name, handler, options));
  };

  const queueNextFrameLatency = (kind, eventTime) => {
    if (document.visibilityState !== "visible") return;
    requestAnimationFrame(() => {
      if (document.visibilityState !== "visible") return;
      boundedPush(active.latencies[kind], Math.max(0, performance.now() - eventTime));
    });
  };

  const onInput = event => {
    const target = event.target;
    if (!(target instanceof Element) || target.closest(".kira-performance-probe")) return;
    if (target.matches("input:not([type='file']), textarea, [contenteditable='true']")) {
      queueNextFrameLatency("typing", performance.now());
    }
  };

  const onScroll = event => {
    const target = event.target;
    if (!(target instanceof Element) || target.closest(".kira-performance-probe")) return;
    if (target.closest(".kira-message-viewport, .kira-conversation-list, .kira-domain-json, .kira-settings__list")) {
      queueNextFrameLatency("scroll", performance.now());
    }
  };

  const onClick = event => {
    const target = event.target;
    if (!(target instanceof Element) || target.closest(".kira-performance-probe")) return;
    if (target.closest(".nav button")) active.pendingNavigationAt = performance.now();
  };

  const onPageActivated = () => {
    if (active.pendingNavigationAt === null) return;
    queueNextFrameLatency("navigation", active.pendingNavigationAt);
    active.pendingNavigationAt = null;
  };

  const onStreamChunk = () => {
    const now = performance.now();
    active.streamChunks += 1;
    if (active.streamFirstAt === null) active.streamFirstAt = now;
    active.streamLastAt = now;
    queueNextFrameLatency("streaming", now);
  };

  let frameTick = now => {
    active.rafId = 0;
    if (document.visibilityState !== "visible") {
      active.lastFrameAt = null;
      return;
    }
    if (active.lastFrameAt !== null) {
      const interval = now - active.lastFrameAt;
      if (Number.isFinite(interval) && interval > 0) boundedPush(active.frameIntervals, interval);
    }
    active.lastFrameAt = now;
    active.rafId = requestAnimationFrame(frameTick);
  };

  const onVisibility = () => {
    boundedPush(active.visibilityChanges, {
      atMs: performance.now() - active.startedPerf,
      state: document.visibilityState
    }, 1000);
    if (document.visibilityState === "visible") {
      if (!active.rafId) active.rafId = requestAnimationFrame(frameTick);
    } else {
      if (active.rafId) cancelAnimationFrame(active.rafId);
      active.rafId = 0;
      active.lastFrameAt = null;
    }
  };

  addListener(document, "input", onInput, true);
  addListener(document, "scroll", onScroll, true);
  addListener(document, "click", onClick, true);
  addListener(document, "visibilitychange", onVisibility);
  addListener(window, "kira-page-activated", onPageActivated);
  addListener(window, "kira-performance-stream-chunk", onStreamChunk);

  if (typeof PerformanceObserver !== "undefined") {
    const supported = PerformanceObserver.supportedEntryTypes || [];
    active.longTaskObserverSupported = supported.includes("longtask");
    active.eventTimingObserverSupported = supported.includes("event");
    if (active.longTaskObserverSupported) {
      active.observer = new PerformanceObserver(list => {
        for (const entry of list.getEntries()) boundedPush(active.longTasks, entry.duration);
      });
      active.observer.observe({ type: "longtask", buffered: false });
    }
    if (active.eventTimingObserverSupported) {
      try {
        active.eventObserver = new PerformanceObserver(list => {
          for (const entry of list.getEntries()) {
            if (/** @type {any} */ (entry).interactionId > 0 || entry.duration >= 16) {
              boundedPush(active.eventTimings, entry.duration);
            }
          }
        });
        active.eventObserver.observe({ type: "event", buffered: false, durationThreshold: 16 });
      } catch {
        active.eventTimingObserverSupported = false;
      }
    }
  }

  if (document.visibilityState === "visible") active.rafId = requestAnimationFrame(frameTick);
  return active;
}

function stopRecorder(active) {
  if (!active) return null;
  cancelAnimationFrame(active.rafId);
  if (active.observer) active.observer.disconnect();
  if (active.eventObserver) active.eventObserver.disconnect();
  for (const remove of active.listeners) remove();
  return buildReport(active, new Date().toISOString());
}

export default function PerformanceProbe({ locale = "en" }) {
  const fa = locale === "fa";
  const t = fa ? labels.fa : labels.en;
  const [open, setOpen] = useState(false);
  const [phase, setPhase] = useState("idle-visible");
  const [notes, setNotes] = useState("");
  const [glassTier, setGlassTier] = useState("refraction");
  const [report, setReport] = useState(null);
  const [recording, setRecording] = useState(false);
  const recorderRef = useRef(null);
  const panelRef = useRef(null);

  useEffect(() => {
    const onKeyDown = event => {
      if (event.ctrlKey && event.altKey && event.shiftKey && event.key.toLowerCase() === "p") {
        event.preventDefault();
        setOpen(value => !value);
      }
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, []);

  useEffect(() => {
    const root = document.documentElement;
    root.dataset.kiraGlassTier = glassTier;
    window.dispatchEvent(new CustomEvent("kira-glass-tier-change", { detail: { tier: glassTier } }));
    return () => {
      delete root.dataset.kiraGlassTier;
    };
  }, [glassTier]);

  useEffect(() => () => {
    if (recorderRef.current) stopRecorder(recorderRef.current);
  }, []);

  useEffect(() => {
    if (!open) return undefined;
    const panel = panelRef.current;
    const previousFocus = document.activeElement instanceof HTMLElement ? document.activeElement : null;
    const focusable = () => [...(panel?.querySelectorAll(
      'button:not(:disabled), input:not(:disabled), select:not(:disabled), textarea:not(:disabled), [tabindex]:not([tabindex="-1"])'
    ) ?? [])].filter(element =>
      element instanceof HTMLElement &&
      !element.closest('[inert], [aria-hidden="true"]') &&
      element.getClientRects().length > 0
    );
    const items = focusable();
    (items[0] ?? panel)?.focus();

    const onKeyDown = event => {
      if (event.key === "Escape") {
        event.preventDefault();
        setOpen(false);
        return;
      }
      if (event.key !== "Tab" || !panel) return;
      const currentItems = focusable();
      if (!currentItems.length) {
        event.preventDefault();
        panel.focus();
        return;
      }
      const index = currentItems.indexOf(document.activeElement);
      if (event.shiftKey && (index === 0 || index < 0)) {
        event.preventDefault();
        currentItems[currentItems.length - 1].focus();
      } else if (!event.shiftKey && (index === currentItems.length - 1 || index < 0)) {
        event.preventDefault();
        currentItems[0].focus();
      }
    };
    const onFocusIn = event => {
      if (!panel || panel.contains(event.target)) return;
      (focusable()[0] ?? panel).focus();
    };
    document.addEventListener("keydown", onKeyDown);
    document.addEventListener("focusin", onFocusIn);
    return () => {
      document.removeEventListener("keydown", onKeyDown);
      document.removeEventListener("focusin", onFocusIn);
      if (previousFocus?.isConnected) previousFocus.focus();
    };
  }, [open]);

  const start = () => {
    if (recorderRef.current) return;
    setReport(null);
    recorderRef.current = makeRecorder(phase, notes.trim(), glassTier);
    setRecording(true);
    setOpen(false);
  };

  const stop = () => {
    const active = recorderRef.current;
    if (!active) return;
    const next = stopRecorder(active);
    recorderRef.current = null;
    setReport(next);
    setRecording(false);
    setOpen(true);
  };

  const download = () => {
    if (!report) return;
    const blob = new Blob([JSON.stringify(report, null, 2)], { type: "application/json" });
    const url = URL.createObjectURL(blob);
    const anchor = document.createElement("a");
    const stamp = new Date().toISOString().replace(/[:.]/g, "-");
    anchor.href = url;
    anchor.download = `kira-ui-${report.phase}-${stamp}.json`;
    document.body.appendChild(anchor);
    anchor.click();
    anchor.remove();
    window.setTimeout(() => URL.revokeObjectURL(url), 1000);
  };

  return <>
    <button type="button" className="kira-performance-trigger" onClick={() => setOpen(value => !value)}
      aria-haspopup="dialog" aria-expanded={open} aria-label={t.title}>
      {recording ? "●" : "◷"} <span>{t.open}</span>
    </button>
    {open && <div className="kira-performance-probe__backdrop" onMouseDown={event => {
      if (event.target === event.currentTarget) setOpen(false);
    }}>
      <section ref={panelRef} className="kira-performance-probe" role="dialog" aria-modal="true" aria-labelledby="kira-performance-title" dir={fa ? "rtl" : "ltr"} tabIndex={-1}>
        <header>
          <div><small>AONE · UI TASK 8</small><h2 id="kira-performance-title">{t.title}</h2></div>
          <button type="button" onClick={() => setOpen(false)} aria-label={t.close}>×</button>
        </header>
        <p>{t.hint}</p>
        <label>
          <span>{t.phase}</span>
          <select value={phase} disabled={recording} onChange={event => setPhase(event.target.value)}>
            {PHASES.map(value => <option value={value} key={value}>{value}</option>)}
          </select>
        </label>
        <label>
          <span>{t.tier}</span>
          <select value={glassTier} disabled={recording} onChange={event => setGlassTier(event.target.value)}>
            <option value="flat">{t.tierFlat}</option>
            <option value="frost">{t.tierFrost}</option>
            <option value="refraction">{t.tierRefraction}</option>
          </select>
        </label>
        <label>
          <span>{t.notes}</span>
          <textarea value={notes} disabled={recording} rows={3} onChange={event => setNotes(event.target.value)} />
        </label>
        <p className="kira-performance-probe__hint">{t.help}</p>
        {recording
          ? <div className="kira-performance-probe__status" role="status" aria-live="polite">
              <span className="is-recording" /> {t.running}
            </div>
          : <button type="button" className="kira-performance-probe__primary" onClick={start}>{t.start}</button>}
        {report
          ? <div className="kira-performance-probe__results" aria-live="polite">
              <div><span>{t.frames}</span><strong>{report.frame.count}</strong></div>
              <div><span>{t.p95}</span><strong>{report.frame.p95 === null ? "—" : report.frame.p95.toFixed(2) + " ms"}</strong></div>
              <div><span>{t.dropped}</span><strong>{report.frame.over16_7ms}</strong></div>
              <div><span>{t.longTasks}</span><strong>{report.longTasksMs.count}</strong></div>
              <div><span>{t.stream}</span><strong>{report.streaming.chunks}</strong></div>
              <button type="button" className="kira-performance-probe__primary" onClick={download}>{t.download}</button>
            </div>
          : <p className="kira-performance-probe__empty">{t.noReport}</p>}
        <small>{t.shortcut}</small>
      </section>
    </div>}
    {recording && <button type="button" className="kira-performance-stop" onClick={stop}
      aria-label={t.stop}>{t.stop}</button>}
  </>;
}
