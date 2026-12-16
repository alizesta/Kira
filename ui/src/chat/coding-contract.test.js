import test from "node:test";
import assert from "node:assert/strict";
import { codingStopOutcome } from "./coding-contract.js";

test("coding.stop confirms a positive stop count from the Host object", () => {
  assert.equal(codingStopOutcome({ stopped: 1, result: true }), "stopped");
  assert.equal(codingStopOutcome({ stopped: 3, result: true }), "stopped");
});

test("coding.stop distinguishes an idle session from a malformed ack", () => {
  assert.equal(codingStopOutcome({ stopped: 0, result: false }), "none");
  assert.equal(codingStopOutcome({ stopped: 0, result: true }), "invalid");
  assert.equal(codingStopOutcome({ stopped: 1, result: false }), "invalid");
  assert.equal(codingStopOutcome(null), "invalid");
  assert.equal(codingStopOutcome(false), "invalid");
  assert.equal(codingStopOutcome([]), "invalid");
  assert.equal(codingStopOutcome({}), "invalid");
});
