function record(value) {
  return value && typeof value === "object" && !Array.isArray(value) ? value : {};
}

function listOf(value) {
  if (Array.isArray(value)) return value;
  const row = record(value);
  for (const key of ["items", "sessions", "conversations"]) {
    if (Array.isArray(row[key])) return row[key];
  }
  return [];
}

function conversationIdOf(item) {
  return String(item?.conversation_id || item?.id || item?.uuid || "");
}

function sessionActivationSucceeded(result, expectedSessionId) {
  if (result === true) return true;
  return Boolean(result && typeof result === "object"
    && String(result.session_id || "") === String(expectedSessionId || ""));
}

/**
 * Send an already-finalized local voice transcript through the ordinary chat
 * command. The backend owns phrase parsing and Fast Path dispatch; this module
 * deliberately preserves the transcript verbatim and sets voice=true only so
 * the existing end-of-speech timing clock is claimed.
 */
export async function submitVoiceTranscriptToChat(call, characterId, transcript) {
  const character = String(characterId || "").trim();
  const text = String(transcript || "").trim();
  if (typeof call !== "function") throw new TypeError("A chat bridge caller is required.");
  if (!character) throw new Error("No active character is selected for voice chat.");
  if (!text) throw new Error("The voice transcript is empty.");

  const sessionResult = await call("session.list", {});
  const sessions = listOf(sessionResult);
  let session = sessions.find(item =>
    String(item?.character_id || item?.cid || "") === character &&
    Boolean(String(item?.session_id || ""))
  );
  if (!session) {
    session = await call("session.create", { character_id: character });
  }
  const sessionId = String(session?.session_id || "");
  if (!sessionId) throw new Error("Core did not return a session for the voice transcript.");

  const conversationsResult = await call("chat.list_conversations", {
    character_id: character,
    statuses: ["active", "closed"]
  });
  const conversations = listOf(conversationsResult);
  const preferredId = String(session?.conversation_id || "");
  let conversation = conversations.find(item => conversationIdOf(item) === preferredId)
    || conversations[0]
    || null;

  if (!conversation) {
    conversation = await call("chat.create_conversation", {
      character_id: character,
      title: text.slice(0, 48)
    });
  }
  const conversationId = conversationIdOf(conversation);
  if (!conversationId) throw new Error("Core did not return a conversation for the voice transcript.");

  const activated = await call("session.activate", {
    session_id: sessionId,
    character_id: character,
    conversation_id: conversationId
  });
  if (!sessionActivationSucceeded(activated, sessionId)) {
    throw new Error("Could not activate the voice conversation.");
  }

  const result = await call("chat.submit_message", {
    session_id: sessionId,
    character_id: character,
    conversation_id: conversationId,
    text,
    voice: true
  });
  if (result?.accepted === false) throw new Error("Core rejected the voice transcript.");
  return {
    sessionId,
    conversationId,
    requestId: String(result?.request_id || result?.requestId || "")
  };
}
