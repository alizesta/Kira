// BUG-090: `character.set_active` is the commit point. Once core confirms it, the UI must follow the
// persisted preference; a failing `emotion.activate_character` is a secondary error and never leaves the
// UI on the previous character.
export async function activateCharacter(call, characterId, rejectedMessage) {
  const result = await call("character.set_active", { character_id: characterId });
  if (result === false || result?.success === false) throw new Error(rejectedMessage);
  try {
    await call("emotion.activate_character", { character_id: characterId });
    return { secondaryError: null };
  } catch (error) {
    return { secondaryError: error };
  }
}
