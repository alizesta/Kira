export function normalizeSettingsSnapshot(response) {
  if (!response || typeof response !== "object" || Array.isArray(response)) {
    return { values: {}, revision: 0, generation: 0 };
  }
  const snapshot = response;
  const hasMetadata = "revision" in snapshot || "generation" in snapshot;
  const values = snapshot.values && typeof snapshot.values === "object" && !Array.isArray(snapshot.values)
    ? snapshot.values
    : hasMetadata ? {} : snapshot;
  const revision = Number.isSafeInteger(snapshot.revision) && Number(snapshot.revision) >= 0
    ? Number(snapshot.revision)
    : 0;
  const generation = Number.isSafeInteger(snapshot.generation) && Number(snapshot.generation) >= 0
    ? Number(snapshot.generation)
    : 0;
  return { values, revision, generation };
}
