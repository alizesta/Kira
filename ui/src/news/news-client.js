/**
 * News feature client.
 *
 * Keeps IPC command names, character scoping and payload defaults out of the
 * AIWU page. The injected transport is the single Web Shell bridge; this
 * module owns no persistence, policy or retry behavior.
 */
export function createNewsClient(callCore) {
  if (typeof callCore !== "function") {
    throw new TypeError("News client requires the Core bridge transport");
  }

  return Object.freeze({
    listCharacters() {
      return callCore("character.list", {});
    },

    getSettings(keys) {
      if (!Array.isArray(keys) || keys.some(key => typeof key !== "string" || !key)) {
        throw new TypeError("Settings keys must be non-empty strings");
      }
      return callCore("settings.get", { keys });
    },

    list(characterId, limit = 50, offset = 0) {
      const id = String(characterId || "").trim();
      if (!id) throw new TypeError("News requests require a character id");
      if (!Number.isInteger(limit) || limit < 1 || limit > 50) {
        throw new RangeError("News list limit must be between 1 and 50");
      }
      if (!Number.isInteger(offset) || offset < 0 || offset > 180) {
        throw new RangeError("News offset must be between 0 and 180");
      }
      return callCore("news.list", { character_id: id, limit, offset }, id);
    },

    refresh(characterId) {
      const id = String(characterId || "").trim();
      if (!id) throw new TypeError("News refresh requires a character id");
      return callCore("news.refresh", { character_id: id }, id);
    },

    saveRegion(region) {
      if (!region || typeof region !== "object" || Array.isArray(region)) {
        throw new TypeError("News region must be an object");
      }
      return callCore("settings.set", { key: "news_health_region", value: region });
    },

    speak(characterId, text) {
      const id = String(characterId || "").trim();
      const spokenText = String(text || "").trim();
      if (!id || !spokenText) throw new TypeError("Read-aloud requires a character id and text");
      return callCore("voice.speak", { character_id: id, text: spokenText, test: false }, id);
    }
  });
}
