import test from "node:test";
import assert from "node:assert/strict";
import { requestOwnerApproval } from "./approval.js";

test("awaits the Tauri dialog Promise and returns its boolean", async () => {
  const calls = [];
  const dialog = {
    confirm: async (...args) => {
      calls.push(args);
      return true;
    },
  };
  assert.equal(await requestOwnerApproval("Run desktop action?", { dialog }), true);
  assert.deepEqual(calls, [[
    "Run desktop action?",
    { title: "Kira", kind: "warning" },
  ]]);
});

test("forwards both approval and denial from the asynchronous Tauri dialog", async () => {
  assert.equal(
    await requestOwnerApproval("approve?", { dialog: { confirm: async () => true } }),
    true,
  );
  assert.equal(
    await requestOwnerApproval("deny?", { dialog: { confirm: async () => false } }),
    false,
  );
});

test("uses synchronous browser confirm only when the Tauri dialog is unavailable", async () => {
  const seen = [];
  assert.equal(
    await requestOwnerApproval("browser approval?", {
      dialog: undefined,
      browserConfirm: message => { seen.push(message); return true; },
    }),
    true,
  );
  assert.deepEqual(seen, ["browser approval?"]);
});

test("does not coerce a non-boolean result into approval", async () => {
  for (const value of [{ approved: true }, "true", null, 1]) {
    await assert.rejects(
      requestOwnerApproval("Run desktop action?", {
        dialog: { confirm: async () => value },
      }),
      /did not return a boolean/,
    );
  }
});

test("dialog failures propagate so the caller can report and fail closed", async () => {
  await assert.rejects(
    requestOwnerApproval("Run desktop action?", {
      dialog: { confirm: async () => { throw new Error("dialog failed"); } },
    }),
    /dialog failed/,
  );
  await assert.rejects(
    requestOwnerApproval("Run desktop action?", { dialog: undefined, browserConfirm: undefined }),
    /dialog is unavailable/,
  );
});
