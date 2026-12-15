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
