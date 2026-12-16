import type { DomainCommand } from "./domain-client";

export declare function activateCharacter(
  call: (command: DomainCommand, payload: Record<string, unknown>) => Promise<unknown>,
  characterId: string,
  rejectedMessage: string
): Promise<{ secondaryError: unknown }>;
