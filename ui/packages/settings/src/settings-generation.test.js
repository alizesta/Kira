import test from "node:test";
import assert from "node:assert/strict";
import { isStaleSettingsGeneration, shouldApplySettingsSnapshot } from "./settings-generation.js";

test("rejects older persisted generations", () => {
  assert.equal(isStaleSettingsGeneration(8, 9), true);
});

test("accepts equal and newer generations", () => {
  assert.equal(isStaleSettingsGeneration(9, 9), false);
  assert.equal(isStaleSettingsGeneration(10, 9), false);
});

test("rejects malformed generation values", () => {
  for (const value of [undefined, null, "9", -1, 1.5, Number.MAX_SAFE_INTEGER + 1]) {
    assert.equal(isStaleSettingsGeneration(value, 0), true);
  }
});

test("only the newest load request can apply, even when an older response has a higher generation", () => {
  assert.equal(shouldApplySettingsSnapshot(4, 5, 12, 9), false);
  assert.equal(shouldApplySettingsSnapshot(5, 5, 9, 9), true);
  assert.equal(shouldApplySettingsSnapshot(5, 5, 8, 9), false);
});
