import { readFile, writeFile } from "node:fs/promises";
import path from "node:path";
import { fileURLToPath } from "node:url";

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
const schemaPath = path.resolve(root, "../aone/ui_bridge/ui-bridge-v1.schema.json");
const outputPath = path.join(root, "src/bridge/contracts.ts");

function toType(schema) {
  if (Object.hasOwn(schema, "const")) return JSON.stringify(schema.const);
  if (Array.isArray(schema.enum)) return schema.enum.map(value => JSON.stringify(value)).join(" | ");
  if (schema.type === "array") return `Array<${toType(schema.items || {})}>`;
  if (schema.type === "object" || schema.properties !== undefined) {
    const properties = Object.entries(schema.properties || {});
    if (properties.length === 0) {
      return schema.additionalProperties === false
        ? "Record<string, never>"
        : "Record<string, unknown>";
    }
    const required = new Set(schema.required || []);
    return `{\n${properties.map(([key, value]) =>
      `    ${JSON.stringify(key)}${required.has(key) ? "" : "?"}: ${toType(value)};`
    ).join("\n")}\n  }`;
  }
  if (schema.type === "string") return "string";
  if (schema.type === "integer" || schema.type === "number") return "number";
  if (schema.type === "boolean") return "boolean";
  return "unknown";
}

function generate(schema) {
  const commands = schema["x-aone-commands"];
  const events = schema["x-aone-events"];
  if (!commands || !events || Object.keys(commands).length === 0) {
    throw new Error("The canonical IPC schema is missing command or event definitions.");
  }
  const names = Object.keys(commands);
  return `/* eslint-disable */
// GENERATED FILE — DO NOT EDIT.
// Source: aone/ui_bridge/ui-bridge-v1.schema.json
// Regenerate: npm run contracts:generate (from ui/)

export const BRIDGE_PROTOCOL_VERSION = 1 as const;
export type CharacterId = string;
export type BridgeCommand = ${names.map(name => JSON.stringify(name)).join(" | ")};

export type BridgeEventType =
  ${events.map(name => JSON.stringify(name)).join(" |\n  ")};

export interface BridgeError {
  code: string;
  message: string;
  recoverable: boolean;
  details?: Record<string, unknown>;
}

export interface CommandRequest<C extends BridgeCommand = BridgeCommand> {
  protocol_version: typeof BRIDGE_PROTOCOL_VERSION;
  request_id: string;
  command: C;
  character_id?: CharacterId;
  payload: CommandPayloadMap[C];
}

export interface CommandResponse {
  protocol_version: typeof BRIDGE_PROTOCOL_VERSION;
  request_id: string;
  ok: boolean;
  payload: Record<string, unknown>;
  error?: BridgeError;
}

export interface EventEnvelope<T = Record<string, unknown>> {
  protocol_version: typeof BRIDGE_PROTOCOL_VERSION;
  event_id: string;
  event_type: BridgeEventType;
  timestamp: string;
  character_id?: CharacterId;
  session_id?: string;
  request_id?: string;
  payload: T;
}

export interface StreamChunk {
  protocol_version: typeof BRIDGE_PROTOCOL_VERSION;
  stream_id: string;
  request_id?: string;
  sequence: number;
  chunk: string;
  done: boolean;
}

export interface CommandPayloadMap {
${names.map(name => `  ${JSON.stringify(name)}: ${toType(commands[name])};`).join("\n")}
}

export type PayloadFor<C extends BridgeCommand> = CommandPayloadMap[C];
`;
}

const source = generate(JSON.parse(await readFile(schemaPath, "utf8")));
if (process.argv.includes("--check")) {
  const current = (await readFile(outputPath, "utf8").catch(() => "")).replace(/\r\n/g, "\n");
  if (current !== source) {
    process.stderr.write("Bridge contracts are stale. Run npm run contracts:generate.\n");
    process.exitCode = 1;
  }
} else {
  await writeFile(outputPath, source, "utf8");
}
