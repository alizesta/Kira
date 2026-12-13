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
  return { schema: JSON.parse(schemaText), generated };
}

test("generated TypeScript command and event unions cover the canonical schema exactly", async () => {
  const { schema, generated } = await loadContracts();
  const commands = Object.keys(schema["x-kira-commands"] || {}).sort();
  const events = [...(schema["x-kira-events"] || [])].sort();

  assert.ok(commands.length > 0, "canonical schema must declare commands");
  assert.ok(events.length > 0, "canonical schema must declare events");

  for (const command of commands) {
    assert.ok(generated.includes(JSON.stringify(command)), `generated command union is missing ${command}`);
    assert.ok(generated.includes(`  ${JSON.stringify(command)}:`), `generated payload map is missing ${command}`);
  }
  for (const event of events) {
    assert.ok(generated.includes(JSON.stringify(event)), `generated event union is missing ${event}`);
  }
});

test("Vision, Eye Stream, Game Audio, News and MCP contracts retain safety bounds", async () => {
  const { schema } = await loadContracts();
  const commands = schema["x-kira-commands"];

  assert.deepEqual(commands["vision.set_profile"].properties.profile.enum, ["competitive_safe", "story"]);
  assert.equal(commands["vision.set_budget"].properties.interval_seconds.minimum, 1);
  assert.equal(commands["vision.set_budget"].properties.interval_seconds.maximum, 60);
  assert.equal(commands["eye_stream.start"].properties.user_confirmed.const, true);
  assert.equal(commands["game_audio.start"].properties.user_confirmed.const, true);
  assert.equal(commands["news.list"].properties.limit.maximum, 100);
  assert.deepEqual(commands["mcp.list"].properties, {});
  assert.equal(commands["mcp.list"].additionalProperties, false);
});
