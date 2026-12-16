// Latest-load gate for panel loaders (BUG-091): only the newest `begin()` may apply its result.
export function createLatestLoad() {
  let generation = 0;
  return {
    begin() {
      generation += 1;
      const mine = generation;
      return () => mine === generation;
    },
    cancel() { generation += 1; }
  };
}
