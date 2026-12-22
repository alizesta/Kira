import test from "node:test";
import assert from "node:assert/strict";
import {
  MAX_SCREENSHOT_CHAT_B64_CHARS,
  screenshotMessageFromEvent
} from "./screenshot-delivery.js";

const context = {
  activeRequestId: "run-1",
  toolProgressRequestId: "",
  eventCharacter: "kira",
  activeCharacter: "kira",
  eventSession: "session-1",
  activeSession: "session-1",
  locale: "fa",
  createdAt: "2026-12-22T00:00:00.000Z"
};

test("a current Kira one-shot screenshot becomes a visible assistant image message", () => {
  const message = screenshotMessageFromEvent({
    run_id: "run-1",
    mime: "image/png",
    b64: "AQID"
  }, context);

  assert.equal(message.role, "assistant");
  assert.equal(message.text, "این هم اسکرین‌شات صفحه.");
  assert.equal(message.createdAt, context.createdAt);
  assert.deepEqual(message.attachments, [{
    name: "screen-capture.png",
    kind: "image",
    mime: "image/png",
    b64: "AQID",
    size: 3
  }]);
});

test("padded base64 reports its exact decoded byte length", () => {
  const message = screenshotMessageFromEvent({
    run_id: "run-1",
    mime: "image/png",
    b64: "AQI="
  }, context);
  assert.equal(message.attachments[0].size, 2);
});

test("screenshot attachments are scoped to the active Kira request and session", () => {
  assert.equal(screenshotMessageFromEvent({
    run_id: "other-run", mime: "image/png", b64: "AQID"
  }, context), null);
  assert.equal(screenshotMessageFromEvent({
    run_id: "run-1", mime: "image/png", b64: "AQID"
  }, { ...context, eventCharacter: "ren" }), null);
  assert.equal(screenshotMessageFromEvent({
    run_id: "run-1", mime: "image/png", b64: "AQID"
  }, { ...context, activeCharacter: "mika" }), null);
  assert.equal(screenshotMessageFromEvent({
    run_id: "run-1", mime: "image/png", b64: "AQID"
  }, { ...context, eventSession: "stale-session" }), null);
});

test("only bounded, valid PNG base64 is displayed", () => {
  for (const payload of [
    { run_id: "run-1", mime: "image/jpeg", b64: "AQID" },
    { run_id: "run-1", mime: "image/png", b64: "not-base64!" },
    { run_id: "run-1", mime: "image/png", b64: "AQI" },
    { run_id: "run-1", mime: "image/png", b64: "A".repeat(MAX_SCREENSHOT_CHAT_B64_CHARS + 4) }
  ]) {
    assert.equal(screenshotMessageFromEvent(payload, context), null);
  }
});
