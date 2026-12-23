const MAX_TOOL_PROGRESS_ITEMS = 8;
const ACTIVE_STATUSES = new Set(["running", "approval"]);

/**
 * Apply one ordinary Chat ToolObserver event to the transient progress list.
 * Tool names are labels only; arguments/results are deliberately not retained here.
 */
export function updateToolProgress(current, event) {
  const items = Array.isArray(current) ? current : [];
  const kind = String(event?.kind || "");
  const name = String(event?.name || "").trim().slice(0, 96) || "tool";
  const eventId = String(event?.eventId || "").trim();
  if (!["tool_call", "approval", "tool_result", "tool_error"].includes(kind)) return items;

  if (kind === "tool_call") {
    const id = eventId || `tool-${items.length + 1}`;
    return [...items, { id, name, status: "running" }].slice(-MAX_TOOL_PROGRESS_ITEMS);
  }

  if (kind === "approval") {
    let index = -1;
    for (let i = items.length - 1; i >= 0; i -= 1) {
      if (ACTIVE_STATUSES.has(items[i]?.status)) {
        index = i;
        break;
      }
    }
    if (index < 0) {
      const id = eventId || `approval-${items.length + 1}`;
      return [...items, { id, name: "approval", status: "approval" }].slice(-MAX_TOOL_PROGRESS_ITEMS);
    }
    return items.map((item, i) => i === index ? { ...item, status: "approval" } : item);
  }

  let index = -1;
  for (let i = items.length - 1; i >= 0; i -= 1) {
    if (items[i]?.name === name && ACTIVE_STATUSES.has(items[i]?.status)) {
      index = i;
      break;
    }
  }
  const status = kind === "tool_error" ? "error" : "success";
  if (index < 0) {
    const id = eventId || `tool-${items.length + 1}`;
    return [...items, { id, name, status }].slice(-MAX_TOOL_PROGRESS_ITEMS);
  }
  return items.map((item, i) => i === index ? { ...item, status } : item);
}

/** Finalize in-flight rows when the authoritative Chat request ends or is cancelled. */
export function finishToolProgress(current, status) {
  if (!["failed", "cancelled", "completed"].includes(status)) return Array.isArray(current) ? current : [];
  const terminalStatus = status === "completed" ? "success" : status;
  return (Array.isArray(current) ? current : []).map(item =>
    ACTIVE_STATUSES.has(item?.status) ? { ...item, status: terminalStatus } : item
  );
}
