import test from "node:test";
import assert from "node:assert/strict";
import { createErrorReporter, errorText, formatBoundaryError } from "./error-report.js";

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

test("React boundary diagnostics include the exception and bounded component stack", () => {
  const detail = formatBoundaryError(
    Object.assign(new TypeError("Cannot read properties of undefined"), {
      stack: "TypeError: Cannot read properties of undefined\\n    at render (ChatWorkspace.jsx:42)"
    }),
    { componentStack: "\n    at ChatWorkspace (ChatWorkspace.jsx:42)\n    at AppContent (App.jsx:80)" }
  );
  assert.match(detail, /react-boundary/);
  assert.match(detail, /TypeError: Cannot read properties of undefined/);
  assert.match(detail, /ChatWorkspace/);\n  assert.match(detail, /stack: at render/);
  assert.ok(detail.length <= 500);
});

test("React boundary diagnostics do not stringify arbitrary thrown values", () => {
  const detail = formatBoundaryError({ toString() { throw new Error("must not execute"); } }, {});
  assert.match(detail, /UnknownError/);
  assert.match(detail, /non-Error value/);
  assert.ok(detail.length <= 500);
});
