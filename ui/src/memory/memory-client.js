/**
 * Memory feature client: owns the IPC mapping and character scope for Memory UI.
 * It deliberately does not own caching, retention, search policy or persistence.
 */
export function createMemoryClient(callCore) {
  if (typeof callCore !== "function") {
    throw new TypeError("Memory client requires the Core bridge transport");
  }

  const requireCharacter = value => {
    const id = String(value || "").trim();
    if (!id) throw new TypeError("Memory operation requires a character id");
    return id;
  };
  const requireItem = value => {
    const id = String(value || "").trim();
    if (!id) throw new TypeError("Memory operation requires an item id");
    return id;
  };

  return Object.freeze({
    listCharacters() {
      return callCore("character.list", {});
    },
    getActiveCharacter() {
      return callCore("settings.get", { keys: ["active_character_id"] });
    },
    list(characterId) {
      const id = requireCharacter(characterId);
      return callCore("memory.list", { character_id: id }, id);
    },
    backfillHistory(characterId, limit = 200) {
      const id = requireCharacter(characterId);
      const batchSize = Number(limit);
      if (!Number.isInteger(batchSize) || batchSize < 1 || batchSize > 500) {
        throw new TypeError("Memory history batch size must be between 1 and 500");
      }
      return callCore("memory.backfill_history", { character_id: id, limit: batchSize }, id);
    },
    addNote(characterId, text) {
      const id = requireCharacter(characterId);
      const note = String(text || "").trim();
      if (!note) throw new TypeError("Memory note cannot be empty");
      return callCore("memory.add_note", { character_id: id, text: note }, id);
    },
    updateItem(characterId, itemId, text) {
      const id = requireCharacter(characterId);
      const item = requireItem(itemId);
      const note = String(text || "").trim();
      if (!note) throw new TypeError("Memory text cannot be empty");
      return callCore("memory.update_item", { character_id: id, item_id: item, text: note }, id);
    },
    deleteItem(characterId, itemId) {
      const id = requireCharacter(characterId);
      const item = requireItem(itemId);
      return callCore("memory.delete_item", { character_id: id, item_id: item }, id);
    },
    forgetConversation(characterId) {
      const id = requireCharacter(characterId);
      return callCore("memory.forget_conversation", { character_id: id }, id);
    },
    forgetAll(characterId) {
      const id = requireCharacter(characterId);
      return callCore("memory.forget_all", { character_id: id }, id);
    }
  });
}
