import { requestNativeConfirmation } from "../platform/native-platform.js";

/**
 * Ask the owner to approve an elevated action.
 *
 * Native Tauri access stays behind the platform adapter. Browser confirm is
 * retained only for non-Tauri environments where the native dialog is absent.
 */
export async function requestOwnerApproval(
  message,
  { nativeConfirm = requestNativeConfirmation, browserConfirm = globalThis.confirm } = {},
) {
  const text = String(message ?? "");
  const nativeResult = await nativeConfirm(text);
  if (nativeResult !== undefined) {
    if (typeof nativeResult !== "boolean") {
      throw new TypeError("The owner approval dialog did not return a boolean.");
    }
    return nativeResult;
  }

  if (typeof browserConfirm !== "function") {
    throw new TypeError("The owner approval dialog is unavailable.");
  }
  const result = browserConfirm(text);
  if (typeof result !== "boolean") {
    throw new TypeError("The owner approval dialog did not return a boolean.");
  }
  return result;
}
