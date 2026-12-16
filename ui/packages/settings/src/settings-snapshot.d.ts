export interface NormalizedSettingsSnapshot {
  values: Record<string, unknown>;
  revision: number;
  generation: number;
}
export function normalizeSettingsSnapshot(response: unknown): NormalizedSettingsSnapshot;
