import test from "node:test";
import assert from "node:assert/strict";
import { normalizeEvent } from "./tauri-compat.js";

test("preserves character and session scope when adapting stream events", () => {
  const normalized = JSON.parse(normalizeEvent({
    protocol_version: 1,
    event_id: "evt-42",
    event_type: "stream_chunk_received",
    character_id: "mika",
    session_id: "session-mika-1",
    payload: { request_id: "req-42", chunk: "hello" }
  }));
  assert.equal(normalized.kind, "stream");
  assert.deepEqual(normalized.stream, {
    request_id: "req-42",
    character_id: "mika",
    session_id: "session-mika-1",
    sequence: 42,
    chunk: "hello",
    done: false
  });
});
