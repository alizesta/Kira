// Latest-request guard for character-scoped reads: a response is applied only if no newer
// request started and the scope (character id) is unchanged since it was issued (BUG-049).
export function createRequestGuard() {
  let generation = 0;
  let scope = null;
  return {
    begin(nextScope) {
      generation += 1;
      scope = nextScope;
      return { generation, scope: nextScope };
    },
    // Invalidate every in-flight request without starting a new one.
    invalidate(nextScope = null) {
      generation += 1;
      scope = nextScope;
    },
    isCurrent(token) {
      return Boolean(token) && token.generation === generation && token.scope === scope;
    },
    // Token for the newest request; an appending request ("load more") captures it so a later
    // reload or character switch invalidates it.
    current() {
      return { generation, scope };
    }
  };
}
