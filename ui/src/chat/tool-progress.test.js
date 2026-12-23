import test from "node:test";
import assert from "node:assert/strict";
import { finishToolProgress, updateToolProgress } from "./tool-progress.js";

test("ordinary Chat tool calls become visible running and terminal rows", () => {
  let rows = updateToolProgress([], { kind: "tool_call", name: "desktop_snapshot", eventId: "e1" });
  assert.deepEqual(rows, [{ id: "e1", name: "desktop_snapshot", status: "running" }]);

  rows = updateToolProgress(rows, { kind: "tool_result", name: "desktop_snapshot", eventId: "e2" });
  assert.deepEqual(rows, [{ id: "e1", name: "desktop_snapshot", status: "success" }]);
});

test("approval updates the active tool without losing its identity", () => {
  let rows = updateToolProgress([], { kind: "tool_call", name: "desktop_click", eventId: "e1" });
  rows = updateToolProgress(rows, { kind: "approval", name: "approval", eventId: "e2" });
  assert.deepEqual(rows, [{ id: "e1", name: "desktop_click", status: "approval" }]);
  rows = updateToolProgress(rows, { kind: "tool_error", name: "desktop_click", eventId: "e3" });
  assert.equal(rows[0].status, "error");
});

test("the latest same-name pending call is finalized", () => {
  let rows = updateToolProgress([], { kind: "tool_call", name: "desktop_click", eventId: "e1" });
  rows = updateToolProgress(rows, { kind: "tool_call", name: "desktop_click", eventId: "e2" });
  rows = updateToolProgress(rows, { kind: "tool_result", name: "desktop_click", eventId: "e3" });
  assert.deepEqual(rows.map(row => row.status), ["running", "success"]);
});

test("tool progress remains bounded and unknown events are ignored", () => {
  let rows = [];
  for (let i = 0; i < 12; i += 1) {
    rows = updateToolProgress(rows, { kind: "tool_call", name: `tool_${i}`, eventId: `e${i}` });
  }
  assert.equal(rows.length, 8);
  assert.equal(rows[0].name, "tool_4");
  assert.equal(updateToolProgress(rows, { kind: "unknown", name: "x" }), rows);
});

test("request terminal states close any still-running tool rows", () => {
  let rows = updateToolProgress([], { kind: "tool_call", name: "desktop_key", eventId: "e1" });
  rows = updateToolProgress(rows, { kind: "approval", eventId: "e2" });
  rows = finishToolProgress(rows, "cancelled");
  assert.deepEqual(rows.map(row => row.status), ["cancelled"]);
});
test("completed requests mark any pending tool rows successful", () => {
  let rows = updateToolProgress([], { kind: "tool_call", name: "desktop_live_frame", eventId: "e1" });
  rows = finishToolProgress(rows, "completed");
  assert.deepEqual(rows.map(row => row.status), ["success"]);
});
