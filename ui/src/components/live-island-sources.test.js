import test from "node:test";
import assert from "node:assert/strict";
import { liveReplies } from "./live-island.js";

const live = (type, details) => ({ kind: "live", message: JSON.stringify({ type, details }) });

test("search sources follow the answer they grounded", () => {
  const state = {};
  const replies = liveReplies({ events: [
    live("sources", { items: [{ title: "wiki.example", url: "https://wiki.example" }] }),
    live("transcript", { role: "assistant", text: "Dodge left." }),
    live("transcript", { role: "assistant", text: "Next." })
  ] }, state);
  assert.deepEqual(replies, ["Dodge left.\n🔗 wiki.example", "Next."]);
});
