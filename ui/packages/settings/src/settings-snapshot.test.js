import test from "node:test";
import assert from "node:assert/strict";
import { normalizeSettingsSnapshot } from "./settings-snapshot.js";

test("preserves values, revision and monotonic generation from Host", () => {
  const values = { "appearance.brightness": 72 };
  assert.deepEqual(normalizeSettingsSnapshot({ values, revision: 18, generation: 29 }), {
    values, revision: 18, generation: 29
  });
});

test("supports legacy values-only snapshots without inventing a generation", () => {
  assert.deepEqual(normalizeSettingsSnapshot({ "appearance.brightness": 72 }), {
    values: { "appearance.brightness": 72 }, revision: 0, generation: 0
  });
});

test("does not expose malformed envelope metadata as setting values", () => {
  assert.deepEqual(normalizeSettingsSnapshot({ revision: 3, generation: 4 }), {
    values: {}, revision: 3, generation: 4
  });
});

test("rejects malformed envelopes and invalid generation metadata", () => {
  assert.deepEqual(normalizeSettingsSnapshot(null), { values: {}, revision: 0, generation: 0 });
  assert.deepEqual(normalizeSettingsSnapshot({ values: {}, revision: -1, generation: "7" }), {
    values: {}, revision: 0, generation: 0
  });
});
