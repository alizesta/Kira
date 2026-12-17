// Messages for the result of `providers.test_connection`. The Core returns only a state code and an
// HTTP status; the UI never sees the key, the URL or any provider response body.
const STATES = ["configured", "not_configured", "needs_reentry", "unreadable_for_this_user", "vault_unavailable", "rejected_by_provider", "provider_unreachable", "unknown"];
const AVAILABILITY = ["available", "not_configured", "needs_reentry", "unreadable_for_this_user", "vault_unavailable"];
const VALIDATION = ["unknown", "accepted", "rate_limited", "rejected_by_provider", "unreachable"];

const EN = {
  configured: (name) => `${name} accepted the saved key.`,
  not_configured: (name) => `No API key is set for ${name}.`,
  needs_reentry: (name) => `The saved ${name} key is still in the retired DPAPI Settings format and was not migrated into Windows Credential Manager; enter it again.`,
  unreadable_for_this_user: (name) => `The saved ${name} credential is unreadable by the current Windows user.`,
  vault_unavailable: () => "The secure credential store is unavailable; try again.",
  rejected_by_provider: (name) => `${name} rejected the saved API key.`,
  provider_unreachable: (name) => `${name} could not be reached.`,
  unknown: (name) => `${name} could not be verified.`
};

const FA = {
  configured: (name) => `${name} کلید ذخیره‌شده را پذیرفت.`,
  not_configured: (name) => `برای ${name} هنوز کلید API وارد نشده است.`,
  needs_reentry: (name) => `کلید قدیمی ${name} هنوز با قالب DPAPI در تنظیمات است و به Windows Credential Manager منتقل نشده؛ آن را دوباره وارد کنید.`,
  unreadable_for_this_user: (name) => `اعتبارنامهٔ ${name} در مخزن ویندوز با حساب فعلی قابل خواندن نیست.`,
  vault_unavailable: () => "مخزن امن اعتبارنامه در دسترس نیست؛ دوباره تلاش کنید.",
  rejected_by_provider: (name) => `${name} کلید API ذخیره‌شده را نپذیرفت.`,
  provider_unreachable: (name) => `اتصال به ${name} برقرار نشد.`,
  unknown: (name) => `اتصال ${name} تأیید نشد.`
};

export function isKnownState(state) {
  return STATES.includes(state);
}

export function needsCredentialReentry(availability) {
  return availability === "needs_reentry" || availability === "unreadable_for_this_user";
}

export function credentialAvailabilityMessage(availability, label, fa) {
  const name = String(label || "").trim() || (fa ? "این Provider" : "this provider");
  const messages = fa ? {
    available: `کلید ${name} از مخزن امن محلی قابل خواندن است.`,
    not_configured: `برای ${name} کلیدی در مخزن امن ثبت نشده است.`,
    needs_reentry: `کلید قدیمی ${name} هنوز در قالب DPAPI تنظیمات است و در Windows Credential Manager ثبت نشده؛ دوباره واردش کنید.`,
    unreadable_for_this_user: `اعتبارنامهٔ ${name} در مخزن ویندوز با حساب فعلی قابل خواندن نیست.`,
    vault_unavailable: `مخزن امن اعتبارنامه برای ${name} در دسترس نیست.`
  } : {
    available: `The ${name} key is readable from the local secure store.`,
    not_configured: `No credential is configured for ${name} in the local secure store.`,
    needs_reentry: `The saved ${name} key is still in the retired DPAPI Settings format, not Windows Credential Manager; enter it again.`,
    unreadable_for_this_user: `The ${name} credential is unreadable by the current Windows user.`,
    vault_unavailable: `The local secure credential store for ${name} is unavailable.`
  };
  return AVAILABILITY.includes(availability)
    ? messages[availability]
    : (fa ? "وضعیت مخزن امن مشخص نیست." : "Local credential-store state is unknown.");
}

export function providerValidationMessage(validation, label, httpStatus, fa) {
  const name = String(label || "").trim() || (fa ? "این Provider" : "this provider");
  const status = Number.isInteger(httpStatus) ? ` (HTTP ${httpStatus})` : "";
  const messages = fa ? {
    unknown: `اعتبارسنجی ${name} انجام نشد.`,
    accepted: `اتصال ${name} تأیید شد.`,
    rate_limited: `اتصال ${name} برقرار است، اما Provider محدودیت نرخ اعمال کرده است.${status}`,
    rejected_by_provider: `Provider کلید یا درخواست ${name} را رد کرد.${status}`,
    unreachable: `Provider ${name} در دسترس نیست.${status}`
  } : {
    unknown: `${name} has not been validated.`,
    accepted: `${name} connection was accepted.`,
    rate_limited: `${name} is reachable, but the provider rate-limited the request.${status}`,
    rejected_by_provider: `${name} rejected the credential or request.${status}`,
    unreachable: `${name} could not be reached.${status}`
  };
  return VALIDATION.includes(validation)
    ? messages[validation]
    : (fa ? "وضعیت اعتبارسنجی Provider مشخص نیست." : "Provider validation state is unknown.");
}

/** One short line for the provider card. Unknown or malformed replies never claim success. */
export function connectionTestMessage(reply, label, fa) {
  const name = String(label || "").trim() || (fa ? "این Provider" : "this provider");
  const state = reply && typeof reply === "object" ? reply.state : undefined;
  const table = fa ? FA : EN;
  if (!isKnownState(state)) {
    return fa ? "پاسخ نامعتبر از هسته؛ اتصال تأیید نشد." : "Invalid reply from Core; the connection was not confirmed.";
  }
  const status = Number.isInteger(reply.http_status) ? ` (HTTP ${reply.http_status})` : "";
  return table[state](name) + (state === "provider_unreachable" || state === "rejected_by_provider" ? status : "");
}

export function connectionTestSucceeded(reply) {
  if (!reply || typeof reply !== "object") return false;
  if (VALIDATION.includes(reply.validation)) {
    return reply.validation === "accepted" || reply.validation === "rate_limited";
  }
  return reply.state === "configured";
}
