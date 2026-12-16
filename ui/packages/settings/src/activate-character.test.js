import test from "node:test";
import assert from "node:assert/strict";
import { activateCharacter } from "./activate-character.js";

test("emotion failure after a committed preference is reported as secondary", async () => {
  const calls = [];
  const call = async (cmd, p) => {
    calls.push(cmd);
    if (cmd === "emotion.activate_character") throw new Error("emotion down");
    return { success: true };
  };
  const r = await activateCharacter(call, "ren", "rejected");
  assert.deepEqual(calls, ["character.set_active", "emotion.activate_character"]);
  assert.equal(r.secondaryError.message, "emotion down");
});

test("rejected preference throws and skips emotion", async () => {
  const calls = [];
  await assert.rejects(activateCharacter(async c => { calls.push(c); return false; }, "ren", "rejected"), /rejected/);
  assert.deepEqual(calls, ["character.set_active"]);
});
