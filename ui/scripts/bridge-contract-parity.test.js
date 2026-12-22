import test from "node:test";
import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import path from "node:path";
import { fileURLToPath } from "node:url";

const here = path.dirname(fileURLToPath(import.meta.url));
const schemaPath = path.resolve(here, "../../kira/ui_bridge/ui-bridge-v1.schema.json");
const contractsPath = path.resolve(here, "../src/bridge/contracts.ts");

async function loadContracts() {
  const [schemaText, generated] = await Promise.all([
    readFile(schemaPath, "utf8"),
    readFile(contractsPath, "utf8")
  ]);
  // Git checkouts on Windows may materialize CRLF; normalize before parsing generated blocks.
  return { schema: JSON.parse(schemaText), generated: generated.replace(/\r\n/g, "\n") };
}

test("generated TypeScript command and event unions cover the canonical schema exactly", async () => {
  const { schema, generated } = await loadContracts();
  const commands = Object.keys(schema["x-kira-commands"] || {}).sort();
  const events = [...(schema["x-kira-events"] || [])].sort();

  assert.ok(commands.length > 0, "canonical schema must declare commands");
  assert.ok(events.length > 0, "canonical schema must declare events");

  const commandUnion = generated.match(/export type BridgeCommand = ([^;]+);/)?.[1] || "";
  const eventUnion = generated.match(/export type BridgeEventType =\s*([\s\S]*?);/)?.[1] || "";
  const generatedCommands = [...commandUnion.matchAll(/"([^"]+)"/g)].map((match) => match[1]).sort();
  const generatedEvents = [...eventUnion.matchAll(/"([^"]+)"/g)].map((match) => match[1]).sort();
  assert.deepEqual(generatedCommands, commands, "generated command union must not contain stale commands");
  assert.deepEqual(generatedEvents, events, "generated event union must not contain stale events");

  const mapMatch = generated.match(/^export interface CommandPayloadMap\s*\{([\s\S]*?)^\}/m);
  assert.ok(mapMatch, "generated payload map must be present");
  const payloadMap = mapMatch[1];
  for (const command of commands) {
    assert.ok(generated.includes(JSON.stringify(command)), `generated command union is missing ${command}`);
    if (Object.keys(schema["x-kira-commands"][command].properties || {}).length === 0
      && payloadMap.includes(`  ${JSON.stringify(command)}: Record<string, never>;`)) continue;
    const entryStart = payloadMap.indexOf(`  ${JSON.stringify(command)}: {`);
    assert.ok(entryStart >= 0, `generated payload map is missing ${command}`);
    const nextEntry = payloadMap.slice(entryStart + 1).search(/\n  "[a-z_]+\.[a-z_]+": /);
    const entryEnd = nextEntry < 0 ? -1 : entryStart + 1 + nextEntry;
    const entry = payloadMap.slice(entryStart, entryEnd < 0 ? payloadMap.length : entryEnd);
    for (const property of Object.keys(schema["x-kira-commands"][command].properties || {})) {
      assert.ok(entry.includes(`${JSON.stringify(property)}:`) || entry.includes(`${JSON.stringify(property)}?:`),
        `generated payload for ${command} is missing property ${property}`);
    }
  }
  for (const event of events) {
    assert.ok(generated.includes(JSON.stringify(event)), `generated event union is missing ${event}`);
  }
});

test("manual chat compaction is declared in the command and event contracts", async () => {
  const { schema, generated } = await loadContracts();
  const command = schema["x-kira-commands"]["chat.compact_session"];
  assert.ok(command, "manual compaction command must be in the canonical schema");
  assert.deepEqual(command.required, ["session_id", "character_id", "conversation_id"]);
  assert.equal(command.additionalProperties, false);
  assert.deepEqual(Object.keys(command.properties).sort(), ["character_id", "conversation_id", "session_id"]);
  for (const event of ["session_compaction_started", "session_compacted", "session_compaction_failed"]) {
    assert.ok(schema["x-kira-events"].includes(event), `canonical schema is missing ${event}`);
    assert.ok(generated.includes(JSON.stringify(event)), `generated event union is missing ${event}`);
  }
  const workspace = await readFile(path.resolve(here, "../src/chat/ChatWorkspace.jsx"), "utf8");
  assert.ok(workspace.includes('call("chat.compact_session"'));
});

