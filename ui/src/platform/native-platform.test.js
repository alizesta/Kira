import test from "node:test";
import assert from "node:assert/strict";
import { isEditableKeyboardTarget } from "./native-keyboard.js";
import { chooseNativeDirectory, requestNativeConfirmation } from "./native-platform.js";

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

test("native owner confirmation awaits the Tauri dialog and preserves boolean denial", async () => {
  const previous = globalThis.window;
  const calls = [];
  globalThis.window = {
    __TAURI__: {
      dialog: {
        confirm: async (...args) => {
          calls.push(args);
          return false;
        },
      },
    },
  };
  try {
    assert.equal(await requestNativeConfirmation("Run code?"), false);
    assert.deepEqual(calls, [[
      "Run code?",
      { title: "Kira", kind: "info" },
    ]]);
  } finally {
    if (previous === undefined) delete globalThis.window;
    else globalThis.window = previous;
  }
});

test("ordinary desktop action approval uses an informational dialog", async () => {
  const previous = globalThis.window;
  const calls = [];
  globalThis.window = {
    __TAURI__: {
      dialog: {
        confirm: async (...args) => {
          calls.push(args);
          return true;
        },
      },
    },
  };
  try {
    assert.equal(await requestNativeConfirmation("Allow Kira to open Steam?"), true);
    assert.deepEqual(calls, [[
      "Allow Kira to open Steam?",
      { title: "Kira", kind: "info" },
    ]]);
  } finally {
    if (previous === undefined) delete globalThis.window;
    else globalThis.window = previous;
  }
});

test("standing desktop access remains a warning and requires its own affirmative consent", async () => {
  const previous = globalThis.window;
  const calls = [];
  globalThis.window = {
    __TAURI__: {
      dialog: {
        confirm: async (...args) => {
          calls.push(args);
          return false;
        },
      },
    },
  };
  try {
    assert.equal(await requestNativeConfirmation("Standing access: allow Kira to use your mouse and keyboard for ALL desktop actions?\n\nدسترسی دائمی: اجازه می‌دهی؟"), false);
    assert.deepEqual(calls, [[
      "Standing access: allow Kira to use your mouse and keyboard for ALL desktop actions?\n\nدسترسی دائمی: اجازه می‌دهی؟",
      { title: "Kira", kind: "warning" },
    ]]);
  } finally {
    if (previous === undefined) delete globalThis.window;
    else globalThis.window = previous;
  }
});

test("native owner confirmation reports an unavailable dialog without pretending approval", async () => {
  const previous = globalThis.window;
  globalThis.window = { __TAURI__: {} };
  try {
    assert.equal(await requestNativeConfirmation("Run code?"), undefined);
  } finally {
    if (previous === undefined) delete globalThis.window;
    else globalThis.window = previous;
  }
});

test("native owner confirmation rejects non-boolean dialog results", async () => {
  const previous = globalThis.window;
  globalThis.window = { __TAURI__: { dialog: { confirm: async () => ({ approved: true }) } } };
  try {
    await assert.rejects(
      requestNativeConfirmation("Run code?"),
      /did not return a boolean/,
    );
  } finally {
    if (previous === undefined) delete globalThis.window;
    else globalThis.window = previous;
  }
});
