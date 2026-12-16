import test from "node:test";
import assert from "node:assert/strict";
import { classifyModelInstallEvent } from "./voice-install-events.js";

test("cancelled installs are not failures", () => {
  assert.equal(classifyModelInstallEvent({ kind: "ModelInstallFailed", details: { cancelled: true } }).phase, "cancelled");
});

test("real failures keep their message", () => {
  const r = classifyModelInstallEvent({ kind: "ModelInstallFailed", message: "disk full", details: { cancelled: false } });
  assert.deepEqual(r, { phase: "failed", message: "disk full" });
});

test("start, completion and unrelated events", () => {
  assert.equal(classifyModelInstallEvent({ kind: "ModelInstallStarted" }).phase, "started");
  assert.equal(classifyModelInstallEvent({ type: "ModelInstallCompleted" }).phase, "completed");
  assert.equal(classifyModelInstallEvent({ kind: "CallState" }), null);
});
