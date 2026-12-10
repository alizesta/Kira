export function createDomainRequest(command, payload = {}, requestId) {
  const characterId = payload?.character_id;
  return {
    protocol_version: 1,
    request_id: requestId,
    command,
    payload,
    ...(typeof characterId === "string" && characterId.trim()
      ? { character_id: characterId }
      : {})
  };
}
