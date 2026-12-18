function tauriDialog() {
  return typeof window === "undefined" ? undefined : /** @type {any} */ (window).__TAURI__?.dialog;
}

/**
 * Ask the owner to approve an elevated action.
 *
 * Tauri v2's dialog plugin is asynchronous and returns Promise<boolean>.
 * Browser confirm remains a synchronous fallback outside the Tauri host.
 */
export async function requestOwnerApproval(
  message,
  { dialog = tauriDialog(), browserConfirm = globalThis.confirm } = {},
) {
  const text = String(message ?? "");
  let result;
  if (typeof dialog?.confirm === "function") {
    result = await dialog.confirm(text, { title: "Kira", kind: "warning" });
  } else if (typeof browserConfirm === "function") {
    result = browserConfirm(text);
  } else {
    throw new TypeError("The owner approval dialog is unavailable.");
  }

  if (typeof result !== "boolean") {
    throw new TypeError("The owner approval dialog did not return a boolean.");
  }
  return result;
}
