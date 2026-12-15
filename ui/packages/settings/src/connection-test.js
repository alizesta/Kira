// Messages for the result of `providers.test_connection`. The Core returns only a state code and an
// HTTP status; the UI never sees the key, the URL or any provider response body.
const STATES = ["configured", "not_configured", "unreadable_for_this_user", "vault_unavailable", "rejected_by_provider", "provider_unreachable", "unknown"];

const EN = {
  configured: (name) => `${name} accepted the saved key.`,
  not_configured: (name) => `No API key is set for ${name}.`,
  unreadable_for_this_user: (name) => `The saved ${name} key cannot be read by this Windows user; enter it again.`,
  vault_unavailable: () => "The secure credential store is unavailable; try again.",
  rejected_by_provider: (name) => `${name} rejected the saved API key.`,
  provider_unreachable: (name) => `${name} could not be reached.`,
  unknown: (name) => `${name} could not be verified.`
};

const FA = {
  configured: (name) => `${name} کلید ذخیره‌شده را پذیرفت.`,
  not_configured: (name) => `برای ${name} هنوز کلید API وارد نشده است.`,
  unreadable_for_this_user: (name) => `کلید ذخیره‌شدهٔ ${name} با این کاربر ویندوز قابل خواندن نیست؛ دوباره وارد کنید.`,
  vault_unavailable: () => "مخزن امن اعتبارنامه در دسترس نیست؛ دوباره تلاش کنید.",
  rejected_by_provider: (name) => `${name} کلید API ذخیره‌شده را نپذیرفت.`,
  provider_unreachable: (name) => `اتصال به ${name} برقرار نشد.`,
  unknown: (name) => `اتصال ${name} تأیید نشد.`
};

export function isKnownState(state) {
  return STATES.includes(state);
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
  return Boolean(reply) && typeof reply === "object" && reply.state === "configured";
}
