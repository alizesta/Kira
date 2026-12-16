export function isStaleSettingsGeneration(incoming: number, latest: number): boolean;

export function shouldApplySettingsSnapshot(requestId: number, latestRequestId: number, incomingGeneration: number, latestGeneration: number): boolean;
