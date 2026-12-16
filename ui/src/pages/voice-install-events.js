// Classifies Host model-install events. A successful cancel is published by the Host as
// `ModelInstallFailed` with `cancelled: true`; it must not surface as an error (BUG-048).
export function classifyModelInstallEvent(item) {
  const details = item?.details && typeof item.details === "object" ? item.details : {};
  const kind = String(item?.kind || item?.type || "");
  const message = String(item?.message || details.message || "");
  if (kind === "ModelInstallStarted") return { phase: "started", message };
  if (kind === "ModelInstallCompleted") return { phase: "completed", message };
  if (kind === "ModelInstallFailed") {
    const cancelled = details.cancelled === true || item?.cancelled === true;
    return { phase: cancelled ? "cancelled" : "failed", message };
  }
  return null;
}
