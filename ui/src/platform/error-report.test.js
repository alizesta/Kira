import test from "node:test";
import assert from "node:assert/strict";
import { createErrorReporter, errorText } from "./error-report.js";

test("an on-screen error is reported once per window, with its detail text", async () => {
  const sent = [];
  let clock = 0;
  const report = createErrorReporter((command, payload) => sent.push([command, payload]), () => clock);
  const banner = { querySelector: () => ({ textContent: "  Live   failed " }), textContent: "Error Live failed ×" };
  assert.equal(report(errorText(banner)), true);
  assert.equal(report(errorText(banner)), false);
  clock = 31_000;
  assert.equal(report(errorText(banner)), true);
  await Promise.resolve();
  assert.deepEqual(sent[0], ["console.report", { level: "error", message: "Live failed" }]);
});
