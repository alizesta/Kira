const SAFE_HTTP_DIAGNOSTIC = /\bHTTP [1-5]\d{2}(?:, [A-Z][A-Z0-9_]{0,63}){0,2}\b/;

export function formatRequestFailure({
  code = "",
  detail = "",
  message = "",
  fallback = "The request failed.",
  known = {},
} = {}) {
  const normalizedCode = String(code).trim();
  const knownMessage = Object.hasOwn(known, normalizedCode) ? known[normalizedCode] : "";
  const base = String(knownMessage || message || fallback);
  const diagnostic = SAFE_HTTP_DIAGNOSTIC.exec(typeof detail === "string" ? detail : "")?.[0];
  return diagnostic ? `${base} [${diagnostic}]` : base;
}
