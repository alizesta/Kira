/**
 * Ask the owner to approve an elevated action.
 *
 * Tauri's dialog plugin replaces window.confirm with an asynchronous function that
 * resolves to a boolean. Awaiting also keeps this helper compatible with browsers
 * whose native confirm() returns a synchronous boolean.
 */
export async function requestOwnerApproval(message, confirmDialog = globalThis.confirm) {
  if (typeof confirmDialog !== "function") {
    throw new TypeError("The owner approval dialog is unavailable.");
  }
  const result = await confirmDialog(String(message ?? ""));
  if (typeof result !== "boolean") {
    throw new TypeError("The owner approval dialog did not return a boolean.");
  }
  return result;
}
