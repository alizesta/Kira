import test from "node:test";
import assert from "node:assert/strict";
import { createDomainRequest } from "../packages/settings/src/domain-request.js";

test("domain requests propagate a character scope into the IPC envelope", () => {
  const payload = { keys: ["character_tts_profiles"], character_id: "mika" };
  const request = createDomainRequest("settings.get", payload, "test-1");

  assert.equal(request.character_id, "mika");
  assert.equal(request.payload, payload);
  assert.equal(request.command, "settings.get");
});

test("domain requests omit an empty or missing character scope", () => {
  const request = createDomainRequest("settings.get", { keys: ["voice_rate"] }, "test-2");
  const empty = createDomainRequest("settings.get", { character_id: "  " }, "test-3");

  assert.equal(Object.hasOwn(request, "character_id"), false);
  assert.equal(Object.hasOwn(empty, "character_id"), false);
});
