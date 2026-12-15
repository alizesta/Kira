import assert from "node:assert/strict";
import test from "node:test";
import { mergeSupplementalMessages } from "./message-threading.js";

test("places tool events after the assistant answer in their owning turn", () => {
  const messages = [
    { id: "u1", role: "user", turnId: "turn-1", text: "first" },
    { id: "a1", role: "assistant", turnId: "turn-1", text: "answer" },
    { id: "u2", role: "user", turnId: "turn-2", text: "second" }
  ];
  const tool = { id: "tool-1", role: "assistant", turnId: "turn-1", threadOnly: true, text: "kode.run" };

  assert.deepEqual(
    mergeSupplementalMessages(messages, [tool]).map(item => item.id),
    ["u1", "a1", "tool-1", "u2"]
  );
});

test("keeps multiple tool events in arrival order within the same turn", () => {
  const messages = [
    { id: "u1", role: "user", turnId: "turn-1" },
    { id: "a1", role: "assistant", turnId: "turn-1" },
    { id: "u2", role: "user", turnId: "turn-2" }
  ];
  const tools = [
    { id: "tool-1", turnId: "turn-1", threadOnly: true },
    { id: "tool-2", turnId: "turn-1", threadOnly: true },
    { id: "tool-3", turnId: "turn-1", threadOnly: true }
  ];

  assert.deepEqual(
    mergeSupplementalMessages(messages, tools).map(item => item.id),
    ["u1", "a1", "tool-1", "tool-2", "tool-3", "u2"]
  );
});

test("does not leak an unanchored tool event to the bottom of the transcript", () => {
  const messages = [{ id: "u1", role: "user", turnId: "turn-1" }];
  const unanchored = { id: "tool-1", turnId: "missing-turn", threadOnly: true };
  const local = { id: "local-1", role: "assistant", text: "local", kind: "local" };

  assert.deepEqual(
    mergeSupplementalMessages(messages, [unanchored, local]).map(item => item.id),
    ["u1", "local-1"]
  );
});

test("deduplicates supplemental messages by stable id", () => {
  const existing = { id: "tool-1", turnId: "turn-1", threadOnly: true };
  const messages = [
    { id: "u1", role: "user", turnId: "turn-1" },
    existing
  ];

  assert.deepEqual(
    mergeSupplementalMessages(messages, [existing]).map(item => item.id),
    ["u1", "tool-1"]
  );
});

test("keeps ordinary unscoped supplemental messages at the end", () => {
  const messages = [{ id: "u1", role: "user", turnId: "turn-1" }];
  const local = { id: "local-1", role: "assistant", kind: "local", text: "surprise" };

  assert.deepEqual(
    mergeSupplementalMessages(messages, [local]).map(item => item.id),
    ["u1", "local-1"]
  );
});
