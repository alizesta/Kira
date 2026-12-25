import test from "node:test";
import assert from "node:assert/strict";
import { onVoiceEvents, pullVoiceEvents } from "./voice-events.js";

test("a batch pulled by one reader reaches every reader", async () => {
  const seen = [];
  const offA = onVoiceEvents(() => { throw new Error("broken reader"); });
  const offB = onVoiceEvents(result => seen.push(result.events.length));
  await pullVoiceEvents(async () => ({ events: [1, 2] }));
  offA();
  offB();
  await pullVoiceEvents(async () => ({ events: [1] }));
  assert.deepEqual(seen, [2]);
});
