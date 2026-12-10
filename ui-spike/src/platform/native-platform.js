const SHORTCUTS = "CommandOrControl+Shift+Space";
const PAGE_SHORTCUTS = ["chat", "memories", "gallery", "settings", "voice"];
const MAX_CLIPBOARD_CHARS = 2_000_000;

function tauriApi() {
  return typeof window === "undefined" ? null : window.__TAURI__ || null;
}

export function getCurrentWindow() {
  return tauriApi()?.window?.getCurrentWindow?.() || null;
}

function safeText(value, maxLength) {
  return String(value ?? "").replace(/[\u0000-\u0008\u000B\u000C\u000E-\u001F\u007F]/g, "").slice(0, maxLength);
}

export async function writeClipboardText(value) {
  const clipboard = tauriApi()?.clipboardManager;
  if (typeof clipboard?.writeText !== "function") throw new Error("Native clipboard is unavailable.");
  await clipboard.writeText(safeText(value, MAX_CLIPBOARD_CHARS));
  return true;
}

export async function readClipboardText() {
  const clipboard = tauriApi()?.clipboardManager;
  if (typeof clipboard?.readText !== "function") throw new Error("Native clipboard is unavailable.");
  const value = await clipboard.readText();
  return typeof value === "string" ? value.slice(0, MAX_CLIPBOARD_CHARS) : "";
}

export async function openNativeFiles(options = {}) {
  const open = tauriApi()?.dialog?.open;
  if (typeof open !== "function") throw new Error("Native file dialog is unavailable.");
  return await open({ multiple: true, directory: false, ...options });
}

export async function saveNativeFile(options = {}) {
  const save = tauriApi()?.dialog?.save;
  if (typeof save !== "function") throw new Error("Native save dialog is unavailable.");
  return await save(options);
}

export async function sendNativeNotification(title, body) {
  const notification = tauriApi()?.notification;
  if (typeof notification?.sendNotification !== "function") return false;
  let granted = await notification.isPermissionGranted();
  if (!granted) granted = (await notification.requestPermission()) === "granted";
  if (!granted) return false;
  await notification.sendNotification({ title: safeText(title, 96), body: safeText(body, 640) });
  return true;
}

function dispatchPageShortcut(pageId) {
  window.dispatchEvent(new CustomEvent("kira-shell-navigate", { detail: { pageId } }));
}

export function installNativePlatform() {
  const api = tauriApi();
  const win = getCurrentWindow();
  if (!api || !win) return false;

  let disposed = false;
  const unlisteners = [];
  const trackUnlisten = promise => {
    Promise.resolve(promise).then(unlisten => {
      if (typeof unlisten !== "function") return;
      if (disposed) unlisten();
      else unlisteners.push(unlisten);
    }).catch(() => {});
  };

  const applyScale = factor => {
    const value = Number(factor);
    if (!Number.isFinite(value) || value <= 0 || value > 8) return;
    document.documentElement.style.setProperty("--kira-dpi-scale", String(value));
  };
  Promise.resolve(win.scaleFactor()).then(applyScale).catch(() => {});
  if (typeof win.onScaleChanged === "function") {
    trackUnlisten(win.onScaleChanged(({ payload }) => applyScale(payload?.scaleFactor)));
  }

  const webview = api.webview?.getCurrentWebview?.();
  if (typeof webview?.onDragDropEvent === "function") {
    trackUnlisten(webview.onDragDropEvent(event => {
      const payload = event?.payload;
      if (payload?.type !== "drop" || !Array.isArray(payload.paths)) return;
      const paths = payload.paths.filter(path => typeof path === "string" && path.length > 0).slice(0, 5);
      if (paths.length) {
        window.dispatchEvent(new CustomEvent("kira-native-file-drop", {
          detail: { paths, position: payload.position || null }
        }));
      }
    }));
  }

  const onKeyDown = event => {
    const target = event.target;
    const editing = target instanceof HTMLElement &&
      (target.isContentEditable || /^(INPUT|TEXTAREA|SELECT)$/.test(target.tagName));
    const modified = event.ctrlKey || event.metaKey;
    if (modified && !event.altKey && event.key.toLowerCase() === "l") {
      event.preventDefault();
      document.querySelector("textarea[aria-label]")?.focus();
      return;
    }
    if (modified && !event.altKey && event.key === ",") {
      event.preventDefault();
      dispatchPageShortcut("settings");
      return;
    }
    if (modified && !event.altKey && /^[1-5]$/.test(event.key)) {
      event.preventDefault();
      dispatchPageShortcut(PAGE_SHORTCUTS[Number(event.key) - 1]);
      return;
    }
    if (event.key === "Escape" && !editing && !document.querySelector('[role="dialog"],[aria-modal="true"]')) {
      const stop = document.querySelector(".kira-send-button.is-stop");
      if (stop) {
        event.preventDefault();
        stop.click();
      }
    }
  };
  document.addEventListener("keydown", onKeyDown);

  const globalShortcut = api.globalShortcut;
  if (typeof globalShortcut?.register === "function") {
    Promise.resolve(globalShortcut.register(SHORTCUTS, async () => {
      try {
        if (await win.isVisible()) await win.hide();
        else {
          await win.show();
          await win.setFocus();
        }
      } catch {
        // The native window may be tearing down.
      }
    })).catch(() => {});
  }

  const existingShell = window.kiraShell && typeof window.kiraShell === "object" ? window.kiraShell : {};
  window.kiraShell = {
    ...existingShell,
    hasSystemTray: async () => Boolean(api.tray),
    showNotification: sendNativeNotification,
    copyText: async value => {
      try { return await writeClipboardText(value); }
      catch { return false; }
    },
    openFiles: openNativeFiles,
    saveFile: saveNativeFile,
    readClipboardText,
    updateSettings: async settings => {
      if (typeof api.event?.emit !== "function") return false;
      await api.event.emit("kira-native-settings", { close_to_tray: settings?.close_to_tray === true });
      return true;
    }
  };

  return () => {
    disposed = true;
    document.removeEventListener("keydown", onKeyDown);
    for (const unlisten of unlisteners.splice(0)) {
      try { unlisten(); } catch { /* Listener already released by window teardown. */ }
    }
    if (typeof globalShortcut?.unregister === "function") {
      void Promise.resolve(globalShortcut.unregister(SHORTCUTS)).catch(() => {});
    }
  };
}
