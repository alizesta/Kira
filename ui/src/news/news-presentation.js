/**
 * Normalize the sentiment attached to a generated news post.
 * Older persisted posts encode it in the Persian summary footer; newer payloads
 * may expose a dedicated sentiment field.
 */
export function getNewsSentiment(post) {
  const explicit = String(post?.sentiment || "").trim().toLowerCase();
  if (["positive", "negative", "neutral"].includes(explicit)) return explicit;

  const summary = String(post?.summary || "");
  const match = summary.match(/(?:حس\s*خبر|sentiment)\s*[:：]\s*(مثبت|منفی|خنثی|positive|negative|neutral)/i);
  if (!match) return "neutral";

  switch (match[1].toLowerCase()) {
    case "مثبت":
    case "positive":
      return "positive";
    case "منفی":
    case "negative":
      return "negative";
    default:
      return "neutral";
  }
}


/**
 * Normalize the structured ingestion diagnostics returned by news.list.
 * Never trust arbitrary status strings or expose source URLs in the presentation model.
 */
function safeNewsErrorCode(value) {
  const raw = String(value || "").trim().slice(0, 80);
  if (!raw) return "";
  return /^(?:http_\d{3}|timeout|offline|unreachable|unsupported_scheme|port_not_allowed|address_is_not_allowed|bad_redirect|too_many_redirects|read_failed|too_large|fetch_failed|fetch_capacity_timeout|fetch_limiter_poisoned|cache_miss_304|cancelled|empty_document|document_too_large|unsafe_xml_declaration|malformed_xml|unsupported_feed_format)$/.test(raw)
    ? raw
    : "fetch_failed";
}

export function getNewsHealth(page) {
  const raw = page?.character_health && typeof page.character_health === "object"
    ? page.character_health
    : {};
  const allowed = ["healthy", "degraded", "stale", "empty", "unknown"];
  const count = value => Number.isFinite(Number(value)) ? Math.max(0, Math.min(1000, Math.trunc(Number(value)))) : 0;
  const sources = Array.isArray(page?.source_health) ? page.source_health.slice(0, 100).map(source => ({
    sourceKey: String(source?.source_key || "").slice(0, 120),
    label: String(source?.source_label || "Unknown source").slice(0, 100),
    status: ["success", "empty", "parse_error", "fetch_error", "cancelled"].includes(String(source?.status))
      ? String(source.status)
      : "fetch_error",
    lastAttemptAt: Number.isFinite(Number(source?.last_attempt_at)) ? Number(source.last_attempt_at) : 0,
    lastSuccessAt: Number.isFinite(Number(source?.last_success_at)) ? Number(source.last_success_at) : 0,
    itemCount: count(source?.item_count),
    durationMs: count(source?.duration_ms),
    errorCode: safeNewsErrorCode(source?.error_code)
  })) : [];
  return {
    status: allowed.includes(String(raw.status)) ? String(raw.status) : "unknown",
    sourceCount: count(raw.source_count),
    healthySources: count(raw.healthy_sources),
    emptySources: count(raw.empty_sources),
    failedSources: count(raw.failed_sources),
    staleSources: count(raw.stale_sources),
    lastAttemptAt: Number.isFinite(Number(raw.last_attempt_at)) ? Number(raw.last_attempt_at) : 0,
    oldestLastSuccessAt: Number.isFinite(Number(raw.oldest_last_success_at)) ? Number(raw.oldest_last_success_at) : 0,
    sources
  };
}


const NEWS_CONFIDENCE = new Set(["confirmed", "reported", "unverified"]);
const NEWS_IMPORTANCE = new Set(["urgent", "high", "normal", "low"]);
const NEWS_UPDATE_STATES = new Set(["new", "duplicate", "updated", "corrected", "retracted", "conflicting"]);

function safeNewsSource(source) {
  if (!source || typeof source !== "object" || Array.isArray(source)) return null;
  let url = "";
  try {
    const rawUrl = String(source.url || "");
    if (rawUrl.length <= 2048) {
      const parsed = new URL(rawUrl);
      if ((parsed.protocol === "https:" || parsed.protocol === "http:") && !parsed.username && !parsed.password) url = parsed.href;
    }
  } catch { /* malformed external links are omitted */ }
  const label = String(source.label || source.source_label || "").trim().slice(0, 100);
  if (!url && !label) return null;
  return { label, url, publishedAt: typeof source.published_at === "string" ? source.published_at.slice(0, 80) : null };
}

/**
 * Read only explicit structured editorial metadata. Legacy summary text is
 * intentionally not parsed here: absent fields stay absent instead of guessed.
 */
export function getNewsMetadata(post) {
  const value = post && typeof post === "object" && !Array.isArray(post) ? post : {};
  const rawSources = Array.isArray(value.sources)
    ? value.sources
    : Array.isArray(value.supporting_sources) ? value.supporting_sources : [];
  const rawCount = value.corroboration_count;
  const count = typeof rawCount === "number"
    ? rawCount
    : typeof rawCount === "string" && rawCount.trim() ? Number(rawCount) : Number.NaN;
  return {
    confidence: NEWS_CONFIDENCE.has(value.confidence) ? value.confidence : "",
    importance: NEWS_IMPORTANCE.has(value.importance) ? value.importance : "",
    sentiment: ["positive", "negative", "neutral"].includes(value.sentiment) ? value.sentiment : "",
    updateState: NEWS_UPDATE_STATES.has(value.update_state) ? value.update_state : "",
    corroborationCount: Number.isSafeInteger(count) && count >= 0 ? Math.min(count, 1000) : null,
    publishedAt: value.published_at ?? null,
    updatedAt: value.updated_at ?? null,
    sources: rawSources.slice(0, 12).map(safeNewsSource).filter(Boolean)
  };
}
