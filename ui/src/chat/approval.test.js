import test from "node:test";
import assert from "node:assert/strict";
import { requestOwnerApproval } from "./approval.js";

test("awaits Tauri's asynchronous confirmation and returns a boolean", async () => {
  assert.equal(await requestOwnerApproval("Run desktop action?", async () => true), true);
  assert.equal(await requestOwnerApproval("Run desktop action?", async () => false), false);
});

test("also accepts synchronous browser confirmation results", async () => {
  assert.equal(await requestOwnerApproval("Run desktop action?", () => true), true);
  assert.equal(await requestOwnerApproval("Run desktop action?", () => false), false);
});

test("does not coerce non-boolean confirmation results into approval", async () => {
  await assert.rejects(
    requestOwnerApproval("Run desktop action?", async () => ({ approved: true })),
    /did not return a boolean/,
  );
  await assert.rejects(
    requestOwnerApproval("Run desktop action?", async () => "true"),
    /did not return a boolean/,
  );
  await assert.rejects(
    requestOwnerApproval("Run desktop action?", async () => null),
    /did not return a boolean/,
  );
});

test("dialog failures propagate so the caller can report and fail closed", async () => {
  await assert.rejects(
    requestOwnerApproval("Run desktop action?", async () => { throw new Error("dialog failed"); }),
    /dialog failed/,
  );
  await assert.rejects(
    requestOwnerApproval("Run desktop action?", undefined),
    /dialog is unavailable/,
  );
});
