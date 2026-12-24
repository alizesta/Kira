import test from "node:test";
import assert from "node:assert/strict";
import { createReplyCollector, islandPosition, screenPoint } from "./island-reply.js";

test("collects streamed chunks into one reply and ignores cancelled requests", () => {
  const replies = [];
  const feed = createReplyCollector(text => replies.push(text));
  const chunk = (id, text) => feed(JSON.stringify({ kind: "stream", stream: { request_id: id, chunk: text } }));
  const end = (id, type) => feed(JSON.stringify({ kind: "event", event: { event_type: type, request_id: id, payload: {} } }));
  chunk("a", "**Hel"); chunk("a", "lo**"); end("a", "request_completed");
  chunk("b", "never"); end("b", "request_cancelled");
  assert.deepEqual(replies, ["Hello"]);
});

test("places the island next to the point the reply names", () => {
  const screen = { position: { x: 0, y: 0 }, size: { width: 1920, height: 1080 }, scaleFactor: 1 };
  assert.deepEqual(screenPoint("here [[at:500,500]]"), { x: 500, y: 500 });
  assert.equal(screenPoint("here [[at:1500,5]]"), null);
  assert.deepEqual(islandPosition(screen, null), { x: 770, y: 0 });
  assert.deepEqual(islandPosition(screen, { x: 500, y: 500 }), { x: 770, y: 564 });
  assert.deepEqual(islandPosition(screen, { x: 1000, y: 1000 }), { x: 1540, y: 944 });
});