test("Chat edit/regenerate uses atomic replacement and no legacy delete command", async () => {
  const { schema, generated } = await loadContracts();
  const commands = schema["x-kira-commands"];
  assert.equal(commands["chat.delete_turn_messages"], undefined);
  assert.deepEqual(commands["chat.submit_message"].properties.metadata.properties.action.enum, ["edit", "regenerate"]);
  assert.equal(commands["chat.submit_message"].properties.metadata.properties.replaces_turn_id.type, "string");
  assert.deepEqual(commands["chat.submit_message"].properties.metadata.required, ["action", "replaces_turn_id"]);
  assert.equal(commands["chat.submit_message"].properties.metadata.additionalProperties, false);
  assert.ok(commands["chat.get_turn_attachments"], "attachment retrieval remains a supported command");
  assert.ok(generated.includes('"chat.get_turn_attachments"'));
  assert.ok(!generated.includes('"chat.delete_turn_messages"'));
});

test("ChatWorkspace uses atomic edit/regenerate and restores the original history on failure", async () => {
  const [workspace, hostHistory, sqliteStore] = await Promise.all([
    readFile(path.resolve(here, "../src/chat/ChatWorkspace.jsx"), "utf8"),
    readFile(path.resolve(here, "../../rust/kira_host/src/history.rs"), "utf8"),
    readFile(path.resolve(here, "../../rust/kira_host/src/sqlite_store.rs"), "utf8")
  ]);

  assert.ok(!workspace.includes("chat.delete_turn_messages"));
  assert.ok(workspace.includes('replacementMetadata("edit", replacementTurnId)'));
  assert.ok(workspace.includes('replacementMetadata("regenerate", message.turnId)'));
  assert.ok(workspace.includes("readTurnAttachments(payload)"));
  assert.ok(workspace.includes("await loadMessages(activeCharacterRef.current, conversationId)"));
  assert.ok(workspace.includes("Cancel edit"));
  assert.ok(!hostHistory.includes("chat.delete_turn_messages"));
  assert.ok(!sqliteStore.includes("pub fn delete_turn"));
  assert.ok(!sqliteStore.includes("store.delete_turn"));
});

test("Vision, Game Mode and MCP contracts retain safety bounds", async () => {
  const { schema } = await loadContracts();
  const commands = schema["x-kira-commands"];

  assert.deepEqual(commands["vision.set_profile"].properties.profile.enum, ["competitive_safe", "story"]);
  assert.equal(commands["vision.set_budget"].properties.interval_seconds.minimum, 1);
  assert.equal(commands["vision.set_budget"].properties.interval_seconds.maximum, 60);
  for (const removed of ["vision.cancel_session", "eye_stream.start", "eye_stream.stop", "eye_stream.state"]) {
    assert.equal(commands[removed], undefined, `${removed} must not expose an unconsumed Eye stream`);
  }
  assert.equal(commands["game_mode.permissions"].required.includes("profile"), true);
  for (const removed of ["game_audio.start", "game_audio.stop", "game_audio.level", "news.list", "news.refresh"]) {
    assert.equal(commands[removed], undefined, `${removed} must stay outside the capability contract`);
  }
  assert.deepEqual(commands["mcp.list"].properties, {});
  assert.equal(commands["mcp.list"].additionalProperties, false);
});

test("one-shot screenshot attachment event is registered in the canonical Bridge contract", async () => {
  const { schema, generated } = await loadContracts();
  const event = "chat.screenshot_attachment";
  assert.ok(schema["x-kira-events"].includes(event), "Host-published screenshot event must be registered");
  assert.ok(generated.includes(JSON.stringify(event)), "generated BridgeEventType must include screenshot delivery");
  const workspace = await readFile(path.resolve(here, "../src/chat/ChatWorkspace.jsx"), "utf8");
  const hostWorker = await readFile(path.resolve(here, "../../rust/kira_host/src/chat/worker.rs"), "utf8");
  assert.ok(workspace.includes('type === "chat.screenshot_attachment"'), "Chat must consume the registered event");
  assert.ok(hostWorker.includes('"chat.screenshot_attachment"'), "Host must publish the same event name");
});
