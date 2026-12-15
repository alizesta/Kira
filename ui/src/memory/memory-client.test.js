import test from "node:test";
import assert from "node:assert/strict";
import { createMemoryClient } from "./memory-client.js";

test("Memory commands preserve the selected character scope", () => {
  const calls = [];
  const client = createMemoryClient((...args) => { calls.push(args); });
  client.list("ren");
  client.backfillHistory("ren", 250);
  client.addNote("ren", "likes tea");
  client.updateItem("ren", "fact-1", "likes green tea");
  client.deleteItem("ren", "fact-1");
  client.forgetConversation("ren");
  client.forgetAll("ren");
  assert.deepEqual(calls, [
    ["memory.list", { character_id: "ren" }, "ren"],
    ["memory.backfill_history", { character_id: "ren", limit: 250 }, "ren"],
    ["memory.add_note", { character_id: "ren", text: "likes tea" }, "ren"],
    ["memory.update_item", { character_id: "ren", item_id: "fact-1", text: "likes green tea" }, "ren"],
    ["memory.delete_item", { character_id: "ren", item_id: "fact-1" }, "ren"],
    ["memory.forget_conversation", { character_id: "ren" }, "ren"],
    ["memory.forget_all", { character_id: "ren" }, "ren"]
  ]);
});

test("Memory client exposes shared character and active-character settings reads", () => {
  const calls = [];
  const client = createMemoryClient((...args) => { calls.push(args); });
  client.listCharacters();
  client.getActiveCharacter();
  assert.deepEqual(calls, [
    ["character.list", {}],
    ["settings.get", { keys: ["active_character_id"] }]
  ]);
});

test("Memory client rejects missing scope, item IDs and empty note content", () => {
  const client = createMemoryClient(() => assert.fail("transport must not be called"));
  assert.throws(() => client.list(""), /character id/);
  assert.throws(() => client.backfillHistory("kira", 0), /between 1 and 500/);
  assert.throws(() => client.backfillHistory("kira", 501), /between 1 and 500/);
  assert.throws(() => client.addNote("kira", " "), /cannot be empty/);
  assert.throws(() => client.updateItem("kira", "", "text"), /item id/);
  assert.throws(() => client.updateItem("kira", "fact-1", " "), /cannot be empty/);
  assert.throws(() => client.deleteItem("kira", ""), /item id/);
  assert.throws(() => client.forgetAll(""), /character id/);
});

test("Memory client requires an injected bridge transport", () => {
  assert.throws(() => createMemoryClient(undefined), /Core bridge transport/);
});
