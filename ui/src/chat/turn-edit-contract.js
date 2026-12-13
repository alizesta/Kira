export function readTurnAttachments(payload) {
  if (!payload || typeof payload !== "object" || !Array.isArray(payload.attachments)) {
    throw new TypeError("Core returned an invalid turn-attachments response.");
  }
  return payload.attachments;
}

export function replacementMetadata(action, turnId) {
  if (!["edit", "regenerate"].includes(action) || typeof turnId !== "string" || !turnId.trim()) {
    throw new TypeError("A valid replacement action and turn id are required.");
  }
  return { action, replaces_turn_id: turnId };
}
