// Host IPC contracts for `chat.update_conversation` and `chat.export_transcript`
// (BUG-075 / BUG-076).

// The Host answers a successful update with `{conversation_id}`; errors are thrown by the bridge.
export function isConversationUpdateAck(result, conversationId) {
  if (result === true) return true;
  return Boolean(result) && typeof result === "object" && !Array.isArray(result)
    && String(result.conversation_id || "") === String(conversationId);
}

// The Host returns `{transcript, truncated, ...}`; returns null when the payload is unusable.
export function transcriptFromExport(exported) {
  if (!exported || typeof exported !== "object" || typeof exported.transcript !== "string") return null;
  const transcript = exported.transcript.trim();
  if (!transcript) return null;
  return { transcript, truncated: exported.truncated === true };
}
