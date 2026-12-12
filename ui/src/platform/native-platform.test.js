import test from "node:test";
import assert from "node:assert/strict";
import { isEditableKeyboardTarget } from "./native-keyboard.js";
import { chooseNativeDirectory } from "./native-platform.js";

test("page-number shortcuts are blocked while typing in editable controls", () => {
  assert.equal(isEditableKeyboardTarget({ tagName: "TEXTAREA" }), true);
  assert.equal(isEditableKeyboardTarget({ tagName: "INPUT" }), true);
  assert.equal(isEditableKeyboardTarget({ tagName: "SELECT" }), true);
  assert.equal(isEditableKeyboardTarget({ tagName: "DIV", isContentEditable: true }), true);
  assert.equal(isEditableKeyboardTarget({ tagName: "BUTTON" }), false);
  assert.equal(isEditableKeyboardTarget({ tagName: "DIV" }), false);
  assert.equal(isEditableKeyboardTarget(null), false);
});


test("native folder picker returns only a selected directory path", async () => {
  const previous = globalThis.window;
  let options;
  globalThis.window = { __TAURI__: { dialog: { open: async value => { options = value; return "C:\\\\Projects\\\\Kira"; } } } };
  try {
    assert.equal(await chooseNativeDirectory(), "C:\\\\Projects\\\\Kira");
    assert.deepEqual(options, { directory: true, multiple: false });
  } finally {
    if (previous === undefined) delete globalThis.window;
    else globalThis.window = previous;
  }
});

test("native folder picker treats cancellation as no selection", async () => {
  const previous = globalThis.window;
  globalThis.window = { __TAURI__: { dialog: { open: async () => null } } };
  try {
    assert.equal(await chooseNativeDirectory(), null);
  } finally {
    if (previous === undefined) delete globalThis.window;
    else globalThis.window = previous;
  }
});
