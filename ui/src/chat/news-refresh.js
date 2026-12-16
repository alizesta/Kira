// Refresh a character's news feed with a fixed character id (BUG-092). Both IPCs use the id captured at
// start; the result is returned as `applied: false` when the active character changed meanwhile, so the
// caller does not show A's feed/status/error in B.
export async function refreshCharacterNews({ call, characterId, getActiveCharacter, limit = 100 }) {
  const refreshed = await call("news.refresh", { character_id: characterId }, characterId);
  if (refreshed === false || refreshed?.success === false) {
    return { applied: getActiveCharacter() === characterId, rejected: true, news: null };
  }
  const news = await call("news.list", { character_id: characterId, limit }, characterId);
  return { applied: getActiveCharacter() === characterId, rejected: false, news };
}
