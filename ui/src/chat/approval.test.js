import test from "node:test";
import assert from "node:assert/strict";
import { requestOwnerApproval } from "./approval.js";

test("awaits the native platform confirmation and returns its boolean", async () => {
  const calls = [];
  const nativeConfirm = async (...args) => {
    calls.push(args);
    return true;
  };
  assert.equal(await requestOwnerApproval("Run desktop action?", { nativeConfirm }), true);
  assert.deepEqual(calls, [["Run desktop action?"]]);
});

test("forwards both approval and denial from the native dialog", async () => {
  assert.equal(
    await requestOwnerApproval("approve?", { nativeConfirm: async () => true }),
    true,
  );
  assert.equal(
    await requestOwnerApproval("deny?", { nativeConfirm: async () => false }),
    false,
  );
});

test("uses synchronous browser confirm only when the native dialog is unavailable", async () => {
  const seen = [];
  assert.equal(
    await requestOwnerApproval("browser approval?", {
      nativeConfirm: async () => undefined,
      browserConfirm: message => { seen.push(message); return true; },
    }),
    true,
  );
  assert.deepEqual(seen, ["browser approval?"]);
});

test("does not coerce a non-boolean native or browser result into approval", async () => {
  for (const value of [{ approved: true }, "true", null, 1]) {
    await assert.rejects(
      requestOwnerApproval("Run desktop action?", { nativeConfirm: async () => value }),
      /did not return a boolean/,
    );
    await assert.rejects(
      requestOwnerApproval("Run desktop action?", {
        nativeConfirm: async () => undefined,
        browserConfirm: () => value,
      }),
      /did not return a boolean/,
    );
  }
});

test("native dialog failures propagate and fail closed", async () => {
  await assert.rejects(
    requestOwnerApproval("Run desktop action?", {
      nativeConfirm: async () => { throw new Error("dialog failed"); },
    }),
    /dialog failed/,
  );
  await assert.rejects(
    requestOwnerApproval("Run desktop action?", {
      nativeConfirm: async () => undefined,
      browserConfirm: undefined,
    }),
    /dialog is unavailable/,
  );
});
