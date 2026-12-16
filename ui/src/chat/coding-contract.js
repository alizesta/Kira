// Host IPC contract for `coding.stop` (BUG-074): the Host answers with
// `{ stopped: <count>, result: <bool> }`, not a bare boolean.

// Returns "stopped", "none" or "invalid" for a `coding.stop` response.
export function codingStopOutcome(response) {
  if (response === true) return "stopped";
  if (!response || typeof response !== "object" || Array.isArray(response)) return "invalid";
  const count = Number(response.stopped);
  if (!Number.isFinite(count) || count < 0) return "invalid";
  if (response.result === true && count > 0) return "stopped";
  if (response.result === false && count === 0) return "none";
  return "invalid";
}
