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

test("restores a local Kode turn at its timestamp after history reload and attaches later output", () => {
  const messages = [
    { id: "older", role: "user", turnId: "turn-old", createdAt: "2026-12-15T10:00:00.000Z" },
    { id: "newer", role: "user", turnId: "turn-new", createdAt: "2026-12-15T12:00:00.000Z" }
  ];
  const localTurn = {
    id: "kode-user-turn-k",
    role: "user",
    turnId: "kode-turn-k",
    createdAt: "2026-12-15T11:00:00.000Z"
  };
  const tool = {
    id: "kode-output-1",
    role: "assistant",
    turnId: "kode-turn-k",
    threadOnly: true,
    createdAt: "2026-12-15T11:01:00.000Z"
  };

  assert.deepEqual(
    mergeSupplementalMessages(messages, [localTurn, tool]).map(item => item.id),
    ["older", "kode-user-turn-k", "kode-output-1", "newer"]
  );
});

test("a sent screenshot stays where it was taken", () => {
  const messages = [
    { id: "u1", role: "user", createdAt: "2026-12-22T09:00:00.000Z" },
    { id: "u2", role: "user", createdAt: "2026-12-22T09:02:00.000Z" }
  ];
  const shot = { id: "screenshot-1", role: "assistant", anchorByTime: true, createdAt: "2026-12-22T09:01:00.000Z" };
  assert.deepEqual(mergeSupplementalMessages(messages, [shot]).map(item => item.id), ["u1", "screenshot-1", "u2"]);
});
