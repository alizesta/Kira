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

test("preserves metadata-only SettingsChanged events for settings consumers", () => {
  const normalized = JSON.parse(normalizeEvent({
    protocol_version: 1,
    event_id: "evt-43",
    event_type: "settings_changed",
    character_id: "ren",
    payload: { key: "character_voice", apply_mode: "next_use", revision: 9 }
  }));
  assert.equal(normalized.kind, "event");
  assert.equal(normalized.event.event_type, "settings_changed");
  assert.equal(normalized.event.character_id, "ren");
  assert.deepEqual(normalized.event.payload, {
    key: "character_voice", apply_mode: "next_use", revision: 9
  });
  assert.equal("value" in normalized.event.payload, false);
});
