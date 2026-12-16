export function clearProviderSecretDraft<T extends { apiKey: string }>(draft: T): T;
export function clearProviderSecretDrafts<T extends { apiKey: string }>(
  drafts: Record<string, T>
): Record<string, T>;
