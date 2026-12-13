/**
 * Home dashboard read/write client. Keeps dashboard command contracts and
 * character scoping out of the presentation component.
 */
export function createHomeClient(callCore) {
  if (typeof callCore !== "function") {
    throw new TypeError("Home client requires the Core bridge transport");
  }
  const character = value => {
    const id = String(value || "").trim();
    if (!id) throw new TypeError("Home operation requires a character id");
    return id;
  };
  return Object.freeze({
    listCharacters() { return callCore("character.list", {}); },
    listSessions() { return callCore("session.list", {}); },
    currentEmotion(characterId) {
      const id = character(characterId);
      return callCore("emotion.current", { character_id: id }, id);
    },
    listConversations(characterId, statuses = ["active", "closed"]) {
      const id = character(characterId);
      if (!Array.isArray(statuses) || statuses.some(status => typeof status !== "string" || !status)) {
        throw new TypeError("Conversation statuses must be non-empty strings");
      }
      return callCore("chat.list_conversations", { character_id: id, statuses }, id);
    },
    listNews(characterId, limit = 3) {
      const id = character(characterId);
      if (!Number.isInteger(limit) || limit < 1 || limit > 20) {
        throw new RangeError("Home news limit must be between 1 and 20");
      }
      return callCore("news.list", { character_id: id, limit }, id);
    },
    getMessages(characterId, conversationId, limit = 200) {
      const id = character(characterId);
      const conversation = String(conversationId || "").trim();
      if (!conversation) throw new TypeError("Conversation id is required");
      if (!Number.isInteger(limit) || limit < 1 || limit > 500) {
        throw new RangeError("Home message limit must be between 1 and 500");
      }
      return callCore("chat.get_messages", { character_id: id, conversation_id: conversation, limit }, id);
    },
    speak(characterId, text) {
      const id = character(characterId);
      const spokenText = String(text || "").trim();
      if (!spokenText) throw new TypeError("Read-aloud text is required");
      return callCore("voice.speak", { character_id: id, text: spokenText, test: false }, id);
    }
  });
}
