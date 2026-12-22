import test from "node:test";
import assert from "node:assert/strict";
import { createHomeClient } from "./home-client.js";

test("Home client scopes character-owned reads and actions", () => {
  const calls = [];
  const client = createHomeClient((...args) => { calls.push(args); });
  client.listCharacters();
  client.listSessions();
  client.currentEmotion("mika");
  client.listConversations("mika");
  client.listNews("mika", 2);
  client.getMessages("mika", "conversation-1", 150);
  client.speak("mika", "Hello");
  assert.deepEqual(calls, [
    ["character.list", {}],
    ["session.list", {}],
    ["emotion.current", { character_id: "mika" }, "mika"],
    ["chat.list_conversations", { character_id: "mika", statuses: ["active", "closed"] }, "mika"],
    ["news.list", { character_id: "mika", limit: 2 }, "mika"],
    ["chat.get_messages", { character_id: "mika", conversation_id: "conversation-1", limit: 150 }, "mika"],
    ["voice.speak", { character_id: "mika", text: "Hello", test: false }, "mika"]
  ]);
});

test("Home client rejects invalid character, conversation and bounds", () => {
  const client = createHomeClient(() => assert.fail("transport must not be called"));
  assert.throws(() => client.currentEmotion(""), /character id/);
  assert.throws(() => client.listNews("kira", 0), /between 1 and 20/);
  assert.throws(() => client.getMessages("kira", ""), /Conversation id/);
  assert.throws(() => client.getMessages("kira", "c", 501), /between 1 and 500/);
  assert.throws(() => client.speak("kira", " "), /Read-aloud text/);
});

test("Home client requires a bridge transport", () => {
  assert.throws(() => createHomeClient(null), /Core bridge transport/);
});
