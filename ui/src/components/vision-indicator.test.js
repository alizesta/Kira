import test from "node:test";
import assert from "node:assert/strict";
import { visionState } from "./vision-indicator.js";
import { createIslandReply } from "./island-reply.js";

const run = { running: true, last_frame_sent_unix_ms: 10_000, expected_frame_interval_ms: 2000 };
const ready = { active_route: "gemini_live", phase: "ready", opening: false };

test("active needs a fresh frame and a live session", () => {
  assert.equal(visionState({ running: false }, ready, 11_000), "disabled");
  assert.equal(visionState({ ...run, last_error: "x" }, ready, 11_000), "error");
  assert.equal(visionState({ ...run, last_frame_sent_unix_ms: null }, ready, 11_000), "starting");
  assert.equal(visionState(run, { opening: true }, 11_000), "reconnecting");
  assert.equal(visionState(run, null, 11_000), "stalled");
  assert.equal(visionState(run, ready, 60_000), "stalled");
});

test("the badge shows while vision is on and hides when it is off", async () => {
  const log = [];
  const win = new Proxy({}, { get: (_, name) => async () => { log.push(name); } });
  class Size {}
  const tauri = {
    window: { getCurrentWindow: () => win, primaryMonitor: async () => null },
    dpi: { LogicalSize: Size, PhysicalPosition: Size }
  };
  let view;
  const show = createIslandReply(tauri, next => { view = next; });
  await show.setVision("stalled");
  assert.deepEqual(view, { badge: true, vision: "stalled" });
  assert.ok(log.includes("show"));
  await show.setVision("disabled");
  assert.equal(view, null);
  assert.ok(log.includes("hide"));
});
