import test from "node:test";
import assert from "node:assert/strict";
import { bubblePosition, createReplyCollector, fromPixels, islandPosition, screenPoint } from "./island-reply.js";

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

test("outlines an area and puts the bubble on the free side of it", () => {
  const screen = { position: { x: 0, y: 0 }, size: { width: 1920, height: 1080 }, scaleFactor: 1 };
  assert.deepEqual(screenPoint("[[box:100,200,300,400]]"), { x: 200, y: 300, w: 200, h: 200 });
  assert.equal(screenPoint("[[box:300,200,100,400]]"), null);
  assert.equal(bubblePosition(screen, { x: 500, y: 100 }).below, true);
  assert.equal(bubblePosition(screen, { x: 500, y: 980 }).below, false);
});

test("exact pixel marks are converted with the real screen size", () => {
  const screen = { position: { x: 0, y: 0 }, size: { width: 2000, height: 1000 }, scaleFactor: 1 };
  assert.deepEqual(fromPixels(screenPoint("[[px:1500,500,200,100]]"), screen), { x: 750, y: 500, w: 100, h: 100 });
  assert.equal(fromPixels(screenPoint("[[px:2500,500,10,10]]"), screen), null);
});
