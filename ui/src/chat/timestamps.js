// SQLite `datetime('now')` yields "YYYY-MM-DD HH:MM:SS" in UTC without a zone marker, which
// `new Date()` would read as local time. Treat zone-less values as UTC; keep explicit zones.
const SQLITE_UTC = /^(\d{4}-\d{2}-\d{2})[ T](\d{2}:\d{2}(?::\d{2}(?:\.\d+)?)?)$/;

export function parseStoredTimestamp(value) {
  if (value instanceof Date) return value;
  if (typeof value === "number") return new Date(value);
  const text = String(value ?? "").trim();
  const match = SQLITE_UTC.exec(text);
  return new Date(match ? `${match[1]}T${match[2]}Z` : text);
}
