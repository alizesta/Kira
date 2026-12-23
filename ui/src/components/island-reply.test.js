import test from "node:test";
import assert from "node:assert/strict";
import { createReplyCollector } from "./island-reply.js";

test("collects streamed chunks into one reply and ignores cancelled requests", () => {
  const replies = [];
  const feed = createReplyCollector(text => replies.push(text));
  const chunk = (id, text) => feed(JSON.stringify({ kind: "stream", stream: { request_id: id, chunk: text } }));
  const end = (id, type) => feed(JSON.stringify({ kind: "event", event: { event_type: type, request_id: id, payload: {} } }));
  chunk("a", "**Hel"); chunk("a", "lo**"); end("a", "request_completed");
  chunk("b", "never"); end("b", "request_cancelled");
  assert.deepEqual(replies, ["Hello"]);
});
