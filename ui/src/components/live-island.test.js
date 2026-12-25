import test from "node:test";
import assert from "node:assert/strict";
import { liveReplies } from "./live-island.js";

test("keeps only finished assistant transcripts", () => {
  const live = (type, role, text) => ({ kind: "live", message: JSON.stringify({ type, details: { role, text } }) });
  assert.deepEqual(liveReplies({ events: [live("transcript", "user", "a"), live("transcript", "assistant", " b "),
    live("turn_complete"), { kind: "live", message: "x" }, { kind: "transcript_final", text: "c" }] }), ["b"]);
});

test("a mark call rings the spot and the spoken answer stays beside it", () => {
  const live = (type, details) => ({ kind: "live", message: JSON.stringify({ type, details }) });
  const state = {};
  const mark = live("tool_call", { functionCalls: [{ name: "desktop_mark_screen", args: { x1: 1, y1: 2, x2: 30, y2: 40, label: "Save" } }] });
  const said = live("transcript", { role: "assistant", text: "Press that" });
  assert.deepEqual(liveReplies({ events: [mark] }, state, 0), ["Save [[box:1,2,30,40]]"]);
  assert.deepEqual(liveReplies({ events: [said] }, state, 500), ["Press that [[box:1,2,30,40]]"]);
  assert.deepEqual(liveReplies({ events: [said] }, state, 600), ["Press that"]);
});
