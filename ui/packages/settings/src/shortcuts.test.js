import test from "node:test";
import assert from "node:assert/strict";
import { SHORTCUTS, matchShortcut } from "./shortcuts.js";

test("shortcuts match by physical key and never clash", () => {
  assert.equal(matchShortcut({ code: "KeyN", ctrlKey: true })?.id, "new-chat");
  assert.equal(matchShortcut({ code: "KeyR", ctrlKey: true, shiftKey: true })?.id, "regenerate");
  assert.equal(matchShortcut({ code: "KeyR", ctrlKey: true }), null);
  assert.equal(matchShortcut({ code: "KeyN" }), null);
  assert.equal(matchShortcut({ code: "KeyN", ctrlKey: true, altKey: true }), null);
  const combos = SHORTCUTS.filter(item => item.code).map(item => `${item.shift ? "S+" : ""}${item.code}`);
  assert.equal(new Set(combos).size, combos.length);
});
