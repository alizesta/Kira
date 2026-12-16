export function isStaleSettingsGeneration(incoming, latest) {
  return !Number.isSafeInteger(incoming) || incoming < latest;
}

export function shouldApplySettingsSnapshot(requestId, latestRequestId, incomingGeneration, latestGeneration) {
  return requestId === latestRequestId && !isStaleSettingsGeneration(incomingGeneration, latestGeneration);
}
