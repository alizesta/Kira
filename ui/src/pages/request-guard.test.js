import test from "node:test";
import assert from "node:assert/strict";
import { createRequestGuard } from "./request-guard.js";

function deferred() {
  let resolve;
  const promise = new Promise(r => { resolve = r; });
  return { promise, resolve };
}

// Mimics the page: apply a response only when the guard still accepts its token.
function loader(guard, state) {
  return async (characterId, pending) => {
    const token = guard.begin(characterId);
    const result = await pending;
    if (guard.isCurrent(token)) state.items = result;
  };
}

test("late AOne response does not overwrite Mika data", async () => {
  const guard = createRequestGuard(); const state = { items: null };
  const load = loader(guard, state);
  const kira = deferred(); const mika = deferred();
  const first = load("kira", kira.promise);
  const second = load("mika", mika.promise);
  mika.resolve(["mika-1"]); await second;
  kira.resolve(["aone-1"]); await first;
  assert.deepEqual(state.items, ["mika-1"]);
});

test("load-more started for AOne is dropped after switching to Mika", async () => {
  const guard = createRequestGuard(); const posts = [];
  const more = deferred();
  guard.begin("kira");
  const token = guard.current();
  const pending = more.promise.then(items => { if (guard.isCurrent(token)) posts.push(...items); });
  guard.begin("mika");
  more.resolve(["aone-old"]); await pending;
  assert.deepEqual(posts, []);
});

test("load-more with no intervening reload is applied; invalidate drops everything", async () => {
  const guard = createRequestGuard();
  guard.begin("kira");
  const token = guard.current();
  assert.ok(guard.isCurrent(token));
  guard.invalidate();
  assert.ok(!guard.isCurrent(token));
});
