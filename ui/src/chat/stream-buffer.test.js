import test from "node:test";
import assert from "node:assert/strict";
import {
  MAX_STREAM_DISPLAY_BYTES,
  appendUtf8WithinLimit,
  takeUtf8Prefix
} from "./stream-buffer.js";

test("keeps UTF-8 prefixes within an exact byte budget", () => {
  const source = "الف🧠".repeat(10);
  const encoded = new TextEncoder().encode(source);
  for (let limit = 0; limit <= encoded.length; limit += 1) {
    const result = takeUtf8Prefix(source, limit);
    assert.ok(result.bytes <= limit);
    assert.equal(new TextEncoder().encode(result.text).length, result.bytes);
    assert.doesNotThrow(() => new TextEncoder().encode(result.text));
    assert.equal(result.truncated, result.bytes < encoded.length);
  }
});

test("appends only the bytes remaining in the per-response budget", () => {
  const prefix = appendUtf8WithinLimit(3, "ab🧠cd", 8);
  assert.equal(prefix.text, "ab");
  assert.equal(prefix.bytes, 2);
  assert.equal(prefix.truncated, true);
  const exhausted = appendUtf8WithinLimit(8, "more", 8);
  assert.deepEqual(exhausted, { text: "", bytes: 0, truncated: true });
});

test("accepts a full response up to the same 4 MiB limit used by Core", () => {
  const response = "x".repeat(MAX_STREAM_DISPLAY_BYTES);
  const result = takeUtf8Prefix(response);
  assert.equal(result.text.length, MAX_STREAM_DISPLAY_BYTES);
  assert.equal(result.bytes, MAX_STREAM_DISPLAY_BYTES);
  assert.equal(result.truncated, false);
  const over = takeUtf8Prefix(response + "y");
  assert.equal(over.text.length, MAX_STREAM_DISPLAY_BYTES);
  assert.equal(over.truncated, true);
});

test("rejects invalid byte budgets instead of silently disabling the cap", () => {
  assert.throws(() => takeUtf8Prefix("x", -1), /non-negative/);
  assert.throws(() => takeUtf8Prefix("x", 1.5), /non-negative/);
  assert.throws(() => appendUtf8WithinLimit(-1, "x"), /Current UTF-8 byte count/);
});
