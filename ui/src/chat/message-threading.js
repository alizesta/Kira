/**
 * Merge transient UI messages into the transcript without detaching turn-scoped
 * tool output from the user/assistant exchange that produced it.
 */
import { parseStoredTimestamp } from "./timestamps.js";

function timestampOf(item) {
  const value = item?.createdAt ?? item?.created_at ?? item?.timestamp;
  if (!value) return null;
  const timestamp = parseStoredTimestamp(value).getTime();
  return Number.isFinite(timestamp) ? timestamp : null;
}

function insertByTimestamp(messages, item) {
  const itemTimestamp = timestampOf(item);
  if (itemTimestamp !== null) {
    const index = messages.findIndex(message => {
      const messageTimestamp = timestampOf(message);
      return messageTimestamp !== null && messageTimestamp > itemTimestamp;
    });
    if (index >= 0) {
      messages.splice(index, 0, item);
      return;
    }
  }
  messages.push(item);
}

export function mergeSupplementalMessages(messages, supplementalMessages) {
  const ordered = Array.isArray(messages) ? messages.slice() : [];
  const trailing = [];
  const seenIds = new Set(
    ordered.map(item => String(item?.id || "")).filter(Boolean)
  );

  for (const item of Array.isArray(supplementalMessages) ? supplementalMessages : []) {
    if (!item || typeof item !== "object") continue;

    const id = String(item.id || "");
    if (id && seenIds.has(id)) continue;
    if (id) seenIds.add(id);

    const turnId = String(item.turnId || "").trim();
    if (!turnId) {
      if (item.anchorByTime === true) insertByTimestamp(ordered, item);
      else trailing.push(item);
      continue;
    }

    // Insert after the last message in the turn, including earlier tool events.
    // This keeps tool events below the completed assistant answer and preserves
    // their arrival order when multiple events belong to the same turn.
    let lastTurnIndex = -1;
    for (let index = 0; index < ordered.length; index += 1) {
      if (String(ordered[index]?.turnId || "") === turnId) lastTurnIndex = index;
    }
    if (lastTurnIndex >= 0) {
      ordered.splice(lastTurnIndex + 1, 0, item);
    } else if (item.threadOnly !== true) {
      // A local turn anchor is not persisted by Core (for example, a direct Kode
      // task). Reinsert it chronologically so its later tool events have an owner.
      insertByTimestamp(ordered, item);
    }
    // A thread-only tool event without its owning turn is intentionally omitted:
    // rendering it at the end would recreate the orphan-message bug.
  }

  return ordered.concat(trailing);
}
