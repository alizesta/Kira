"""Generate UI bridge TypeScript and Python payload models from the canonical JSON Schema."""
from __future__ import annotations

import argparse
import json
from pathlib import Path
from typing import Any

PACKAGE_ROOT = Path(__file__).resolve().parent
REPOSITORY_ROOT = PACKAGE_ROOT.parents[1]
SCHEMA_PATH = PACKAGE_ROOT / "ui-bridge-v1.schema.json"
TYPESCRIPT_OUTPUT = REPOSITORY_ROOT / "ui-spike" / "src" / "bridge" / "contracts.ts"
PYTHON_OUTPUT = PACKAGE_ROOT / "generated.py"


def load_schema() -> dict[str, Any]:
    schema = json.loads(SCHEMA_PATH.read_text(encoding="utf-8"))
    commands = schema.get("x-kira-commands")
    if schema.get("$defs", {}).get("version", {}).get("const") != 1 or not isinstance(commands, dict):
        raise ValueError("Malformed UI bridge schema or missing command registry")
    return schema


def ts_type(schema: dict[str, Any]) -> str:
    if "$ref" in schema:
        return "BridgeError" if schema["$ref"].endswith("/bridgeError") else "unknown"
    kind = schema.get("type")
    if kind == "string":
        choices = schema.get("enum")
        return " | ".join(json.dumps(item, ensure_ascii=False) for item in choices) if choices else "string"
    if kind in {"integer", "number"}:
        return "number"
    if kind == "boolean":
        return "boolean"
    if kind == "array":
        return "Array<" + ts_type(schema.get("items") or {}) + ">"
    if kind == "object":
        properties = schema.get("properties") or {}
        if not properties:
            return "Record<string, unknown>" if schema.get("additionalProperties") is not False else "Record<string, never>"
        required = set(schema.get("required") or ())
        lines = ["{"]
        for name, child in properties.items():
            lines.append("  " + name + ("" if name in required else "?") + ": " + ts_type(child) + ";")
        lines.append("}")
        return "\n".join(lines)
    return "unknown"


def py_type(schema: dict[str, Any]) -> str:
    if "$ref" in schema:
        return "dict[str, Any]"
    kind = schema.get("type")
    if kind == "string":
        choices = schema.get("enum")
        return "Literal[" + ", ".join(repr(item) for item in choices) + "]" if choices else "str"
    if kind in {"integer", "number"}:
        return "int" if kind == "integer" else "float"
    if kind == "boolean":
        return "bool"
    if kind == "array":
        return "list[" + py_type(schema.get("items") or {}) + "]"
    if kind == "object":
        return "dict[str, Any]"
    return "Any"


def render_python(schema: dict[str, Any]) -> str:
    commands = schema["x-kira-commands"]
    events = schema.get("x-kira-events") or []
    command_literal = ", ".join(repr(name) for name in commands)
    event_literal = ", ".join(repr(name) for name in events)
    lines = [
        '"""GENERATED UI bridge command payload models. Do not edit by hand."""',
        "from __future__ import annotations",
        "",
        "from typing import Any, Literal, NotRequired, Required, TypedDict",
        "",
        "PROTOCOL_VERSION = 1",
        "COMMAND_NAMES = frozenset((" + command_literal + ",))",
        "EVENT_TYPES = frozenset((" + event_literal + ",))",
        "CommandName = Literal[" + command_literal + "]",
        "EventName = Literal[" + event_literal + "]",
        "",
    ]
    models = []
    for command, definition in commands.items():
        name = "".join(part.title() for part in command.split(".")) + "Payload"
        models.append((command, name))
        props = definition.get("properties") or {}
        required = set(definition.get("required") or ())
        lines.append("class " + name + "(TypedDict):")
        if not props:
            lines.append("    pass")
        else:
            for field_name, field_schema in props.items():
                annotation = py_type(field_schema)
                wrapper = "Required" if field_name in required else "NotRequired"
                lines.append("    " + field_name + ": " + wrapper + "[" + annotation + "]")
        lines.append("")
    lines.append("COMMAND_PAYLOAD_MODELS: dict[str, type[TypedDict]] = {")
    for command, name in models:
        lines.append("    " + repr(command) + ": " + name + ",")
    lines.append("}")
    lines.append("")
    return "\n".join(lines)


def render(schema: dict[str, Any]) -> str:
    commands = schema["x-kira-commands"]
    command_names = " |\n  ".join(json.dumps(name) for name in commands)
    events = schema.get("x-kira-events") or []
    event_names = " |\n  ".join(json.dumps(name) for name in events)
    payloads = [
        "  " + json.dumps(name) + ": " + ts_type(payload) + ";"
        for name, payload in commands.items()
    ]
    return (
        "/* eslint-disable */\n"
        "// GENERATED FILE — DO NOT EDIT. Source: kira/ui_bridge/ui-bridge-v1.schema.json\n"
        "export const BRIDGE_PROTOCOL_VERSION = 1 as const;\n\n"
        'export type CharacterId = string;\n'
        "export type BridgeCommand =\n  " + command_names + ";\n"
        "export type BridgeEventType =\n  " + event_names + ";\n\n"
        "export interface BridgeError {\n  code: string;\n  message: string;\n"
        "  recoverable: boolean;\n  details?: Record<string, unknown>;\n}\n\n"
        "export interface CommandRequest<C extends BridgeCommand = BridgeCommand> {\n"
        "  protocol_version: typeof BRIDGE_PROTOCOL_VERSION;\n  request_id: string;\n"
        "  command: C;\n  character_id?: CharacterId;\n  payload: CommandPayloadMap[C];\n}\n\n"
        "export interface CommandResponse<T = unknown> {\n"
        "  protocol_version: typeof BRIDGE_PROTOCOL_VERSION;\n  request_id: string;\n"
        "  ok: boolean;\n  payload: Record<string, unknown>;\n  error?: BridgeError;\n}\n\n"
        "export interface EventEnvelope<T = Record<string, unknown>> {\n"
        "  protocol_version: typeof BRIDGE_PROTOCOL_VERSION;\n  event_id: string;\n"
        "  event_type: BridgeEventType | string;\n  timestamp: string;\n"
        "  character_id?: CharacterId;\n  session_id?: string;\n  request_id?: string;\n  payload: T;\n}\n\n"
        "export interface StreamChunk {\n"
        "  protocol_version: typeof BRIDGE_PROTOCOL_VERSION;\n  stream_id: string;\n"
        "  request_id?: string;\n  sequence: number;\n  chunk: string;\n  done: boolean;\n}\n\n"
        "export interface CommandPayloadMap {\n" + "\n".join(payloads) + "\n}\n\n"
        "export type PayloadFor<C extends BridgeCommand> = CommandPayloadMap[C];\n"
    )


def generate(check: bool = False) -> list[Path]:
    schema = load_schema()
    outputs = {
        TYPESCRIPT_OUTPUT: render(schema),
        PYTHON_OUTPUT: render_python(schema),
    }
    if check:
        return [
            path for path, content in outputs.items()
            if not path.is_file() or path.read_text(encoding="utf-8") != content
        ]
    for path, content in outputs.items():
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text(content, encoding="utf-8")
    return list(outputs)


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--check", action="store_true")
    args = parser.parse_args()
    paths = generate(check=args.check)
    if args.check and paths:
        print("Generated UI bridge contracts are stale.")
        return 1
    for path in paths:
        print(path.relative_to(REPOSITORY_ROOT))
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
