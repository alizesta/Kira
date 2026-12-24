import test from "node:test";
import assert from "node:assert/strict";
import { liveReplies } from "./live-island.js";

test("keeps only finished assistant transcripts", () => {
  const live = (type, role, text) => ({ kind: "live", message: JSON.stringify({ type, details: { role, text } }) });
  assert.deepEqual(liveReplies({ events: [live("transcript", "user", "a"), live("transcript", "assistant", " b "),
    live("turn_complete"), { kind: "live", message: "x" }, { kind: "transcript_final", text: "c" }] }), ["b"]);
});
