export function clearProviderSecretDraft(draft) {
  return { ...draft, apiKey: "" };
}

export function clearProviderSecretDrafts(drafts) {
  return Object.fromEntries(
    Object.entries(drafts).map(([providerId, draft]) => [
      providerId,
      clearProviderSecretDraft(draft)
    ])
  );
}
