const SHORTCUTS = "CommandOrControl+Shift+K";
const CAPTURE_SHORTCUT = "Alt+S";
const PAGE_SHORTCUTS = ["chat", "memories", "gallery", "settings", "voice"];
import { readBooleanSetting } from "./native-settings.js";
import { isEditableKeyboardTarget } from "./native-keyboard.js";

const MAX_CLIPBOARD_CHARS = 2_000_000;
const MAX_ATTACHMENT_COUNT = 5;
// Keep in sync with ChatWorkspace.jsx; the IPC envelope is capped at 8 MiB.
const MAX_ATTACHMENT_TOTAL_BYTES = 3 * 1024 * 1024;
const MAX_IMAGE_ATTACHMENT_BYTES = 3 * 1024 * 1024;
const MAX_FILE_ATTACHMENT_BYTES = 2 * 1024 * 1024;
const IMAGE_EXTENSIONS = new Set([".png", ".jpg", ".jpeg", ".gif", ".webp"]);

export function tauriApi() {
  return typeof window === "undefined" ? null : /** @type {any} */ (window).__TAURI__ || null;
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

export async function saveNativeFile(options = {}) {
  const save = tauriApi()?.dialog?.save;
  if (typeof save !== "function") throw new Error("Native save dialog is unavailable.");
  return await save(options);
}

/**
 * Request explicit owner confirmation through the Tauri dialog adapter.
 * Returns undefined only when the native dialog API is unavailable.
 */
export async function requestNativeConfirmation(message) {
  const confirm = tauriApi()?.dialog?.confirm;
  if (typeof confirm !== "function") return undefined;
  const prompt = safeText(message, 4_000);
  // Ordinary per-action approval is informational. The optional grant to bypass future
  // confirmations is a materially broader permission and must remain a warning.
  const standingAccess = prompt.includes("Standing access:") || prompt.includes("دسترسی دائمی:");
  const result = await confirm(prompt, {
    title: "AOne",
    kind: standingAccess ? "warning" : "info",
  });
  if (typeof result !== "boolean") {
    throw new TypeError("The native approval dialog did not return a boolean.");
  }
  return result;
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

export async function toggleCompanionWindow() {
  const invoke = tauriApi()?.core?.invoke;
  if (typeof invoke !== "function") throw new Error("Native companion control is unavailable.");
  return await invoke("aone_companion_toggle");
}

export async function hideCompanionWindow() {
  const invoke = tauriApi()?.core?.invoke;
  if (typeof invoke !== "function") throw new Error("Native companion control is unavailable.");
  return await invoke("aone_companion_hide");
}

export async function focusMainWindow() {
  const invoke = tauriApi()?.core?.invoke;
  if (typeof invoke !== "function") throw new Error("Native main-window control is unavailable.");
  return await invoke("aone_main_focus");
}

function dispatchPageShortcut(pageId) {
  window.dispatchEvent(new CustomEvent("aone-shell-navigate", { detail: { pageId } }));
}


function fileNameFromPath(path) {
  return String(path).split(/[\\/]/).pop() || "dropped-file";
}

function isSupportedAttachment(name) {
  const input = /** @type {HTMLInputElement | null} */ (document.querySelector("input.aone-file-input"));
  const accepted = String(input?.accept || "").split(",").map(value => value.trim().toLowerCase()).filter(Boolean);
  if (!accepted.length) return true;
  const dot = name.lastIndexOf(".");
  const extension = dot >= 0 ? name.slice(dot).toLowerCase() : "";
  return accepted.includes(extension) || (accepted.includes("image/*") && IMAGE_EXTENSIONS.has(extension));
}

async function filesFromNativePaths(paths) {
  const fs = tauriApi()?.fs;
  if (typeof fs?.stat !== "function" || typeof fs?.readFile !== "function") {
    throw new Error("Scoped native file reading is unavailable.");
  }
  const files = [];
  let totalBytes = 0;
  for (const path of paths.slice(0, MAX_ATTACHMENT_COUNT)) {
    const metadata = await fs.stat(path);
    if (metadata?.isFile !== true) continue;
    const name = fileNameFromPath(path);
    if (!isSupportedAttachment(name)) {
      window.dispatchEvent(new CustomEvent("aone-native-file-error", {
        detail: { name, reason: "unsupported_type" }
      }));
      continue;
    }
    const dot = name.lastIndexOf(".");
    const extension = dot >= 0 ? name.slice(dot).toLowerCase() : "";
    const size = Number(metadata.size);
    const maxBytes = IMAGE_EXTENSIONS.has(extension) ? MAX_IMAGE_ATTACHMENT_BYTES : MAX_FILE_ATTACHMENT_BYTES;
    if (!Number.isSafeInteger(size) || size <= 0 || size > maxBytes || totalBytes + size > MAX_ATTACHMENT_TOTAL_BYTES) {
      window.dispatchEvent(new CustomEvent("aone-native-file-error", {
        detail: { name, reason: "size_or_total_limit" }
      }));
      continue;
    }
    const bytes = await fs.readFile(path);
    if (!(bytes instanceof Uint8Array) || bytes.byteLength !== size) {
      window.dispatchEvent(new CustomEvent("aone-native-file-error", {
        detail: { name, reason: "read_failed" }
      }));
      continue;
    }
    totalBytes += size;
    files.push(new File([/** @type {BlobPart} */ (bytes)], name));
  }
  return files;
}

function dispatchFilesToComposer(files) {
  if (!files.length) return false;
  const composer = document.querySelector(".aone-composer");
  if (!composer || typeof DataTransfer !== "function" || typeof DragEvent !== "function") {
    window.dispatchEvent(new CustomEvent("aone-native-files-ready", { detail: { files } }));
    return false;
  }
  const transfer = new DataTransfer();
  for (const file of files) transfer.items.add(file);
  return composer.dispatchEvent(new DragEvent("drop", {
    bubbles: true,
    cancelable: true,
    dataTransfer: transfer
  }));
}

async function attachNativePaths(paths) {
  if (!Array.isArray(paths) || !paths.length || !document.querySelector(".aone-composer")) return [];
  if (paths.length > MAX_ATTACHMENT_COUNT) {
    window.dispatchEvent(new CustomEvent("aone-native-file-error", {
      detail: { reason: "file_count_limit" }
    }));
    return [];
  }
  const files = await filesFromNativePaths(paths);
  dispatchFilesToComposer(files);
  return files;
}

export async function chooseNativeDirectory() {
  const open = tauriApi()?.dialog?.open;
  if (typeof open !== "function") throw new Error("The native folder picker is unavailable.");
  const selected = await open({ directory: true, multiple: false });
  return typeof selected === "string" && selected.trim() ? selected : null;
}

async function openNativeFiles(options = {}) {
  const open = tauriApi()?.dialog?.open;
  if (typeof open !== "function") throw new Error("Native file dialog is unavailable.");
  const selected = await open({ multiple: true, directory: false, ...options });
  const paths = Array.isArray(selected) ? selected : selected ? [selected] : [];
  await attachNativePaths(paths);
  return paths;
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
    document.documentElement.style.setProperty("--aone-dpi-scale", String(value));
  };
  Promise.resolve(win.scaleFactor()).then(applyScale).catch(() => {});
  if (typeof win.onScaleChanged === "function") {
    trackUnlisten(win.onScaleChanged(({ payload }) => applyScale(payload?.scaleFactor)));
  }

  const webview = api.webview?.getCurrentWebview?.();
  if (typeof webview?.onDragDropEvent === "function") {
    trackUnlisten(webview.onDragDropEvent(event => {
      const payload = event?.payload;
      if (payload?.type === "enter" || payload?.type === "over") {
        document.documentElement.dataset.aoneNativeDrag = "true";
      } else if (payload?.type === "leave" || payload?.type === "cancel") {
        delete document.documentElement.dataset.aoneNativeDrag;
      } else if (payload?.type === "drop") {
        delete document.documentElement.dataset.aoneNativeDrag;
        void attachNativePaths(Array.isArray(payload.paths) ? payload.paths : []).catch(() => {
          window.dispatchEvent(new CustomEvent("aone-native-file-error", {
            detail: { reason: "drop_read_failed" }
          }));
        });
      }
    }));
  }

  const onFileInputClick = event => {
    const target = event.target;
    if (!(target instanceof HTMLInputElement) || target.type !== "file" || !target.classList.contains("aone-file-input")) return;
    event.preventDefault();
    void openNativeFiles().catch(() => {
      window.dispatchEvent(new CustomEvent("aone-native-file-error", {
        detail: { reason: "dialog_failed" }
      }));
    });
  };
  document.addEventListener("click", onFileInputClick, true);

  const onKeyDown = event => {
    const target = event.target;
    const blockingEdit = target instanceof HTMLElement &&
      (target.isContentEditable || /^(INPUT|SELECT|TEXTAREA)$/.test(target.tagName));
    const modified = event.ctrlKey || event.metaKey;
    if (modified && !event.altKey && event.key.toLowerCase() === "l") {
      event.preventDefault();
      /** @type {HTMLElement | null} */ (document.querySelector("textarea[aria-label]"))?.focus();
      return;
    }
    if (modified && !event.altKey && !blockingEdit && event.key === ",") {
      event.preventDefault();
      dispatchPageShortcut("settings");
      return;
    }
    if (modified && !event.altKey && !blockingEdit && /^[1-5]$/.test(event.key)) {
      event.preventDefault();
      dispatchPageShortcut(PAGE_SHORTCUTS[Number(event.key) - 1]);
      return;
    }
    if (event.key === "Escape" && !blockingEdit && !document.querySelector('[role="dialog"],[aria-modal="true"]')) {
      const stop = document.querySelector(".aone-send-button.is-stop");
      if (stop) {
        event.preventDefault();
        /** @type {HTMLElement} */ (stop).click();
      }
    }
  };
  document.addEventListener("keydown", onKeyDown);

  const globalShortcut = api.globalShortcut;
  if (typeof globalShortcut?.register === "function") {
    Promise.resolve(globalShortcut.register(SHORTCUTS, async event => {
      if (event?.state !== "Pressed") return;
      try {
        const visible = await win.isVisible();
        const minimized = await win.isMinimized();
        if (visible && !minimized) await win.hide();
        else {
          await win.unminimize();
          await win.show();
          await win.setFocus();
        }
      } catch {
        // The native window may be tearing down.
      }
    })).catch(() => {});
    // Registered separately so a key already taken by another app cannot drop the other one.
    Promise.resolve(globalShortcut.register(CAPTURE_SHORTCUT, event => {
      if (event?.state !== "Pressed") return;
      window.dispatchEvent(new CustomEvent("kira:capture-screen"));
    })).catch(() => {});
  }

  const existingShell = window.aoneShell && typeof window.aoneShell === "object" ? window.aoneShell : {};
  window.aoneShell = {
    ...existingShell,
    hasSystemTray: async () => true,
    minimizeToTray: async () => {
      try {
        if (await readBooleanSetting(tauriApi()?.core?.invoke, "minimize_to_tray")) await win.hide();
        else await win.minimize();
      } catch {
        await win.minimize();
      }
    },
    showNotification: sendNativeNotification,
    copyText: async value => {
      try { return await writeClipboardText(value); }
      catch { return false; }
    },
    openFiles: openNativeFiles,
    chooseDirectory: chooseNativeDirectory,
    saveFile: saveNativeFile,
    readClipboardText,
    toggleCompanion: toggleCompanionWindow,
    hideCompanion: hideCompanionWindow,
    focusMainWindow
  };

  return () => {
    disposed = true;
    document.removeEventListener("keydown", onKeyDown);
    document.removeEventListener("click", onFileInputClick, true);
    for (const unlisten of unlisteners.splice(0)) {
      try { unlisten(); } catch { /* Listener already released by window teardown. */ }
    }
    if (typeof globalShortcut?.unregister === "function") {
      void Promise.resolve(globalShortcut.unregister(SHORTCUTS)).catch(() => {});
      void Promise.resolve(globalShortcut.unregister(CAPTURE_SHORTCUT)).catch(() => {});
    }
  };
}
