export declare function activateCharacter(
  call: (command: string, payload: Record<string, unknown>) => Promise<unknown>,
  characterId: string,
  rejectedMessage: string
): Promise<{ secondaryError: unknown }>;
