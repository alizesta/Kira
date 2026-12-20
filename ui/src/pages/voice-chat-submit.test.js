import assert from "node:assert/strict";
import test from "node:test";

import { submitVoiceTranscriptToChat } from "./voice-chat-submit.js";

test("voice transcript reuses the active character conversation and preserves exact text", async () => {
  const calls = [];
  const transcript = "استیم رو باز کن";
  const result = await submitVoiceTranscriptToChat(async (command, payload) => {
    calls.push({ command, payload });
    if (command === "session.list") {
      return { sessions: [{ character_id: "kira", session_id: "session-1", conversation_id: "conversation-1" }] };
    }
    if (command === "chat.list_conversations") {
      return { conversations: [{ id: "conversation-1" }, { id: "conversation-2" }] };
    }
    if (command === "session.activate") return { session_id: "session-1" };
    if (command === "chat.submit_message") return { accepted: true, request_id: "request-1" };
    throw new Error("unexpected command: " + command);
  }, "kira", transcript);

  assert.deepEqual(result, {
    sessionId: "session-1",
    conversationId: "conversation-1",
    requestId: "request-1"
  });
  const submit = calls.find(item => item.command === "chat.submit_message");
  assert.deepEqual(submit.payload, {
    session_id: "session-1",
    character_id: "kira",
    conversation_id: "conversation-1",
    text: transcript,
    voice: true
  });
});

test("unknown and compound voice text is passed unchanged for Gemini fallback", async () => {
  const transcript = "استیم رو باز کن و بعد رمز را وارد کن";
  let submitted;
  await submitVoiceTranscriptToChat(async (command, payload) => {
    if (command === "session.list") return [{ character_id: "kira", session_id: "session-2" }];
    if (command === "chat.list_conversations") return [{ id: "conversation-2" }];
    if (command === "session.activate") return { session_id: "session-2" };
    if (command === "chat.submit_message") {
      submitted = payload;
      return { accepted: true };
    }
    throw new Error("unexpected command: " + command);
  }, "kira", transcript);
  assert.equal(submitted.text, transcript);
  assert.equal(submitted.voice, true);
});

test("creates a session and conversation when the selected character has none", async () => {
  const calls = [];
  await submitVoiceTranscriptToChat(async (command, payload) => {
    calls.push(command);
    if (command === "session.list") return { items: [] };
    if (command === "session.create") return { session_id: "new-session" };
    if (command === "chat.list_conversations") return { items: [] };
    if (command === "chat.create_conversation") {
      assert.equal(payload.character_id, "ren");
      assert.equal(payload.title, "Open calculator");
      return { conversation_id: "new-conversation" };
    }
    if (command === "session.activate") return { session_id: "new-session" };
    if (command === "chat.submit_message") return { accepted: true };
    throw new Error("unexpected command: " + command);
  }, "ren", "Open calculator");

  assert.deepEqual(calls, [
    "session.list",
    "session.create",
    "chat.list_conversations",
    "chat.create_conversation",
    "session.activate",
    "chat.submit_message"
  ]);
});

test("does not submit when the conversation cannot be activated", async () => {
  const calls = [];
  await assert.rejects(() => submitVoiceTranscriptToChat(async command => {
    calls.push(command);
    if (command === "session.list") return [{ character_id: "kira", session_id: "session-3" }];
    if (command === "chat.list_conversations") return [{ id: "conversation-3" }];
    if (command === "session.activate") return { session_id: "wrong-session" };
    throw new Error("submit must not be reached");
  }, "kira", "show logs"), /Could not activate/);
  assert.equal(calls.includes("chat.submit_message"), false);
});

test("rejects empty or unscoped transcripts before calling the bridge", async () => {
  let calls = 0;
  const call = async () => { calls += 1; };
  await assert.rejects(() => submitVoiceTranscriptToChat(call, "", "hello"), /No active character/);
  await assert.rejects(() => submitVoiceTranscriptToChat(call, "kira", "  "), /empty/);
  assert.equal(calls, 0);
});
