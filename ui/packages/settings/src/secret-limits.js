// Windows Credential Manager blob limit; must equal MAX_SECRET_LEN in kira_app::settings.
export const MAX_SECRET_BYTES = 2560;

/** UTF-8 byte length of a secret as the Core will measure it (after trimming). */
export function secretByteLength(value) {
  return new TextEncoder().encode(String(value ?? "").trim()).length;
}

export function secretTooLong(value) {
  return secretByteLength(value) > MAX_SECRET_BYTES;
}
