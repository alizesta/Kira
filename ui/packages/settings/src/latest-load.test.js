import test from "node:test";
import assert from "node:assert/strict";
import { createLatestLoad } from "./latest-load.js";

test("a late response for character A cannot overwrite character B", async () => {
  const gate = createLatestLoad();
  let shown = null;
  const slow = {}; slow.p = new Promise(r => { slow.r = r; });
  const run = async (name, pending) => {
    const isCurrent = gate.begin();
    const value = await pending;
    if (isCurrent()) shown = `${name}:${value}`;
  };
  const a = run("A", slow.p);
  await run("B", Promise.resolve("feedB"));
  slow.r("feedA");
  await a;
  assert.equal(shown, "B:feedB");
});

test("cancel drops in-flight loads", async () => {
  const gate = createLatestLoad();
  const isCurrent = gate.begin();
  gate.cancel();
  assert.equal(isCurrent(), false);
});
