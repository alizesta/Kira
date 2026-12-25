import test from "node:test";
import assert from "node:assert/strict";
import { visionState } from "./vision-indicator.js";
import { createIslandReply } from "./island-reply.js";

const run = { running: true, last_frame_sent_unix_ms: 10_000, expected_frame_interval_ms: 2000 };
const ready = { active_route: "gemini_live", phase: "ready", opening: false };

test("eyes follow Gemini Live and frame delivery", () => {
  const eyes = (vision, voice, now = 11_000) => visionState(vision, voice, now).eyes;
  assert.equal(eyes(run, ready), "seeing");
  assert.equal(eyes(run, ready, 60_000), "connecting");
  assert.equal(eyes(run, { opening: true }), "connecting");
  assert.equal(eyes({ running: false }, ready), "closed");
  assert.equal(eyes({ ...run, last_error: "x" }, ready), "error");
  assert.equal(visionState({ running: false }, { phase: "stopped", last_error_message: "bad key" }).error, "bad key");
  assert.equal(visionState({ running: false }, null).on, false);
});

test("the cat bar follows the state and opens for an error", async t => {
  t.mock.timers.enable({ apis: ["setTimeout"] });
  const log = [];
  const win = new Proxy({}, { get: (_, name) => async () => { log.push(name); } });
  class Size {}
  const tauri = {
    window: { getCurrentWindow: () => win, primaryMonitor: async () => null },
    dpi: { LogicalSize: Size, PhysicalPosition: Size }
  };
  let view;
  const show = createIslandReply(tauri, next => { view = next; });
  await show.setVision({ on: false, eyes: "error", error: "old" });
  assert.equal(view, undefined);
  await show.setVision({ on: true, eyes: "seeing", error: "" });
  assert.deepEqual(view, { bar: true, eyes: "seeing" });
  await show.setVision({ on: true, eyes: "error", error: "boom" });
  assert.deepEqual(view, { bar: true, eyes: "error", error: "boom" });
  t.mock.timers.tick(6000);
  await show.idle();
  assert.deepEqual(view, { bar: true, eyes: "error" });
  await show.setVision({ on: false, eyes: "closed", error: "" });
  assert.deepEqual(view, { bar: true, eyes: "closed" });
  t.mock.timers.tick(2500);
  await show.idle();
  assert.equal(view, null);
  assert.ok(log.includes("hide"));
});
