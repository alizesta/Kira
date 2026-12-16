// Component-owned generator for local attachment/capture ids: unique per generator instance
// even for ids created within the same millisecond.
export function createLocalIdGenerator(now = Date.now) {
  let sequence = 0;
  return (prefix) => `${prefix}-${now().toString(36)}-${(sequence++).toString(36)}`;
}
