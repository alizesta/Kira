// `voice.events` empties the host queue, so every reader goes through here and each batch
// reaches all of them: the Voice page and the island no longer steal from each other.
const listeners = new Set();

export function onVoiceEvents(listener) {
  listeners.add(listener);
  return () => listeners.delete(listener);
}

export async function pullVoiceEvents(call, limit = 64) {
  const result = await call("voice.events", { limit });
  for (const listener of listeners) {
    try { listener(result); } catch { /* one reader must not starve the others */ }
  }
  return result;
}
