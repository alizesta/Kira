import test from "node:test";
import assert from "node:assert/strict";
import { createMessageLoadGuard } from "./message-load-guard.js";

test("stale load of conversation A cannot overwrite conversation B", () => {
  const guard = createMessageLoadGuard();
  const a = guard.beginLoad("kira", "A");
  const b = guard.beginLoad("kira", "B");
  assert.equal(guard.isCurrent(a), false);
  assert.equal(guard.isCurrent(b), true);
});

test("older-page request is dropped after a reload or switch", () => {
  const guard = createMessageLoadGuard();
  const initial = guard.beginLoad("kira", "A");
  const older = guard.beginOlder();
  assert.equal(guard.isCurrent(older), true);
  guard.beginLoad("kira", "B");
  assert.equal(guard.isCurrent(older), false);
  assert.equal(guard.isCurrent(initial), false);
});

test("invalidate drops every in-flight response", () => {
  const guard = createMessageLoadGuard();
  const token = guard.beginLoad("kira", "A");
  guard.invalidate();
  assert.equal(guard.isCurrent(token), false);
});
