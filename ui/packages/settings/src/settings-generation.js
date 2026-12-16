export function isStaleSettingsGeneration(incoming, latest) {
  return !Number.isSafeInteger(incoming) || incoming < latest;
}
