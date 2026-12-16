import test from "node:test";
import assert from "node:assert/strict";
import { createLocalIdGenerator } from "./local-id.js";

test("ids are unique within the same millisecond and keep their prefix", () => {
  const next = createLocalIdGenerator(() => 1000);
  const ids = [next("attachment"), next("attachment"), next("capture"), next("capture")];
  assert.equal(new Set(ids).size, ids.length);
  assert.ok(ids[0].startsWith("attachment-") && ids[2].startsWith("capture-"));
});

test("separate generators do not throw and each starts its own sequence", () => {
  const a = createLocalIdGenerator(() => 1);
  const b = createLocalIdGenerator(() => 1);
  assert.equal(a("x"), b("x"));
  assert.notEqual(a("x"), a("x"));
});
