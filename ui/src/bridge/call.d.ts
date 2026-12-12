import type { BridgeCommand, CharacterId, CommandPayloadMap } from "./contracts";

export class BridgeCallError extends Error {
  readonly code: string;
  readonly recoverable: boolean;
}

export function isTauriAvailable(): boolean;
export function call<C extends BridgeCommand>(
  command: C,
  payload?: CommandPayloadMap[C],
  characterId?: CharacterId
): Promise<unknown>;
export function normalizeEvent(rawValue: unknown): string;
export function subscribeEvents(handler: (normalizedEnvelope: string) => void): Promise<() => void>;
