#!/usr/bin/env python3
"""Check that the IPC TypeScript projection and Rust DTO surface match the canonical schema."""
from __future__ import annotations

import json
import re
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
SCHEMA_PATH = ROOT / "ui/contracts/v1/ipc.schema.json"
TS_PATH = ROOT / "ui/contracts/v1/ipc.ts"
RUST_PATH = ROOT / "rust/kira-core/src/ipc.rs"

def fail(message: str) -> None:
    raise SystemExit(f"IPC contract check failed: {message}")

def schema_fields(schema: dict, definition: str) -> set[str]:
    value = schema["$defs"][definition]
    if "properties" in value:
        return set(value["properties"])
    if "oneOf" in value:
        fields: set[str] = set()
        for variant in value["oneOf"]:
            fields.update(variant.get("properties", {}))
        return fields
    fail(f"$defs.{definition} has no properties")
    return set()

def interface_fields(source: str, name: str) -> set[str]:
    start = source.find(f"export interface {name}")
    if start < 0:
        fail(f"TypeScript interface {name} is missing")
    opening = source.find("{", start)
    closing = source.find("\n}", opening)
    if opening < 0 or closing < 0:
        fail(f"TypeScript interface {name} is malformed")
    fields: set[str] = set()
    for line in source[opening + 1:closing].splitlines():
        field = line.strip().split(":", 1)[0].rstrip("?")
        if field.isidentifier():
            fields.add(field)
    return fields

def alias_fields(source: str, name: str, end_marker: str | None = None) -> set[str]:
    start = source.find(f"export type {name}")
    if start < 0:
        fail(f"TypeScript type {name} is missing")
    end = source.find(end_marker, start) if end_marker else source.find("\n\n", start)
    body = source[start:] if end < 0 else source[start:end]
    return set(re.findall(r"([A-Za-z_][A-Za-z0-9_]*)(?:[?])?:", body))
def compare(label: str, expected: set[str], actual: set[str]) -> None:
    if expected != actual:
        fail(f"{label}: missing={sorted(expected - actual)}, extra={sorted(actual - expected)}")

def main() -> None:
    schema = json.loads(SCHEMA_PATH.read_text(encoding="utf-8"))
    ts = TS_PATH.read_text(encoding="utf-8")
    rust = RUST_PATH.read_text(encoding="utf-8")

    if schema.get("$schema") != "https://json-schema.org/draft/2020-12/schema":
        fail("canonical schema must use JSON Schema 2020-12")
    if schema["$defs"]["version"].get("const") != 1:
        fail("schema protocol version is not 1")
    if "IPC_PROTOCOL_VERSION = 1 as const" not in ts:
        fail("TypeScript protocol version does not match schema")
    if "pub const IPC_PROTOCOL_VERSION: u16 = 1;" not in rust:
        fail("Rust protocol version does not match schema")

    for definition, interface in [
        ("identityScope", "IdentityScope"),
        ("commandRequest", "CommandRequest"),
        ("ipcError", "IpcError"),
        ("eventEnvelope", "EventEnvelope"),
        ("cancelRequest", "CancelRequest"),
        ("cancelResponse", "CancelResponse"),
    ]:
        compare(interface, schema_fields(schema, definition), interface_fields(ts, interface))

    compare(
        "CommandResponse",
        schema_fields(schema, "commandResponse"),
        alias_fields(ts, "CommandResponse", "export interface EventEnvelope"),
    )

    stream_schema = schema_fields(schema, "streamFrame")
    stream_ts = interface_fields(ts, "StreamFrameBase") | alias_fields(
        ts, "StreamFrame", "export interface CancelRequest"
    )
    compare("StreamFrame", stream_schema, stream_ts)

    required_rust = [
        "pub struct IdentityScope",
        "pub struct CommandRequest",
        "pub enum IpcErrorCode",
        "pub struct IpcError",
        "pub enum CommandResponse",
        "pub struct EventEnvelope",
        "pub enum StreamFrameKind",
        "pub struct StreamFrame",
        "pub struct CancelRequest",
        "pub struct CancelResponse",
    ]
    for declaration in required_rust:
        if declaration not in rust:
            fail(f"Rust DTO declaration missing: {declaration}")

    print("IPC v1 schema, TypeScript field projection and Rust DTO declarations are aligned.")

if __name__ == "__main__":
    main()
