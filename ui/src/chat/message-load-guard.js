import { createRequestGuard } from "../pages/request-guard.js";

// Conversation-scoped load guard (BUG-080/081): a transcript or "older messages" response is applied
// only if no newer load started and the (character, conversation) pair is unchanged.
export function createMessageLoadGuard() {
  const guard = createRequestGuard();
  const scopeOf = (characterId, conversationId) => `${characterId}\u0000${conversationId}`;
  return {
    beginLoad: (characterId, conversationId) => guard.begin(scopeOf(characterId, conversationId)),
    beginOlder: () => guard.current(),
    // Call on every character/conversation switch so in-flight responses are dropped.
    invalidate: () => guard.invalidate(),
    isCurrent: token => guard.isCurrent(token)
  };
}
